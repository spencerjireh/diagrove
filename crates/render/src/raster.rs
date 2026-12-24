//! Paints display-list items into a pixel buffer with `tiny-skia`.
//!
//! A gradient is evaluated per pixel in the gradient's unit square; a shadow is
//! the blurred, moved coverage of a group of items, painted underneath the group.

use diagrove_geom::{Path, PathEl};
use diagrove_scene::{Gradient, GradientKind, Item, LineCap, LineJoin, Shadow, Stroke};
use diagrove_style::Color;

use crate::{item_bounds, Limits, MAX_DEVICE_COORD};

/// Largest buffer, in pixels, allocated to draw one item unclipped or one shadow
/// group.
const MAX_SCRATCH_PIXELS: i64 = 8_000_000;

/// A rectangle of pixels: `x0..x1` by `y0..y1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PixelRect {
    pub fn width(&self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    pub fn height(&self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    pub fn intersect(&self, other: &PixelRect) -> PixelRect {
        PixelRect {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    fn pixels(&self) -> i64 {
        self.width() as i64 * self.height() as i64
    }
}

/// Maps page coordinates to the pixels of a buffer: page point `p` is at
/// `(p - origin) * scale - pixel`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    pub origin: (f64, f64),
    pub scale: f64,
    /// Position of the buffer's first pixel in the image.
    pub pixel: (i32, i32),
}

impl View {
    fn x(&self, x: f64) -> f64 {
        (x - self.origin.0) * self.scale - f64::from(self.pixel.0)
    }

    fn y(&self, y: f64) -> f64 {
        (y - self.origin.1) * self.scale - f64::from(self.pixel.1)
    }

    pub(crate) fn transform(&self) -> tiny_skia::Transform {
        let s = self.scale as f32;
        let t = tiny_skia::Transform::from_translate(-self.origin.0 as f32, -self.origin.1 as f32)
            .post_scale(s, s);
        if self.pixel == (0, 0) {
            t
        } else {
            t.post_translate(-(self.pixel.0 as f32), -(self.pixel.1 as f32))
        }
    }

    fn shifted(&self, dx: i32, dy: i32) -> View {
        View {
            pixel: (
                self.pixel.0.saturating_add(dx),
                self.pixel.1.saturating_add(dy),
            ),
            ..*self
        }
    }
}

/// A buffer being painted.
pub(crate) struct Frame<'a> {
    pub pixmap: &'a mut tiny_skia::Pixmap,
    pub view: View,
    /// The whole image, in the buffer's pixel coordinates. Items and shadow groups
    /// are cut where the image ends, not where the buffer does, so that a part of
    /// the image comes out as in the whole.
    pub image: PixelRect,
    pub limits: &'a Limits,
}

impl Frame<'_> {
    fn rect(&self) -> PixelRect {
        PixelRect {
            x0: 0,
            y0: 0,
            x1: self.pixmap.width() as i32,
            y1: self.pixmap.height() as i32,
        }
    }
}

/// Paints `items` in order. Consecutive items of one element that carry the same
/// shadow cast it together.
pub(crate) fn draw_items(frame: &mut Frame<'_>, items: &[&Item]) {
    let mut i = 0;
    while i < items.len() {
        match items[i].shadow {
            Some(shadow) => {
                let end = group_end(items, i);
                draw_group(frame, &items[i..end], &shadow);
                i = end;
            }
            None => {
                draw_item(frame, items[i]);
                i += 1;
            }
        }
    }
}

/// End of the run of items starting at `start` that share its element and shadow.
pub(crate) fn group_end(items: &[&Item], start: usize) -> usize {
    let first = items[start];
    let mut end = start + 1;
    while end < items.len()
        && items[end].shadow == first.shadow
        && items[end].element == first.element
    {
        end += 1;
    }
    end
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

/// Paints one item into the frame so that it comes out as in the whole image.
fn draw_item(frame: &mut Frame<'_>, item: &Item) {
    // An item that the edge of the buffer cuts comes out slightly differently from
    // the same item drawn whole: the rasteriser splits curves and slanted lines
    // where they leave the buffer, and restarts the segments of hairlines (strokes
    // of at most one pixel) at the cut. Such an item is drawn into a buffer large
    // enough to hold all of it that the image shows, on top of a copy of what the
    // frame holds there, and the frame's part is copied back. Fills and wide
    // strokes made only of horizontal and vertical lines are not affected and are
    // drawn directly.
    let curved = !axis_aligned(&item.path);
    let thin = item
        .stroke
        .as_ref()
        .is_some_and(|stroke| stroke.width > 0.0 && stroke.width * frame.view.scale <= 1.0);
    let own = frame.rect();
    let scratch = if curved || thin {
        device_bounds(item, &frame.view)
            .map(|b| b.intersect(&frame.image))
            .filter(|need| {
                !need.intersect(&own).is_empty()
                    && need.intersect(&own) != *need
                    && need.pixels() <= MAX_SCRATCH_PIXELS
            })
    } else {
        None
    };
    let Some(need) = scratch else {
        draw_direct(frame.pixmap, item, &frame.view, frame.limits, Parts::ALL);
        return;
    };
    if !curved {
        draw_direct(frame.pixmap, item, &frame.view, frame.limits, Parts::FILL);
    }
    let Some(mut buffer) = tiny_skia::Pixmap::new(need.width() as u32, need.height() as u32) else {
        return;
    };
    let overlap = need.intersect(&own);
    copy_rect(frame.pixmap, own, &mut buffer, need, overlap);
    let view = frame.view.shifted(need.x0, need.y0);
    let parts = if curved { Parts::ALL } else { Parts::STROKE };
    draw_direct(&mut buffer, item, &view, frame.limits, parts);
    copy_rect(&buffer, need, frame.pixmap, own, overlap);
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

fn solid(color: Color) -> tiny_skia::Paint<'static> {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

/// Fills `path` with `gradient`. The colour of a pixel is computed here, from the
/// pixel's place on the page in double precision, and not by a shader working in
/// buffer coordinates: a tile and the whole image must give a pixel the same
/// colour, and single-precision shader arithmetic depends on where the buffer
/// starts.
fn fill_gradient(
    pixmap: &mut tiny_skia::Pixmap,
    path: &tiny_skia::Path,
    item: &Item,
    gradient: &Gradient,
    view: &View,
) {
    let m = gradient.unit_to_page;
    let det = m.a * m.d - m.b * m.c;
    if ![m.a, m.b, m.c, m.d, m.e, m.f, det]
        .iter()
        .all(|v| v.is_finite())
        || det.abs() < 1e-12
    {
        // A gradient over an outline with no area: nothing to tell apart.
        return;
    }
    let whole = PixelRect {
        x0: 0,
        y0: 0,
        x1: pixmap.width() as i32,
        y1: pixmap.height() as i32,
    };
    let Some(area) = device_bounds(item, view).map(|b| b.intersect(&whole)) else {
        return;
    };
    if area.is_empty() || area.pixels() > MAX_SCRATCH_PIXELS {
        return;
    }
    // Coverage of the outline, as a plain fill has it.
    let Some(mut cover) = tiny_skia::Pixmap::new(area.width() as u32, area.height() as u32) else {
        return;
    };
    cover.fill_path(
        path,
        &solid(Color::BLACK),
        tiny_skia::FillRule::Winding,
        view.shifted(area.x0, area.y0).transform(),
        None,
    );

    let (from, to) = match gradient.kind {
        GradientKind::Linear { from, to } => ((from.x, from.y), (to.x, to.y)),
        GradientKind::Radial => ((0.5, 0.5), (0.5, 0.5)),
    };
    let axis = (to.0 - from.0, to.1 - from.1);
    let length = axis.0 * axis.0 + axis.1 * axis.1;
    let radial = matches!(gradient.kind, GradientKind::Radial);
    let (start, end) = (gradient.start, gradient.end);
    let channel = |a: u8, b: u8, t: f64| f64::from(a) + (f64::from(b) - f64::from(a)) * t;

    let stride = pixmap.width() as usize * 4;
    let data = pixmap.data_mut();
    let (cw, cover) = (area.width(), cover.data());
    for y in area.y0..area.y1 {
        for x in area.x0..area.x1 {
            let coverage = cover[((y - area.y0) as usize * cw + (x - area.x0) as usize) * 4 + 3];
            if coverage == 0 {
                continue;
            }
            // The pixel's centre on the page, then in the gradient's unit square.
            let px = (f64::from(x + view.pixel.0) + 0.5) / view.scale + view.origin.0 - m.e;
            let py = (f64::from(y + view.pixel.1) + 0.5) / view.scale + view.origin.1 - m.f;
            let ux = (m.d * px - m.c * py) / det;
            let uy = (m.a * py - m.b * px) / det;
            let t = if radial {
                ((ux - 0.5) * (ux - 0.5) + (uy - 0.5) * (uy - 0.5)).sqrt() / 0.5
            } else if length > 0.0 {
                ((ux - from.0) * axis.0 + (uy - from.1) * axis.1) / length
            } else {
                0.0
            };
            let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
            // Stops are mixed unpremultiplied, as SVG does.
            let alpha = channel(start.a, end.a, t);
            let k = alpha / 255.0;
            let src = [
                (channel(start.r, end.r, t) * k) as f32,
                (channel(start.g, end.g, t) * k) as f32,
                (channel(start.b, end.b, t) * k) as f32,
                alpha as f32,
            ];
            let at = y as usize * stride + x as usize * 4;
            over(&mut data[at..at + 4], src, f32::from(coverage) / 255.0);
        }
    }
}

/// The dash pattern for the rasteriser. A dash array needs an even number of
/// entries; SVG repeats odd ones.
fn dash_pattern(stroke: &Stroke) -> Option<tiny_skia::StrokeDash> {
    if stroke.dash.is_empty() {
        return None;
    }
    let mut pattern: Vec<f32> = stroke.dash.iter().map(|v| *v as f32).collect();
    if pattern.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }
    tiny_skia::StrokeDash::new(pattern, 0.0)
}

/// Paints `parts` of one item straight into `pixmap`.
fn draw_direct(
    pixmap: &mut tiny_skia::Pixmap,
    item: &Item,
    view: &View,
    limits: &Limits,
    parts: Parts,
) {
    let Some(path) = crate::to_skia_path(&item.path, limits) else {
        return;
    };
    let transform = view.transform();
    if parts.fill {
        match (&item.gradient, item.fill) {
            (Some(gradient), _) => fill_gradient(pixmap, &path, item, gradient, view),
            (None, Some(fill)) => {
                let paint = solid(fill);
                pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
            }
            (None, None) => {}
        }
    }
    if let Some(stroke) = item.stroke.as_ref().filter(|_| parts.stroke) {
        // Not `width <= 0.0`: a NaN width must be skipped too. The rasteriser
        // also fails on absurd widths (seen at 1e38), so the width gets the same
        // limit as coordinates; a stroke that wide covers the image either way.
        if stroke.width.is_nan() || stroke.width <= 0.0 {
            return;
        }
        let width = stroke.width.min(MAX_DEVICE_COORD / view.scale);
        // The reference rasteriser draws a stroke as a hairline when the stroke
        // width, measured through the transform the shape is drawn under, is at
        // most a pixel, and weights the hairline by that measure. The measure of a
        // turned shape is larger than its width (`Stroke::hairline_factor`), so a
        // thin stroke on it is either a slightly heavier hairline or, past one
        // pixel, a real stroke.
        let factor = if stroke.hairline_factor.is_finite() {
            stroke.hairline_factor.clamp(1.0, 1.5)
        } else {
            1.0
        };
        let measure = width * view.scale * factor;
        let (width, outline) = if width * view.scale > 1.0 {
            (width, false)
        } else if measure <= 1.0 {
            (measure / view.scale, false)
        } else {
            (width, true)
        };
        let miter_limit = if stroke.miter_limit.is_finite() && stroke.miter_limit >= 1.0 {
            stroke.miter_limit.min(1e6) as f32
        } else {
            10.0
        };
        let sk = tiny_skia::Stroke {
            width: width as f32,
            miter_limit,
            line_cap: match stroke.cap {
                LineCap::Butt => tiny_skia::LineCap::Butt,
                LineCap::Round => tiny_skia::LineCap::Round,
                LineCap::Square => tiny_skia::LineCap::Square,
            },
            line_join: match stroke.join {
                LineJoin::Miter => tiny_skia::LineJoin::Miter,
                LineJoin::Round => tiny_skia::LineJoin::Round,
                LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
            },
            dash: dash_pattern(stroke),
        };
        let paint = solid(stroke.color);
        // A real stroke follows the outline's precise form where it has one. Dashes
        // are measured along the coarse form, which puts them where the reference
        // has them.
        let hairline = !outline && width * view.scale <= 1.0;
        let precise = item
            .stroke_path
            .as_ref()
            .filter(|_| !hairline && stroke.dash.is_empty())
            .and_then(|outline| crate::to_skia_path(outline, limits));
        let path = precise.unwrap_or(path);
        if outline {
            // `stroke_path` would draw a hairline; fill the stroke's outline.
            let dashed = match &sk.dash {
                Some(dash) => path.dash(dash, 4.0),
                None => Some(path),
            };
            if let Some(shape) = dashed.and_then(|p| p.stroke(&sk, 4.0)) {
                pixmap.fill_path(
                    &shape,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    transform,
                    None,
                );
            }
        } else {
            pixmap.stroke_path(&path, &paint, &sk, transform, None);
        }
    }
}

/// Copies the pixels of `area` from `src` to `dst`; `src_rect` and `dst_rect` say
/// where each buffer lies in the coordinates `area` is given in.
fn copy_rect(
    src: &tiny_skia::Pixmap,
    src_rect: PixelRect,
    dst: &mut tiny_skia::Pixmap,
    dst_rect: PixelRect,
    area: PixelRect,
) {
    if area.is_empty() {
        return;
    }
    let row = area.width() * 4;
    let src_stride = src.width() as usize * 4;
    let dst_stride = dst.width() as usize * 4;
    for y in area.y0..area.y1 {
        let s = (y - src_rect.y0) as usize * src_stride + (area.x0 - src_rect.x0) as usize * 4;
        let d = (y - dst_rect.y0) as usize * dst_stride + (area.x0 - dst_rect.x0) as usize * 4;
        dst.data_mut()[d..d + row].copy_from_slice(&src.data()[s..s + row]);
    }
}

/// The pixels an item can touch in the buffer of `view`, with two pixels of room.
fn device_bounds(item: &Item, view: &View) -> Option<PixelRect> {
    let bounds = item_bounds(item)?;
    let px = |v: f64| v.clamp(-1e9, 1e9);
    Some(PixelRect {
        x0: px(view.x(bounds.x)).floor() as i32 - 2,
        y0: px(view.y(bounds.y)).floor() as i32 - 2,
        x1: px(view.x(bounds.right())).ceil() as i32 + 2,
        y1: px(view.y(bounds.bottom())).ceil() as i32 + 2,
    })
}

/// Premultiplied colour with channels in `0.0..=255.0`.
fn premultiplied(c: Color) -> [f32; 4] {
    let a = f32::from(c.a) / 255.0;
    [
        f32::from(c.r) * a,
        f32::from(c.g) * a,
        f32::from(c.b) * a,
        f32::from(c.a),
    ]
}

/// Source-over of the premultiplied colour `src` (channels `0.0..=255.0`), weighted
/// by `coverage`, onto one premultiplied pixel.
fn over(px: &mut [u8], src: [f32; 4], coverage: f32) {
    let keep = 1.0 - src[3] / 255.0 * coverage;
    let alpha = (src[3] * coverage + f32::from(px[3]) * keep + 0.5)
        .floor()
        .min(255.0);
    for i in 0..3 {
        let v = (src[i] * coverage + f32::from(px[i]) * keep + 0.5).floor();
        px[i] = v.min(alpha) as u8;
    }
    px[3] = alpha as u8;
}

/// Paints a group of items with its drop shadow underneath.
fn draw_group(frame: &mut Frame<'_>, items: &[&Item], shadow: &Shadow) {
    let scale = frame.view.scale;
    // Wider blurs than this are cut off: they would be all but invisible.
    let sigma = (shadow.blur.max(0.0) * scale).min(256.0);
    let (dx, dy) = (shadow.dx * scale, shadow.dy * scale);
    let finite = dx.is_finite() && dy.is_finite() && sigma.is_finite();
    let own = frame.rect();

    // The group's own pixels, cut to the image.
    let mut bounds: Option<PixelRect> = None;
    for item in items {
        if let Some(b) = device_bounds(item, &frame.view) {
            bounds = Some(match bounds {
                Some(o) => PixelRect {
                    x0: o.x0.min(b.x0),
                    y0: o.y0.min(b.y0),
                    x1: o.x1.max(b.x1),
                    y1: o.y1.max(b.y1),
                },
                None => b,
            });
        }
    }
    let layer_rect = bounds.map(|b| b.intersect(&frame.image));
    let pixels = layer_rect.map_or(0, |r| r.width() as i64 * r.height() as i64);
    let (Some(layer_rect), true) = (layer_rect, finite && pixels <= MAX_SCRATCH_PIXELS) else {
        for item in items {
            draw_item(frame, item);
        }
        return;
    };
    if layer_rect.is_empty() {
        return;
    }
    let Some(mut layer) =
        tiny_skia::Pixmap::new(layer_rect.width() as u32, layer_rect.height() as u32)
    else {
        return;
    };
    {
        let mut inner = Frame {
            pixmap: &mut layer,
            view: frame.view.shifted(layer_rect.x0, layer_rect.y0),
            image: PixelRect {
                x0: 0,
                y0: 0,
                x1: layer_rect.width() as i32,
                y1: layer_rect.height() as i32,
            },
            limits: frame.limits,
        };
        for item in items {
            draw_item(&mut inner, item);
        }
    }

    // The shadow: the layer's alpha, blurred and moved.
    let (lw, lh) = (layer_rect.width(), layer_rect.height());
    let kernel = blur_kernel(sigma);
    let radius = (kernel.len() / 2) as i32;
    let (pw, ph) = (lw + 2 * radius as usize, lh + 2 * radius as usize);
    if (pw as i64) * (ph as i64) <= 4 * MAX_SCRATCH_PIXELS && shadow.color.a > 0 {
        let mut alpha = vec![0.0f32; pw * ph];
        for y in 0..lh {
            for x in 0..lw {
                alpha[(y + radius as usize) * pw + x + radius as usize] =
                    f32::from(layer.data()[(y * lw + x) * 4 + 3]) / 255.0;
            }
        }
        let blurred = blur(&alpha, pw, ph, &kernel);
        // Position of the blurred buffer's first pixel in frame coordinates.
        let (bx, by) = (
            f64::from(layer_rect.x0 - radius) + dx,
            f64::from(layer_rect.y0 - radius) + dy,
        );
        let target = PixelRect {
            x0: bx.floor() as i32,
            y0: by.floor() as i32,
            x1: (bx + pw as f64).ceil() as i32,
            y1: (by + ph as f64).ceil() as i32,
        }
        .intersect(&own);
        if !target.is_empty() {
            let src = premultiplied(shadow.color);
            let stride = frame.pixmap.width() as usize * 4;
            let data = frame.pixmap.data_mut();
            for y in target.y0..target.y1 {
                for x in target.x0..target.x1 {
                    let a = sample(&blurred, pw, ph, f64::from(x) - bx, f64::from(y) - by);
                    if a > 0.0 {
                        let at = y as usize * stride + x as usize * 4;
                        over(&mut data[at..at + 4], src, a);
                    }
                }
            }
        }
    }

    // The group itself, on top.
    let visible = layer_rect.intersect(&own);
    if visible.is_empty() {
        return;
    }
    let stride = frame.pixmap.width() as usize * 4;
    let data = frame.pixmap.data_mut();
    for y in visible.y0..visible.y1 {
        for x in visible.x0..visible.x1 {
            let s = ((y - layer_rect.y0) as usize * lw + (x - layer_rect.x0) as usize) * 4;
            let l = &layer.data()[s..s + 4];
            if l[3] == 0 {
                continue;
            }
            let at = y as usize * stride + x as usize * 4;
            let src = [
                f32::from(l[0]),
                f32::from(l[1]),
                f32::from(l[2]),
                f32::from(l[3]),
            ];
            over(&mut data[at..at + 4], src, 1.0);
        }
    }
}

/// Value of `v` at the fractional position `(x, y)`, zero outside.
fn sample(v: &[f32], w: usize, h: usize, x: f64, y: f64) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
    let get = |ix: f64, iy: f64| -> f32 {
        if ix < 0.0 || iy < 0.0 || ix >= w as f64 || iy >= h as f64 {
            0.0
        } else {
            v[iy as usize * w + ix as usize]
        }
    };
    if fx == 0.0 && fy == 0.0 {
        return get(x0, y0);
    }
    get(x0, y0) * (1.0 - fx) * (1.0 - fy)
        + get(x0 + 1.0, y0) * fx * (1.0 - fy)
        + get(x0, y0 + 1.0) * (1.0 - fx) * fy
        + get(x0 + 1.0, y0 + 1.0) * fx * fy
}

/// The weights of the shadow blur for standard deviation `sigma`, in pixels, as an
/// odd-length symmetric kernel.
///
/// Measured in the reference browser: below a deviation of two pixels it is a
/// Gaussian; from two pixels on it is three box blurs in a row, whose width is
/// `floor(sigma * 3 * sqrt(2 pi) / 4 + 0.5)`. For an even width two of the boxes
/// are off centre by half a pixel in opposite directions and the third is one
/// pixel wider. At the default deviation of 2 that is boxes of 4, 4 and 5 pixels,
/// which gave the reference's shadow edge to the last digit.
fn blur_kernel(sigma: f64) -> Vec<f32> {
    if sigma.is_nan() || sigma <= 0.0 {
        return vec![1.0];
    }
    if sigma < 2.0 {
        let radius = (3.0 * sigma).ceil() as i64;
        let mut kernel: Vec<f64> = (-radius..=radius)
            .map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp())
            .collect();
        let total: f64 = kernel.iter().sum();
        for k in &mut kernel {
            *k /= total;
        }
        return kernel.into_iter().map(|k| k as f32).collect();
    }
    let window = ((sigma * 3.0 * (2.0 * std::f64::consts::PI).sqrt() / 4.0 + 0.5).floor() as i64)
        .clamp(1, 4096);
    // Each box as the offsets it covers, lowest first.
    let boxes: [(i64, i64); 3] = if window % 2 == 1 {
        let half = (window - 1) / 2;
        [(-half, half); 3]
    } else {
        let half = window / 2;
        [(-half, half - 1), (-half + 1, half), (-half, half)]
    };
    let radius: i64 = boxes.iter().map(|(lo, hi)| (-lo).max(*hi)).sum();
    let size = (2 * radius + 1) as usize;
    let mut kernel = vec![0.0f64; size];
    kernel[radius as usize] = 1.0;
    for (lo, hi) in boxes {
        let weight = 1.0 / (hi - lo + 1) as f64;
        // A running sum makes each box linear in the kernel size.
        let mut prefix = vec![0.0f64; size + 1];
        for (i, v) in kernel.iter().enumerate() {
            prefix[i + 1] = prefix[i] + v;
        }
        for (i, out) in kernel.iter_mut().enumerate() {
            let from = (i as i64 - hi).clamp(0, size as i64) as usize;
            let to = (i as i64 - lo + 1).clamp(0, size as i64) as usize;
            *out = (prefix[to] - prefix[from]) * weight;
        }
    }
    kernel.into_iter().map(|k| k as f32).collect()
}

/// Blurs `v` with `kernel` along both axes, with zero outside the buffer.
fn blur(v: &[f32], w: usize, h: usize, kernel: &[f32]) -> Vec<f32> {
    let radius = (kernel.len() / 2) as isize;
    if radius == 0 {
        return v.to_vec();
    }
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0.0f32; src.len()];
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0f32;
                for (k, weight) in kernel.iter().enumerate() {
                    let o = k as isize - radius;
                    let (sx, sy) = if horizontal {
                        (x as isize + o, y as isize)
                    } else {
                        (x as isize, y as isize + o)
                    };
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        sum += src[sy as usize * w + sx as usize] * weight;
                    }
                }
                out[y * w + x] = sum;
            }
        }
        out
    };
    pass(&pass(v, true), false)
}
