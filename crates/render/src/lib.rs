//! Draws a display list (docs/specs/02-architecture.md).
//!
//! Two backends: a CPU rasteriser producing PNG, which must give identical bytes on
//! every platform because parity results depend on it, and an SVG writer. Neither
//! knows anything about the document model.

use std::fmt::Write as _;

use diagrove_geom::{Path, PathEl};
use diagrove_scene::{ImageItem, Item, LineCap, LineJoin, Scene};

mod images;
mod raster;
mod svg_paint;

use raster::{Frame, PixelRect, View};

/// The rasteriser, for callers of [`paint_into`] that compose an image of their own.
pub use tiny_skia;

/// Largest raster dimension accepted, in pixels.
pub const MAX_DIMENSION: u32 = 16_384;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PngOptions {
    pub scale: f64,
    /// Background colour as RGBA; `None` is transparent.
    pub background: Option<[u8; 4]>,
}

impl Default for PngOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            background: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RenderError {
    /// The scene has no visible content.
    Empty,
    /// The scale is not a positive, finite number.
    BadScale,
    /// The output would exceed [`MAX_DIMENSION`].
    TooLarge {
        width: u64,
        height: u64,
    },
    Encode(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Empty => write!(f, "nothing to render: the page has no visible content"),
            RenderError::BadScale => write!(f, "scale must be a number greater than zero"),
            RenderError::TooLarge { width, height } => write!(
                f,
                "output of {width}x{height} pixels exceeds the {MAX_DIMENSION} pixel limit"
            ),
            RenderError::Encode(e) => write!(f, "PNG encoding failed: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Pixel size of the PNG that [`to_png`] would produce.
pub fn pixel_size(scene: &Scene, scale: f64) -> Result<(u32, u32), RenderError> {
    if scene.bounds.width <= 0.0 || scene.bounds.height <= 0.0 {
        return Err(RenderError::Empty);
    }
    if !(scale.is_finite() && scale > 0.0) {
        return Err(RenderError::BadScale);
    }
    let w = (scene.bounds.width * scale).ceil();
    let h = (scene.bounds.height * scale).ceil();
    let limit = f64::from(MAX_DIMENSION);
    if !(w >= 1.0 && h >= 1.0 && w <= limit && h <= limit) {
        let clamp = |v: f64| {
            if v.is_finite() && v > 0.0 {
                v as u64
            } else {
                0
            }
        };
        return Err(RenderError::TooLarge {
            width: clamp(w),
            height: clamp(h),
        });
    }
    Ok((w as u32, h as u32))
}

pub fn to_png(scene: &Scene, options: PngOptions) -> Result<Vec<u8>, RenderError> {
    let (width, height) = pixel_size(scene, options.scale)?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(RenderError::TooLarge {
        width: width.into(),
        height: height.into(),
    })?;
    if let Some([r, g, b, a]) = options.background {
        pixmap.fill(tiny_skia::Color::from_rgba8(r, g, b, a));
    }

    let limits = Limits::new(scene, options.scale);
    let entries: Vec<(usize, &Item)> = scene.items.iter().enumerate().collect();
    let mut frame = Frame {
        image: whole(&pixmap),
        pixmap: &mut pixmap,
        view: View {
            origin: (scene.bounds.x, scene.bounds.y),
            scale: options.scale,
            pixel: (0, 0),
        },
        limits: &limits,
    };
    steps(scene, &entries, &|_| true, |step| match step {
        Step::Items(items) => raster::draw_items(&mut frame, items),
        Step::Image(image) => images::draw(frame.pixmap, image, frame.view.transform()),
    });

    pixmap
        .encode_png()
        .map_err(|e| RenderError::Encode(e.to_string()))
}

/// One step of painting a scene: a run of path items, or an embedded image.
enum Step<'a, 'b> {
    Items(&'b [&'a Item]),
    Image(&'a ImageItem),
}

/// Walks `entries` (indices into `scene.items` with their items, in paint order)
/// and the images of the scene that `image_ok` accepts, each image before the item
/// it precedes. A run of items is not cut where no image falls into it.
fn steps<'a>(
    scene: &'a Scene,
    entries: &[(usize, &'a Item)],
    image_ok: &dyn Fn(&ImageItem) -> bool,
    mut step: impl FnMut(Step<'a, '_>),
) {
    let mut run: Vec<&'a Item> = Vec::new();
    let mut next = 0;
    for &(index, item) in entries {
        for image in images::due(scene, &mut next, index) {
            if image_ok(image) {
                if !run.is_empty() {
                    step(Step::Items(&run));
                    run.clear();
                }
                step(Step::Image(image));
            }
        }
        run.push(item);
    }
    if !run.is_empty() {
        step(Step::Items(&run));
    }
    for image in images::due(scene, &mut next, usize::MAX) {
        if image_ok(image) {
            step(Step::Image(image));
        }
    }
}

/// The area an image of a scene can cover, in scene coordinates.
pub fn image_bounds(image: &ImageItem) -> diagrove_geom::Rect {
    images::bounds(image)
}

/// The pixels of `pixmap` as a rectangle.
fn whole(pixmap: &tiny_skia::Pixmap) -> PixelRect {
    PixelRect {
        x0: 0,
        y0: 0,
        x1: pixmap.width() as i32,
        y1: pixmap.height() as i32,
    }
}

/// Paints the items of `scene` that `keep` accepts into `pixmap`, in paint order,
/// with page point `p` at pixel `(p - origin) * scale`. With
/// `origin = scene.bounds.origin()` and every item kept, the pixels are
/// those of [`to_png`]. Export uses this for its own frames (borders, selections).
pub fn paint_into(
    pixmap: &mut tiny_skia::Pixmap,
    scene: &Scene,
    scale: f64,
    origin: (f64, f64),
    keep: &dyn Fn(&Item) -> bool,
) -> Result<(), RenderError> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err(RenderError::BadScale);
    }
    let limits = Limits::new(scene, scale);
    let entries: Vec<(usize, &Item)> = scene
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| keep(item))
        .collect();
    let mut frame = Frame {
        image: whole(pixmap),
        pixmap,
        view: View {
            origin,
            scale,
            pixel: (0, 0),
        },
        limits: &limits,
    };
    // An image is kept when the filter keeps a path standing for it.
    let image_ok = |image: &ImageItem| keep(&images::probe(image));
    steps(scene, &entries, &image_ok, |step| match step {
        Step::Items(items) => raster::draw_items(&mut frame, items),
        Step::Image(image) => images::draw(frame.pixmap, image, frame.view.transform()),
    });
    Ok(())
}

/// Premultiplied RGBA pixels of a rectangular part of a scene, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, premultiplied alpha.
    pub data: Vec<u8>,
}

impl Raster {
    /// Encodes the pixels as a PNG.
    pub fn encode_png(&self) -> Result<Vec<u8>, RenderError> {
        let size =
            tiny_skia::IntSize::from_wh(self.width, self.height).ok_or(RenderError::TooLarge {
                width: self.width.into(),
                height: self.height.into(),
            })?;
        tiny_skia::Pixmap::from_vec(self.data.clone(), size)
            .ok_or_else(|| RenderError::Encode("pixel data does not match the size".to_owned()))?
            .encode_png()
            .map_err(|e| RenderError::Encode(e.to_string()))
    }
}

/// The area an item can paint, in scene coordinates: the path's bounds grown by the
/// reach of its stroke (half the width, times the miter limit) and of its shadow.
/// `None` for an item that paints nothing.
pub fn item_bounds(item: &Item) -> Option<diagrove_geom::Rect> {
    let bounds = item.path.bounds()?;
    let reach = match &item.stroke {
        Some(stroke) if stroke.width > 0.0 => {
            let limit = if stroke.miter_limit.is_finite() {
                stroke.miter_limit.clamp(1.0, 1e6)
            } else {
                10.0
            };
            stroke.width * limit.max(1.5) / 2.0 + 1.0
        }
        _ => 1.0,
    };
    let own = bounds.grow(reach);
    match &item.shadow {
        Some(shadow) => {
            // The blur reaches three standard deviations.
            let blur = shadow.blur.max(0.0) * 3.0 + 1.0;
            let cast = diagrove_geom::Rect::new(
                own.x + shadow.dx - blur,
                own.y + shadow.dy - blur,
                own.width + 2.0 * blur,
                own.height + 2.0 * blur,
            );
            Some(own.union(&cast))
        }
        None => Some(own),
    }
}

/// Rasterises the part of `scene` that [`to_png`] at `scale` would put in the pixel
/// rectangle starting at `origin` (which may lie outside the image, on any side) with
/// the given `size`, on a transparent background.
///
/// `items` are indices into `scene.items`, in paint order; pass only the items that
/// can touch the region to save time (see [`item_bounds`]). With every item passed
/// and a region covering the image, the pixels are those of [`to_png`]. An item that
/// casts a shadow is drawn together with the neighbours it casts it with, whether
/// they were passed or not.
pub fn rasterize_region(
    scene: &Scene,
    scale: f64,
    origin: (i32, i32),
    size: (u32, u32),
    items: &[usize],
) -> Option<Raster> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let mut pixmap = tiny_skia::Pixmap::new(size.0, size.1)?;
    let limits = Limits::new(scene, scale);
    // Hairlines and shadow groups are cut where the image ends; without a valid
    // image size nothing is cut differently from the region itself.
    let image = match pixel_size(scene, scale) {
        Ok((w, h)) => PixelRect {
            x0: -origin.0,
            y0: -origin.1,
            x1: (w as i32).saturating_sub(origin.0),
            y1: (h as i32).saturating_sub(origin.1),
        },
        Err(_) => whole(&pixmap),
    };
    let all: Vec<&Item> = scene.items.iter().collect();
    let mut wanted: Vec<(usize, &Item)> = Vec::with_capacity(items.len());
    let mut done = 0usize;
    for &index in items {
        if index >= all.len() || index < done {
            continue;
        }
        if all[index].shadow.is_none() {
            wanted.push((index, all[index]));
            done = index + 1;
            continue;
        }
        // The whole run of items that cast this shadow together.
        let mut start = index;
        while start > done
            && all[start - 1].shadow == all[index].shadow
            && all[start - 1].element == all[index].element
        {
            start -= 1;
        }
        let end = raster::group_end(&all, start);
        wanted.extend((start..end).map(|i| (i, all[i])));
        done = end;
    }
    let mut frame = Frame {
        pixmap: &mut pixmap,
        view: View {
            origin: (scene.bounds.x, scene.bounds.y),
            scale,
            pixel: origin,
        },
        image,
        limits: &limits,
    };
    // Images that reach the region are painted whether or not their neighbours in
    // paint order were passed.
    let region = diagrove_geom::Rect::new(
        scene.bounds.x + f64::from(origin.0) / scale,
        scene.bounds.y + f64::from(origin.1) / scale,
        f64::from(size.0) / scale,
        f64::from(size.1) / scale,
    )
    .grow(1.0);
    let reaches = |image: &ImageItem| {
        let b = images::bounds(image);
        !(b.right() < region.x
            || region.right() < b.x
            || b.bottom() < region.y
            || region.bottom() < b.y)
    };
    steps(scene, &wanted, &reaches, |step| match step {
        Step::Items(items) => raster::draw_items(&mut frame, items),
        Step::Image(image) => images::draw(frame.pixmap, image, frame.view.transform()),
    });
    Some(Raster {
        width: size.0,
        height: size.1,
        data: pixmap.take(),
    })
}

/// Largest distance from the image origin, in pixels, that a path coordinate may
/// have when it reaches the rasteriser. `tiny-skia` panics while filling paths whose
/// coordinates are near or beyond the `i32` range (seen from about 1e9), so anything
/// further out is pulled in to this distance. The limit is far outside any image
/// (`MAX_DIMENSION` is 16,384), so paths of ordinary files are never touched.
pub(crate) const MAX_DEVICE_COORD: f64 = 1_000_000.0;

/// The range of scene coordinates that maps to within [`MAX_DEVICE_COORD`] of the
/// image.
pub(crate) struct Limits {
    x: (f64, f64),
    y: (f64, f64),
}

impl Limits {
    fn new(scene: &Scene, scale: f64) -> Self {
        let reach = MAX_DEVICE_COORD / scale;
        Self {
            x: (scene.bounds.x - reach, scene.bounds.x + reach),
            y: (scene.bounds.y - reach, scene.bounds.y + reach),
        }
    }

    /// The point as `f32` scene coordinates, pulled in to the limits; `None` if a
    /// coordinate is not a number.
    fn point(&self, p: diagrove_geom::Point) -> Option<(f32, f32)> {
        self.clamp(p).map(|(x, y)| (x as f32, y as f32))
    }

    /// The point pulled in to the limits; `None` if a coordinate is not a number.
    pub(crate) fn clamp(&self, p: diagrove_geom::Point) -> Option<(f64, f64)> {
        if p.x.is_nan() || p.y.is_nan() {
            return None;
        }
        Some((
            p.x.max(self.x.0).min(self.x.1),
            p.y.max(self.y.0).min(self.y.1),
        ))
    }
}

/// Converts a path for the rasteriser. Returns `None` for an empty path and for one
/// with a coordinate that is not a number, which is then not drawn.
pub(crate) fn to_skia_path(path: &Path, limits: &Limits) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    for el in &path.els {
        match *el {
            PathEl::MoveTo(p) => {
                let (x, y) = limits.point(p)?;
                pb.move_to(x, y);
            }
            PathEl::LineTo(p) => {
                let (x, y) = limits.point(p)?;
                pb.line_to(x, y);
            }
            PathEl::QuadTo(c, p) => {
                let ((cx, cy), (x, y)) = (limits.point(c)?, limits.point(p)?);
                pb.quad_to(cx, cy, x, y);
            }
            PathEl::CubicTo(c1, c2, p) => {
                let (a, b, (x, y)) = (limits.point(c1)?, limits.point(c2)?, limits.point(p)?);
                pb.cubic_to(a.0, a.1, b.0, b.1, x, y);
            }
            PathEl::Close => pb.close(),
        }
    }
    pb.finish()
}

/// Formats a coordinate with at most two decimals and no trailing zeros.
fn num(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let mut s = format!("{rounded:.2}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" {
        s = "0".to_owned();
    }
    s
}

fn path_data(path: &Path) -> String {
    let mut d = String::new();
    for el in &path.els {
        if !d.is_empty() {
            d.push(' ');
        }
        // Writing to a String cannot fail.
        let _ = match *el {
            PathEl::MoveTo(p) => write!(d, "M {} {}", num(p.x), num(p.y)),
            PathEl::LineTo(p) => write!(d, "L {} {}", num(p.x), num(p.y)),
            PathEl::QuadTo(c, p) => {
                write!(d, "Q {} {} {} {}", num(c.x), num(c.y), num(p.x), num(p.y))
            }
            PathEl::CubicTo(c1, c2, p) => write!(
                d,
                "C {} {} {} {} {} {}",
                num(c1.x),
                num(c1.y),
                num(c2.x),
                num(c2.y),
                num(p.x),
                num(p.y)
            ),
            PathEl::Close => write!(d, "Z"),
        };
    }
    d
}

fn color_attrs(name: &str, c: diagrove_style::Color) -> String {
    let mut s = format!(" {name}=\"#{:02x}{:02x}{:02x}\"", c.r, c.g, c.b);
    if c.a != 255 {
        let _ = write!(s, " {name}-opacity=\"{}\"", num(f64::from(c.a) / 255.0));
    }
    s
}

fn svg_item(out: &mut String, item: &Item, defs: &mut svg_paint::Defs, indent: &str) {
    let d = path_data(&item.path);
    if d.is_empty() {
        return;
    }
    let gradient = item
        .gradient
        .as_ref()
        .filter(|_| item.fill.is_some())
        .map(|g| defs.gradient(out, g));
    let _ = write!(out, "{indent}<path d=\"{d}\"");
    match (gradient, item.fill) {
        (Some(id), _) => {
            let _ = write!(out, " fill=\"url(#{id})\"");
        }
        (None, Some(c)) => out.push_str(&color_attrs("fill", c)),
        (None, None) => out.push_str(" fill=\"none\""),
    }
    if let Some(stroke) = &item.stroke {
        out.push_str(&color_attrs("stroke", stroke.color));
        let limit = if stroke.miter_limit.is_finite() {
            stroke.miter_limit.max(1.0)
        } else {
            10.0
        };
        let _ = write!(
            out,
            " stroke-width=\"{}\" stroke-miterlimit=\"{}\"",
            num(stroke.width),
            num(limit)
        );
        match stroke.cap {
            LineCap::Butt => {}
            LineCap::Round => out.push_str(" stroke-linecap=\"round\""),
            LineCap::Square => out.push_str(" stroke-linecap=\"square\""),
        }
        match stroke.join {
            LineJoin::Miter => {}
            LineJoin::Round => out.push_str(" stroke-linejoin=\"round\""),
            LineJoin::Bevel => out.push_str(" stroke-linejoin=\"bevel\""),
        }
        if !stroke.dash.is_empty() {
            let dash: Vec<String> = stroke.dash.iter().map(|v| num(*v)).collect();
            let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
        }
    }
    out.push_str("/>\n");
}

/// Writes `items` in order. A run of items that cast one shadow together (see
/// [`diagrove_scene::Shadow`]) goes in a group with a drop-shadow filter.
fn svg_run(out: &mut String, items: &[&Item], defs: &mut svg_paint::Defs) {
    let mut start = 0;
    while start < items.len() {
        let end = raster::group_end(items, start);
        let run = &items[start..end];
        start = end;
        let region = run
            .iter()
            .filter_map(|item| item_bounds(item))
            .reduce(|a, b| a.union(&b));
        match (run[0].shadow, region) {
            (Some(shadow), Some(region)) => {
                let id = defs.shadow(out, &shadow, region);
                let _ = writeln!(out, "  <g filter=\"url(#{id})\">");
                for item in run {
                    svg_item(out, item, defs, "    ");
                }
                out.push_str("  </g>\n");
            }
            _ => {
                for item in run {
                    svg_item(out, item, defs, "  ");
                }
            }
        }
    }
}

/// Writes the items of `scene` that `keep` accepts as SVG `<path>` elements, one per
/// line, in page coordinates: the body [`to_svg`] writes. Gradients and shadows
/// bring a `<defs>` line of their own, and a shadow a `<g>` around what casts it.
/// Export wraps them in a frame of its own.
pub fn svg_items(out: &mut String, scene: &Scene, keep: &dyn Fn(&Item) -> bool) {
    let entries: Vec<(usize, &Item)> = scene
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| keep(item))
        .collect();
    let mut defs = svg_paint::Defs::default();
    let mut text = String::new();
    let image_ok = |image: &ImageItem| keep(&images::probe(image));
    steps(scene, &entries, &image_ok, |step| match step {
        Step::Items(items) => svg_run(&mut text, items, &mut defs),
        Step::Image(image) => images::svg(&mut text, image),
    });
    out.push_str(&text);
}

/// A number as the SVG writer prints it: shortest form, no trailing zeros.
pub fn svg_number(v: f64) -> String {
    num(v)
}

/// Writes the scene as a standalone SVG document. Text is emitted as outlines.
pub fn to_svg(scene: &Scene) -> String {
    let b = scene.bounds;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\">",
        x = num(b.x),
        y = num(b.y),
        w = num(b.width),
        h = num(b.height),
    );
    svg_items(&mut out, scene, &|_| true);
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::Rect;
    use diagrove_scene::Stroke;
    use diagrove_style::Color;

    fn scene() -> Scene {
        Scene {
            bounds: Rect::new(10.0, 10.0, 40.0, 20.0),
            items: vec![Item {
                path: Path::rect(Rect::new(15.0, 15.0, 30.0, 10.0)),
                fill: Some(Color::rgb(255, 0, 0)),
                stroke: Some(Stroke {
                    color: Color::BLACK,
                    width: 1.0,
                    dash: vec![3.0, 3.0],
                    ..Stroke::default()
                }),
                element: "a".into(),
                ..Item::default()
            }],
            notes: Vec::new(),
            label_items: Vec::new(),
            ..Scene::default()
        }
    }

    #[test]
    fn png_has_expected_size_and_is_deterministic() {
        let a = to_png(&scene(), PngOptions::default()).unwrap();
        let b = to_png(&scene(), PngOptions::default()).unwrap();
        assert_eq!(a, b);
        assert_eq!(&a[1..4], b"PNG");
        assert_eq!(pixel_size(&scene(), 1.0), Ok((40, 20)));
        assert_eq!(pixel_size(&scene(), 2.0), Ok((80, 40)));
    }

    #[test]
    fn empty_and_oversized_scenes_are_errors() {
        assert_eq!(
            to_png(&Scene::default(), PngOptions::default()),
            Err(RenderError::Empty)
        );
        let err = to_png(
            &scene(),
            PngOptions {
                scale: 10_000.0,
                background: None,
            },
        );
        assert!(matches!(err, Err(RenderError::TooLarge { .. })));
        let err = to_png(
            &scene(),
            PngOptions {
                scale: 0.0,
                background: None,
            },
        );
        assert_eq!(err, Err(RenderError::BadScale));
        let err = to_png(
            &scene(),
            PngOptions {
                scale: f64::NAN,
                background: None,
            },
        );
        assert_eq!(err, Err(RenderError::BadScale));
    }

    /// Found by the hostile-document property test in `diagrove-robust`: a path that
    /// reaches far outside the image made the rasteriser panic. Such paths are
    /// pulled in to a fixed distance, and paths with NaN coordinates are skipped.
    #[test]
    fn extreme_and_non_finite_coordinates_do_not_panic() {
        let far = [1e7, 1e9, 1e15, 1e30, 1e38, 1e300, f64::MAX, f64::INFINITY];
        for big in far {
            for sign in [1.0, -1.0] {
                let v = big * sign;
                let mut slant = Path::new();
                slant
                    .move_to(-v, -v * 0.7)
                    .line_to(v, v * 0.9)
                    .line_to(v * 0.3, -v)
                    .close();
                let mut curve = Path::new();
                curve
                    .move_to(12.0, 12.0)
                    .quad_to(v, 15.0, 20.0, v)
                    .cubic_to(
                        diagrove_geom::Point::new(v, v),
                        diagrove_geom::Point::new(-v, 14.0),
                        diagrove_geom::Point::new(30.0, 20.0),
                    )
                    .close();
                let paths = [
                    Path::rect(Rect::new(10.5, 10.5, 12.0, -v)),
                    Path::rect(Rect::new(-v, 12.0, 2.0 * v, 6.0)),
                    Path::rect(Rect::new(v, v, 10.0, 10.0)),
                    slant,
                    curve,
                ];
                for path in paths {
                    let mut s = scene();
                    s.items.push(Item {
                        path,
                        fill: Some(Color::rgb(0, 0, 255)),
                        stroke: Some(Stroke {
                            color: Color::BLACK,
                            width: 2.0,
                            dash: Vec::new(),
                            ..Stroke::default()
                        }),
                        element: "far".into(),
                        ..Item::default()
                    });
                    for scale in [1.0, 0.25, 3.0] {
                        let png = to_png(
                            &s,
                            PngOptions {
                                scale,
                                background: None,
                            },
                        )
                        .unwrap();
                        assert_eq!(&png[1..4], b"PNG");
                    }
                    let _ = to_svg(&s);
                }
            }
        }

        let mut nan = Path::new();
        nan.move_to(12.0, 12.0)
            .line_to(f64::NAN, 20.0)
            .line_to(30.0, 30.0)
            .close();
        let mut s = scene();
        let plain = to_png(&s, PngOptions::default()).unwrap();
        s.items.push(Item {
            path: nan,
            fill: Some(Color::rgb(0, 0, 255)),
            stroke: None,
            element: "nan".into(),
            ..Item::default()
        });
        assert_eq!(to_png(&s, PngOptions::default()).unwrap(), plain);
    }

    /// A rectangle that reaches a long way past the image is drawn exactly as one
    /// that stops just outside it: pulling coordinates in does not change pixels.
    #[test]
    fn limiting_coordinates_keeps_the_visible_part() {
        let render = |right: f64| {
            let mut s = scene();
            s.items.push(Item {
                path: Path::rect(Rect::new(20.0, 12.0, right, 6.0)),
                fill: Some(Color::rgb(0, 0, 255)),
                stroke: None,
                element: "wide".into(),
                ..Item::default()
            });
            to_png(&s, PngOptions::default()).unwrap()
        };
        assert_eq!(render(1e12), render(1000.0));
    }

    #[test]
    fn extreme_stroke_and_dash_values_do_not_panic() {
        let values = [
            0.0,
            -1.0,
            1e-30,
            1e-9,
            1e9,
            1e38,
            1e300,
            f64::INFINITY,
            f64::NAN,
        ];
        for width in values {
            for dash in values {
                let mut s = scene();
                s.items[0].stroke = Some(Stroke {
                    color: Color::BLACK,
                    width,
                    dash: vec![dash, 3.0, dash],
                    ..Stroke::default()
                });
                let _ = to_png(&s, PngOptions::default());
                let _ = to_svg(&s);
            }
        }
    }

    #[test]
    fn svg_output() {
        let svg = to_svg(&scene());
        assert!(svg.contains("viewBox=\"10 10 40 20\""));
        assert!(svg.contains("d=\"M 15 15 L 45 15 L 45 25 L 15 25 Z\""));
        assert!(svg.contains("fill=\"#ff0000\""));
        assert!(svg.contains("stroke-dasharray=\"3 3\""));
    }

    fn painted_scene() -> Scene {
        use diagrove_geom::{Affine, Point};
        use diagrove_scene::{Gradient, GradientKind, Shadow};
        use diagrove_style::Color;
        let shadow = Some(Shadow {
            dx: 2.0,
            dy: 3.0,
            blur: 2.0,
            color: Color::BLACK.with_opacity(0.25),
        });
        let rect = Rect::new(20.25, 20.5, 60.0, 30.0);
        let mut turned = Path::ellipse(Rect::new(100.0, 20.0, 50.0, 30.0));
        turned = turned.transformed(&Affine::rotate_around(30.0, Point::new(125.0, 35.0)));
        Scene {
            bounds: Rect::new(10.0, 10.0, 170.0, 60.0),
            items: vec![
                Item {
                    path: Path::rounded_rect(rect, 8.0),
                    fill: Some(Color::rgb(255, 255, 255)),
                    stroke: Some(Stroke {
                        color: Color::BLACK,
                        width: 2.0,
                        ..Stroke::default()
                    }),
                    element: "a".into(),
                    gradient: Some(Gradient {
                        kind: GradientKind::Linear {
                            from: Point::new(0.0, 0.0),
                            to: Point::new(0.0, 1.0),
                        },
                        start: Color::rgb(255, 255, 255),
                        end: Color::rgb(0, 0, 255),
                        unit_to_page: Affine::scale(rect.width, rect.height)
                            .then(&Affine::translate(rect.x, rect.y)),
                    }),
                    shadow,
                    ..Item::default()
                },
                Item {
                    path: turned,
                    fill: Some(Color::rgb(255, 0, 0)),
                    element: "b".into(),
                    gradient: Some(Gradient {
                        kind: GradientKind::Radial,
                        start: Color::rgb(255, 0, 0).with_opacity(0.5),
                        end: Color::rgb(0, 255, 0),
                        unit_to_page: Affine::scale(50.0, 30.0)
                            .then(&Affine::translate(100.0, 20.0))
                            .then(&Affine::rotate_around(30.0, Point::new(125.0, 35.0))),
                    }),
                    shadow,
                    ..Item::default()
                },
            ],
            ..Scene::default()
        }
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let pixmap = tiny_skia::Pixmap::decode_png(png).unwrap();
        let p = pixmap.pixel(x, y).unwrap().demultiply();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn gradients_and_shadows_are_painted() {
        let png = to_png(&painted_scene(), PngOptions::default()).unwrap();
        // The linear gradient runs from white at the top to blue at the bottom.
        let top = pixel(&png, 40, 14);
        let bottom = pixel(&png, 40, 37);
        assert!(top[0] > 200 && top[2] == 255, "{top:?}");
        assert!(bottom[0] < 60 && bottom[2] == 255, "{bottom:?}");
        // The shadow falls to the lower right, outside the stroke, and is faint.
        let cast = pixel(&png, 40, 44);
        assert_eq!(&cast[..3], &[0, 0, 0]);
        assert!(cast[3] > 20 && cast[3] < 80, "{cast:?}");
        // Nothing is cast above the shape.
        assert_eq!(pixel(&png, 40, 5)[3], 0);
    }

    #[test]
    fn a_region_of_a_painted_scene_equals_the_whole() {
        let scene = painted_scene();
        let every: Vec<usize> = (0..scene.items.len()).collect();
        for scale in [1.0, 0.6, 1.7] {
            let options = PngOptions {
                scale,
                background: None,
            };
            let whole = tiny_skia::Pixmap::decode_png(&to_png(&scene, options).unwrap()).unwrap();
            let (w, h) = (whole.width(), whole.height());
            for (x, y, tw, th) in [(0, 0, 64, 64), (37, 11, 50, 40), (w - 30, h - 25, 30, 25)] {
                let part = rasterize_region(&scene, scale, (x as i32, y as i32), (tw, th), &every)
                    .unwrap();
                for py in 0..th.min(h - y) {
                    for px in 0..tw.min(w - x) {
                        let at = ((py * tw + px) * 4) as usize;
                        let want = whole.pixel(x + px, y + py).unwrap();
                        assert_eq!(
                            &part.data[at..at + 4],
                            &[want.red(), want.green(), want.blue(), want.alpha()],
                            "scale {scale}, tile at {x},{y}, pixel {px},{py}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn svg_writes_gradients_shadows_and_stroke_attributes() {
        let mut painted = painted_scene();
        if let Some(stroke) = &mut painted.items[0].stroke {
            stroke.cap = LineCap::Round;
            stroke.join = LineJoin::Bevel;
            stroke.miter_limit = 4.0;
        }
        let svg = to_svg(&painted);
        assert_eq!(svg.matches("<linearGradient").count(), 1);
        assert_eq!(svg.matches("<radialGradient").count(), 1);
        assert_eq!(svg.matches("fill=\"url(#g").count(), 2);
        // The two elements cast the same shadow, each in a group of its own.
        assert_eq!(svg.matches("<g filter=\"url(#s").count(), 2);
        assert_eq!(svg.matches("</g>").count(), 2);
        assert!(svg.contains("stroke-linecap=\"round\""));
        assert!(svg.contains("stroke-linejoin=\"bevel\""));
        assert!(svg.contains("stroke-miterlimit=\"4\""));
        // A plain scene is written as before.
        let plain = to_svg(&scene());
        assert!(!plain.contains("<defs>") && !plain.contains("<g "));
        assert!(plain.contains("stroke-miterlimit=\"10\""));
    }

    #[test]
    fn number_formatting() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.256), "1.26");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(100.5), "100.5");
    }
}
