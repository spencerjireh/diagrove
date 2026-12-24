//! Draws a display list (docs/specs/02-architecture.md).
//!
//! Two backends: a CPU rasteriser producing PNG, which must give identical bytes on
//! every platform because parity results depend on it, and an SVG writer. Neither
//! knows anything about the document model.

mod images;

use std::fmt::Write as _;

use diagrove_geom::{Path, PathEl};
use diagrove_scene::{Item, Scene};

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

    let s = options.scale as f32;
    let transform =
        tiny_skia::Transform::from_translate(-scene.bounds.x as f32, -scene.bounds.y as f32)
            .post_scale(s, s);

    let limits = Limits::new(scene, options.scale);
    let mut next = 0;
    for (index, item) in scene.items.iter().enumerate() {
        for image in images::due(scene, &mut next, index) {
            images::draw(&mut pixmap, image, transform);
        }
        draw_item(
            &mut pixmap,
            item,
            transform,
            &limits,
            options.scale,
            Parts::ALL,
        );
    }
    for image in images::due(scene, &mut next, usize::MAX) {
        images::draw(&mut pixmap, image, transform);
    }

    pixmap
        .encode_png()
        .map_err(|e| RenderError::Encode(e.to_string()))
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
    let s = scale as f32;
    let transform =
        tiny_skia::Transform::from_translate(-origin.0 as f32, -origin.1 as f32).post_scale(s, s);
    let limits = Limits::new(scene, scale);
    let mut next = 0;
    for (index, item) in scene.items.iter().enumerate() {
        for image in images::due(scene, &mut next, index) {
            if keep(&images::probe(image)) {
                images::draw(pixmap, image, transform);
            }
        }
        if keep(item) {
            draw_item(pixmap, item, transform, &limits, scale, Parts::ALL);
        }
    }
    for image in images::due(scene, &mut next, usize::MAX) {
        if keep(&images::probe(image)) {
            images::draw(pixmap, image, transform);
        }
    }
    Ok(())
}

/// Paints one display-list item. Shared by [`to_png`] and [`rasterize_region`] so
/// that both produce the same pixels for the same transform.
fn draw_item(
    pixmap: &mut tiny_skia::Pixmap,
    item: &Item,
    transform: tiny_skia::Transform,
    limits: &Limits,
    scale: f64,
    parts: Parts,
) {
    let Some(path) = to_skia_path(&item.path, limits) else {
        return;
    };
    if let Some(fill) = item.fill.filter(|_| parts.fill) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(fill.r, fill.g, fill.b, fill.a);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
    }
    if let Some(stroke) = item.stroke.as_ref().filter(|_| parts.stroke) {
        // Not `width <= 0.0`: a NaN width must be skipped too. The rasteriser
        // also fails on absurd widths (seen at 1e38), so the width gets the same
        // limit as coordinates; a stroke that wide covers the image either way.
        if stroke.width.is_nan() || stroke.width <= 0.0 {
            return;
        }
        let width = stroke.width.min(MAX_DEVICE_COORD / scale);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(
            stroke.color.r,
            stroke.color.g,
            stroke.color.b,
            stroke.color.a,
        );
        paint.anti_alias = true;
        let dash = if stroke.dash.is_empty() {
            None
        } else {
            // A dash array needs an even number of entries; SVG repeats odd ones.
            let mut pattern: Vec<f32> = stroke.dash.iter().map(|v| *v as f32).collect();
            if pattern.len() % 2 == 1 {
                pattern.extend_from_within(..);
            }
            tiny_skia::StrokeDash::new(pattern, 0.0)
        };
        let sk = tiny_skia::Stroke {
            width: width as f32,
            miter_limit: 10.0,
            line_cap: tiny_skia::LineCap::Butt,
            line_join: tiny_skia::LineJoin::Miter,
            dash,
        };
        pixmap.stroke_path(&path, &paint, &sk, transform, None);
    }
}

/// Which of an item's two paint operations to perform.
#[derive(Clone, Copy)]
struct Parts {
    fill: bool,
    stroke: bool,
}

impl Parts {
    const ALL: Parts = Parts {
        fill: true,
        stroke: true,
    };
    const FILL: Parts = Parts {
        fill: true,
        stroke: false,
    };
    const STROKE: Parts = Parts {
        fill: false,
        stroke: true,
    };
}

/// Largest scratch buffer, in pixels, used to draw a part of an item unclipped.
const MAX_SCRATCH_PIXELS: i64 = 8_000_000;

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
/// reach of its stroke (half the width, times the miter limit). `None` for an item
/// that paints nothing.
pub fn item_bounds(item: &Item) -> Option<diagrove_geom::Rect> {
    let bounds = item.path.bounds()?;
    let reach = match &item.stroke {
        Some(stroke) if stroke.width > 0.0 => stroke.width * 5.0 + 1.0,
        _ => 1.0,
    };
    Some(bounds.grow(reach))
}

/// The area an image of a scene can cover, in scene coordinates.
pub fn image_bounds(image: &diagrove_scene::ImageItem) -> diagrove_geom::Rect {
    images::bounds(image)
}

/// Rasterises the part of `scene` that [`to_png`] at `scale` would put in the pixel
/// rectangle starting at `origin` (which may lie outside the image, on any side) with
/// the given `size`, on a transparent background.
///
/// `items` are indices into `scene.items`, in paint order; pass only the items that
/// can touch the region to save time (see [`item_bounds`]). With every item passed
/// and a region covering the image, the pixels are those of [`to_png`].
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
    let s = scale as f32;
    let transform =
        tiny_skia::Transform::from_translate(-scene.bounds.x as f32, -scene.bounds.y as f32)
            .post_scale(s, s)
            .post_translate(-(origin.0 as f32), -(origin.1 as f32));
    let limits = Limits::new(scene, scale);
    let image = pixel_size(scene, scale).ok();
    // Images that reach the region are painted whether or not their neighbours in
    // paint order were passed.
    let region = diagrove_geom::Rect::new(
        scene.bounds.x + f64::from(origin.0) / scale,
        scene.bounds.y + f64::from(origin.1) / scale,
        f64::from(size.0) / scale,
        f64::from(size.1) / scale,
    )
    .grow(1.0);
    let mut next = 0;
    let mut draw_images = |pixmap: &mut tiny_skia::Pixmap, upto: usize| {
        for image in images::due(scene, &mut next, upto) {
            let b = images::bounds(image);
            let apart = b.right() < region.x
                || region.right() < b.x
                || b.bottom() < region.y
                || region.bottom() < b.y;
            if !apart {
                images::draw(pixmap, image, transform);
            }
        }
    };
    for &index in items {
        let Some(item) = scene.items.get(index) else {
            continue;
        };
        draw_images(&mut pixmap, index);
        // An item that the edge of the pixmap cuts comes out slightly differently
        // from the same item drawn whole: the rasteriser splits curves and slanted
        // lines where they leave the pixmap, and restarts the segments of hairlines
        // (strokes of at most one pixel) at the cut. Such an item is drawn into a
        // buffer large enough to hold all of it, as it would be in the whole image,
        // on top of a copy of what the region holds so far, and the region's part is
        // copied back. Fills and wide strokes made only of horizontal and vertical
        // lines are not affected and are drawn directly.
        let curved = !axis_aligned(&item.path);
        let thin = item
            .stroke
            .as_ref()
            .is_some_and(|stroke| stroke.width > 0.0 && stroke.width * scale <= 1.0);
        let scratch = if curved || thin {
            image.and_then(|image| scratch_rect(scene, item, scale, origin, size, image))
        } else {
            None
        };
        match scratch {
            Some(rect) => {
                let through = if curved { Parts::ALL } else { Parts::STROKE };
                if !curved {
                    draw_item(&mut pixmap, item, transform, &limits, scale, Parts::FILL);
                }
                draw_through_scratch(
                    &mut pixmap,
                    item,
                    &limits,
                    scene,
                    scale,
                    origin,
                    rect,
                    through,
                );
            }
            None => draw_item(&mut pixmap, item, transform, &limits, scale, Parts::ALL),
        }
    }
    draw_images(&mut pixmap, usize::MAX);
    Some(Raster {
        width: size.0,
        height: size.1,
        data: pixmap.take(),
    })
}

/// True when the path consists of horizontal and vertical lines only.
fn axis_aligned(path: &Path) -> bool {
    let mut last = None;
    let mut start = None;
    for el in &path.els {
        match *el {
            PathEl::MoveTo(p) => {
                last = Some(p);
                start = Some(p);
            }
            PathEl::LineTo(p) => {
                if last.is_some_and(|l| l.x != p.x && l.y != p.y) {
                    return false;
                }
                last = Some(p);
            }
            PathEl::QuadTo(..) | PathEl::CubicTo(..) => return false,
            PathEl::Close => {
                if let (Some(l), Some(s)) = (last, start) {
                    if l.x != s.x && l.y != s.y {
                        return false;
                    }
                }
                last = start;
            }
        }
    }
    true
}

/// The pixel rectangle `(x0, y0, x1, y1)`, in image coordinates, that `item` has to
/// be drawn in to come out as in the whole image: all of the
/// item's reach, cut to the image. `None` when the region already holds all of it
/// (nothing is cut differently), when the item misses the region, or when the
/// buffer would be unreasonably large.
fn scratch_rect(
    scene: &Scene,
    item: &Item,
    scale: f64,
    origin: (i32, i32),
    size: (u32, u32),
    image: (u32, u32),
) -> Option<(i64, i64, i64, i64)> {
    let bounds = item_bounds(item)?;
    let to_px = |v: f64, lo: f64| ((v - lo) * scale).clamp(-1e9, 1e9);
    let x0 = (to_px(bounds.x, scene.bounds.x).floor() as i64 - 2).max(0);
    let y0 = (to_px(bounds.y, scene.bounds.y).floor() as i64 - 2).max(0);
    let x1 = (to_px(bounds.right(), scene.bounds.x).ceil() as i64 + 2).min(i64::from(image.0));
    let y1 = (to_px(bounds.bottom(), scene.bounds.y).ceil() as i64 + 2).min(i64::from(image.1));
    let (rx0, ry0) = (i64::from(origin.0), i64::from(origin.1));
    let (rx1, ry1) = (rx0 + i64::from(size.0), ry0 + i64::from(size.1));
    if x0 >= x1 || y0 >= y1 || x0 >= rx1 || x1 <= rx0 || y0 >= ry1 || y1 <= ry0 {
        return None;
    }
    // The region may reach past the image; within the image it must hold the item.
    let inside = x0 >= rx0.max(0)
        && y0 >= ry0.max(0)
        && x1 <= rx1.min(i64::from(image.0))
        && y1 <= ry1.min(i64::from(image.1));
    if inside || (x1 - x0) * (y1 - y0) > MAX_SCRATCH_PIXELS {
        return None;
    }
    Some((x0, y0, x1, y1))
}

/// Draws `parts` of `item` into a buffer covering `rect` (image pixels) on top of
/// the region's current pixels, then copies the overlap back into the region.
#[allow(clippy::too_many_arguments)]
fn draw_through_scratch(
    pixmap: &mut tiny_skia::Pixmap,
    item: &Item,
    limits: &Limits,
    scene: &Scene,
    scale: f64,
    origin: (i32, i32),
    rect: (i64, i64, i64, i64),
    parts: Parts,
) {
    let (x0, y0, x1, y1) = rect;
    let Some(mut scratch) = tiny_skia::Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else {
        return;
    };
    // Overlap of the scratch buffer and the region, in image pixels.
    let (rx0, ry0) = (i64::from(origin.0), i64::from(origin.1));
    let ox0 = x0.max(rx0);
    let oy0 = y0.max(ry0);
    let ox1 = x1.min(rx0 + i64::from(pixmap.width()));
    let oy1 = y1.min(ry0 + i64::from(pixmap.height()));
    if ox0 >= ox1 || oy0 >= oy1 {
        return;
    }
    let row = ((ox1 - ox0) * 4) as usize;
    let region_stride = pixmap.width() as usize * 4;
    let scratch_stride = scratch.width() as usize * 4;
    let region_at = |y: i64| (y - ry0) as usize * region_stride + (ox0 - rx0) as usize * 4;
    let scratch_at = |y: i64| (y - y0) as usize * scratch_stride + (ox0 - x0) as usize * 4;
    for y in oy0..oy1 {
        let (src, dst) = (region_at(y), scratch_at(y));
        scratch.data_mut()[dst..dst + row].copy_from_slice(&pixmap.data()[src..src + row]);
    }
    let s = scale as f32;
    let transform =
        tiny_skia::Transform::from_translate(-scene.bounds.x as f32, -scene.bounds.y as f32)
            .post_scale(s, s)
            .post_translate(-(x0 as f32), -(y0 as f32));
    draw_item(&mut scratch, item, transform, limits, scale, parts);
    for y in oy0..oy1 {
        let (dst, src) = (region_at(y), scratch_at(y));
        pixmap.data_mut()[dst..dst + row].copy_from_slice(&scratch.data()[src..src + row]);
    }
}

/// Largest distance from the image origin, in pixels, that a path coordinate may
/// have when it reaches the rasteriser. `tiny-skia` panics while filling paths whose
/// coordinates are near or beyond the `i32` range (seen from about 1e9), so anything
/// further out is pulled in to this distance. The limit is far outside any image
/// (`MAX_DIMENSION` is 16,384), so paths of ordinary files are never touched.
const MAX_DEVICE_COORD: f64 = 1_000_000.0;

/// The range of scene coordinates that maps to within [`MAX_DEVICE_COORD`] of the
/// image.
struct Limits {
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
        if p.x.is_nan() || p.y.is_nan() {
            return None;
        }
        Some((
            p.x.max(self.x.0).min(self.x.1) as f32,
            p.y.max(self.y.0).min(self.y.1) as f32,
        ))
    }
}

/// Converts a path for the rasteriser. Returns `None` for an empty path and for one
/// with a coordinate that is not a number, which is then not drawn.
fn to_skia_path(path: &Path, limits: &Limits) -> Option<tiny_skia::Path> {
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

fn svg_item(out: &mut String, item: &Item) {
    let d = path_data(&item.path);
    if d.is_empty() {
        return;
    }
    let _ = write!(out, "  <path d=\"{d}\"");
    match item.fill {
        Some(c) => out.push_str(&color_attrs("fill", c)),
        None => out.push_str(" fill=\"none\""),
    }
    if let Some(stroke) = &item.stroke {
        out.push_str(&color_attrs("stroke", stroke.color));
        let _ = write!(
            out,
            " stroke-width=\"{}\" stroke-miterlimit=\"10\"",
            num(stroke.width)
        );
        if !stroke.dash.is_empty() {
            let dash: Vec<String> = stroke.dash.iter().map(|v| num(*v)).collect();
            let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
        }
    }
    out.push_str("/>\n");
}

/// Writes the items of `scene` that `keep` accepts as SVG `<path>` elements, one per
/// line, in page coordinates: the body [`to_svg`] writes. Export wraps them in a
/// frame of its own.
pub fn svg_items(out: &mut String, scene: &Scene, keep: &dyn Fn(&Item) -> bool) {
    let mut next = 0;
    for (index, item) in scene.items.iter().enumerate() {
        for image in images::due(scene, &mut next, index) {
            if keep(&images::probe(image)) {
                images::svg(out, image);
            }
        }
        if keep(item) {
            svg_item(out, item);
        }
    }
    for image in images::due(scene, &mut next, usize::MAX) {
        if keep(&images::probe(image)) {
            images::svg(out, image);
        }
    }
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
                }),
                element: "a".into(),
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
                        }),
                        element: "far".into(),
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

    #[test]
    fn number_formatting() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.256), "1.26");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(100.5), "100.5");
    }
}
