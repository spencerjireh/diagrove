// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxPerimeter.js,
// src/main/webapp/js/grapheditor/Shapes.js and
// src/main/webapp/mxgraph/src/util/mxUtils.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Perimeter functions: where a line from `next` towards a shape meets its outline.
//!
//! The view scale is always 1 here, so upstream's `view.scale` factors and
//! `view.getPixelSize()` (1) are folded into the arithmetic.

use diagrove_geom::{Point, Rect};

use crate::Direction;

/// Style values of the vertex that some perimeters read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// `direction`.
    pub direction: Option<Direction>,
    /// `size`; the default depends on the perimeter and on `fixed_size`.
    pub size: Option<f64>,
    /// `fixedSize` is set and not `0`.
    pub fixed_size: bool,
    /// `strokeWidth`, default 1.
    pub stroke_width: f64,
    /// `backboneSize`.
    pub backbone_size: Option<f64>,
    /// `lifelineMirror=1`.
    pub lifeline_mirror: bool,
    /// Callout `position`.
    pub position: Option<f64>,
    /// Callout `position2`.
    pub position2: Option<f64>,
    /// Callout `base`.
    pub base: Option<f64>,
    /// `flipH=1`.
    pub flip_h: bool,
    /// `flipV=1`.
    pub flip_v: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            direction: None,
            size: None,
            fixed_size: false,
            stroke_width: 1.0,
            backbone_size: None,
            lifeline_mirror: false,
            position: None,
            position2: None,
            base: None,
            flip_h: false,
            flip_v: false,
        }
    }
}

/// A finite number from a style value, or `None`.
fn number(value: Option<&str>) -> Option<f64> {
    value?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl Params {
    /// Reads the values from a style lookup (key -> value). Values that are not
    /// finite numbers count as absent.
    pub fn from_lookup<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Params {
        let is_one = |key: &str| number(get(key)) == Some(1.0);
        Params {
            direction: get("direction").and_then(|d| Direction::from_style(d.trim())),
            size: number(get("size")),
            fixed_size: get("fixedSize").is_some_and(|v| number(Some(v)) != Some(0.0)),
            stroke_width: number(get("strokeWidth")).unwrap_or(1.0),
            backbone_size: number(get("backboneSize")),
            lifeline_mirror: is_one("lifelineMirror"),
            position: number(get("position")),
            position2: number(get("position2")),
            base: number(get("base")),
            flip_h: is_one("flipH"),
            flip_v: is_one("flipV"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Perimeter {
    Rectangle,
    Ellipse,
    Rhombus,
    Triangle(Params),
    Parallelogram(Params),
    Trapezoid(Params),
    Step(Params),
    /// `hexagonPerimeter2`, which follows the shape's `size`.
    Hexagon2(Params),
    /// The legacy `hexagonPerimeter` with fixed proportions.
    Hexagon(Params),
    /// `orthogonalPerimeter`: the rectangle perimeter, always orthogonal.
    Orthogonal,
    Lifeline(Params),
    Backbone(Params),
    Callout(Params),
    /// `centerPerimeter`: every end is the centre.
    Center,
}

impl Perimeter {
    /// Maps a draw.io `perimeter` style value with default [`Params`]. Returns
    /// `None` for perimeters that are not implemented; callers fall back to
    /// [`Perimeter::Rectangle`] and report it.
    pub fn from_style(name: &str) -> Option<Perimeter> {
        Perimeter::from_style_with(name, Params::default())
    }

    /// Maps a draw.io `perimeter` style value; `params` holds the vertex style
    /// values the perimeter reads.
    pub fn from_style_with(name: &str, params: Params) -> Option<Perimeter> {
        match name {
            "rectanglePerimeter" => Some(Perimeter::Rectangle),
            "ellipsePerimeter" => Some(Perimeter::Ellipse),
            "rhombusPerimeter" => Some(Perimeter::Rhombus),
            "trianglePerimeter" => Some(Perimeter::Triangle(params)),
            "parallelogramPerimeter" => Some(Perimeter::Parallelogram(params)),
            "trapezoidPerimeter" => Some(Perimeter::Trapezoid(params)),
            "stepPerimeter" => Some(Perimeter::Step(params)),
            "hexagonPerimeter2" => Some(Perimeter::Hexagon2(params)),
            "hexagonPerimeter" => Some(Perimeter::Hexagon(params)),
            "orthogonalPerimeter" => Some(Perimeter::Orthogonal),
            "lifelinePerimeter" => Some(Perimeter::Lifeline(params)),
            "backbonePerimeter" => Some(Perimeter::Backbone(params)),
            "calloutPerimeter" => Some(Perimeter::Callout(params)),
            "centerPerimeter" => Some(Perimeter::Center),
            _ => None,
        }
    }

    pub fn point(self, bounds: Rect, next: Point, orthogonal: bool) -> Point {
        match self {
            Perimeter::Rectangle => rectangle(bounds, next, orthogonal),
            Perimeter::Ellipse => ellipse(bounds, next, orthogonal),
            Perimeter::Rhombus => rhombus(bounds, next, orthogonal),
            Perimeter::Triangle(p) => triangle(bounds, &p, next, orthogonal),
            Perimeter::Parallelogram(p) => parallelogram(bounds, &p, next, orthogonal),
            Perimeter::Trapezoid(p) => trapezoid(bounds, &p, next, orthogonal),
            Perimeter::Step(p) => step(bounds, &p, next, orthogonal),
            Perimeter::Hexagon2(p) => hexagon2(bounds, &p, next, orthogonal),
            Perimeter::Hexagon(p) => hexagon(bounds, &p, next, orthogonal),
            Perimeter::Orthogonal => rectangle(bounds, next, true),
            Perimeter::Lifeline(p) => lifeline(bounds, &p, next),
            Perimeter::Backbone(p) => backbone(bounds, &p, next),
            Perimeter::Callout(p) => callout(bounds, &p, next, orthogonal),
            Perimeter::Center => bounds.center(),
        }
    }
}

fn rectangle(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    use std::f64::consts::{FRAC_PI_2, PI};
    let c = bounds.center();
    let dx = next.x - c.x;
    let dy = next.y - c.y;
    let alpha = dy.atan2(dx);
    let beta = FRAC_PI_2 - alpha;
    let t = bounds.height.atan2(bounds.width);
    let mut p = Point::ZERO;

    if alpha < -PI + t || alpha > PI - t {
        // Left edge
        p.x = bounds.x;
        p.y = c.y - bounds.width * alpha.tan() / 2.0;
    } else if alpha < -t {
        // Top edge
        p.y = bounds.y;
        p.x = c.x - bounds.height * beta.tan() / 2.0;
    } else if alpha < t {
        // Right edge
        p.x = bounds.right();
        p.y = c.y + bounds.width * alpha.tan() / 2.0;
    } else {
        // Bottom edge
        p.y = bounds.bottom();
        p.x = c.x + bounds.height * beta.tan() / 2.0;
    }

    if orthogonal {
        if next.x >= bounds.x && next.x <= bounds.right() {
            p.x = next.x;
        } else if next.y >= bounds.y && next.y <= bounds.bottom() {
            p.y = next.y;
        }
        if next.x < bounds.x {
            p.x = bounds.x;
        } else if next.x > bounds.right() {
            p.x = bounds.right();
        }
        if next.y < bounds.y {
            p.y = bounds.y;
        } else if next.y > bounds.bottom() {
            p.y = bounds.bottom();
        }
    }
    p
}

fn ellipse(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    let (x, y) = (bounds.x, bounds.y);
    let a = bounds.width / 2.0;
    let b = bounds.height / 2.0;
    let (cx, cy) = (x + a, y + b);
    let (px, py) = (next.x, next.y);

    // Upstream truncates the deltas to integers (parseInt) before using them.
    let dx = (px - cx).trunc();
    let dy = (py - cy).trunc();

    if dx == 0.0 && dy != 0.0 {
        return Point::new(cx, cy + b * dy / dy.abs());
    } else if dx == 0.0 && dy == 0.0 {
        return Point::new(px, py);
    }

    if orthogonal {
        if py >= y && py <= y + bounds.height {
            let ty = py - cy;
            let mut tx = (a * a * (1.0 - (ty * ty) / (b * b))).sqrt();
            if tx.is_nan() {
                tx = 0.0;
            }
            if px <= x {
                tx = -tx;
            }
            return Point::new(cx + tx, py);
        }
        if px >= x && px <= x + bounds.width {
            let tx = px - cx;
            let mut ty = (b * b * (1.0 - (tx * tx) / (a * a))).sqrt();
            if ty.is_nan() {
                ty = 0.0;
            }
            if py <= y {
                ty = -ty;
            }
            return Point::new(px, cy + ty);
        }
    }

    let t = a * b / (b * b * dx * dx + a * a * dy * dy).sqrt();
    Point::new(cx + t * dx, cy + t * dy)
}

/// Where the line from `from` to `to` crosses the rhombus side `(a, b)`
/// (mxUtils.intersection). Upstream returns null when the segments do not cross;
/// callers fall back to the centre, which only happens for degenerate bounds.
fn side_hit(from: Point, to: Point, a: Point, b: Point) -> Option<Point> {
    diagrove_geom::segment_intersection(from, to, a, b)
}

fn rhombus(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (px, py) = (next.x, next.y);

    if cx == px {
        return if cy > py {
            Point::new(cx, y)
        } else {
            Point::new(cx, y + h)
        };
    } else if cy == py {
        return if cx > px {
            Point::new(x, cy)
        } else {
            Point::new(x + w, cy)
        };
    }

    let (mut tx, mut ty) = (cx, cy);
    if orthogonal {
        if px >= x && px <= x + w {
            tx = px;
        } else if py >= y && py <= y + h {
            ty = py;
        }
    }

    let (from, to) = (Point::new(px, py), Point::new(tx, ty));
    let (top, bottom) = (Point::new(cx, y), Point::new(cx, y + h));
    let (left, right) = (Point::new(x, cy), Point::new(x + w, cy));
    let hit = if px < cx {
        if py < cy {
            side_hit(from, to, top, left)
        } else {
            side_hit(from, to, bottom, left)
        }
    } else if py < cy {
        side_hit(from, to, top, right)
    } else {
        side_hit(from, to, bottom, right)
    };
    hit.unwrap_or(Point::new(cx, cy))
}

/// Math.min: NaN if either argument is NaN.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// Math.max: NaN if either argument is NaN.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// Math.round: halves round towards positive infinity.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// mxUtils.intersection: where the segments `(p0, p1)` and `(p2, p3)` cross, with
/// upstream's tolerance of 1e-6 on both line parameters. Parallel and degenerate
/// segments give NaN or infinite parameters, which fail the comparisons.
fn intersection(p0: Point, p1: Point, p2: Point, p3: Point) -> Option<Point> {
    let denom = ((p3.y - p2.y) * (p1.x - p0.x)) - ((p3.x - p2.x) * (p1.y - p0.y));
    let nume_a = ((p3.x - p2.x) * (p0.y - p2.y)) - ((p3.y - p2.y) * (p0.x - p2.x));
    let nume_b = ((p1.x - p0.x) * (p0.y - p2.y)) - ((p1.y - p0.y) * (p0.x - p2.x));

    let ua = nume_a / denom;
    let ub = nume_b / denom;

    // Makes more robust against rounding errors
    let eps = 0.000001;

    if ua >= -eps && ua <= 1.0 + eps && ub >= -eps && ub <= 1.0 + eps {
        let x = p0.x + ua * (p1.x - p0.x);
        let y = p0.y + ua * (p1.y - p0.y);
        return Some(Point::new(x, y));
    }
    None
}

/// mxUtils.getPerimeterPoint: the crossing of the polyline `pts` with the line
/// from `center` to `point` that is nearest to `point`.
fn polygon_point(pts: &[Point], center: Point, point: Point) -> Option<Point> {
    let mut min: Option<(Point, f64)> = None;
    for pair in pts.windows(2) {
        if let Some(pt) = intersection(pair[0], pair[1], center, point) {
            let dx = point.x - pt.x;
            let dy = point.y - pt.y;
            let dist_sq = dy * dy + dx * dx;
            if min.is_none_or(|(_, d)| d > dist_sq) {
                min = Some((pt, dist_sq));
            }
        }
    }
    min.map(|(p, _)| p)
}

/// getOutlinePerimeterPoint (Shapes.js) with the bounds as the range: where an
/// edge to `next` leaves the outline `points`. Orthogonal edges use the vertical
/// or horizontal line through `next`, first from the centre line, then from
/// beyond the far side of the bounds.
fn outline_point(bounds: Rect, points: &[Point], next: Point, orthogonal: bool) -> Option<Point> {
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let center = bounds.center();
    let mut result = None;

    if orthogonal {
        let mut p1 = center;
        if next.x < x || next.x > x + w {
            p1.y = next.y;
            result = polygon_point(points, p1, next);
            if result.is_none() {
                p1.x = if next.x > p1.x { x - 1.0 } else { x + w + 1.0 };
                result = polygon_point(points, p1, next);
            }
        } else {
            p1.x = next.x;
            result = polygon_point(points, p1, next);
            if result.is_none() && (next.y < y || next.y > y + h) {
                p1.y = if next.y > p1.y { y - 1.0 } else { y + h + 1.0 };
                result = polygon_point(points, p1, next);
            }
        }
    }

    result.or_else(|| polygon_point(points, center, next))
}

/// The `size` style of a shape whose slant is a fraction of its extent, or an
/// absolute length with `fixedSize`.
fn slant_size(p: &Params, relative: f64, fixed: f64) -> f64 {
    p.size
        .unwrap_or(if p.fixed_size { fixed } else { relative })
}

/// The slant in pixels: `size` limited to `limit` with `fixedSize`, else the
/// fraction `size` of `full`.
fn slant(fixed: bool, size: f64, limit: f64, full: f64) -> f64 {
    if fixed {
        js_max(0.0, js_min(limit, size))
    } else {
        full * js_max(0.0, js_min(1.0, size))
    }
}

fn is_vertical(direction: Option<Direction>) -> bool {
    matches!(direction, Some(Direction::North | Direction::South))
}

/// mxPerimeter.ParallelogramPerimeter (Shapes.js).
fn parallelogram(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    let fixed = p.fixed_size;
    let size = slant_size(p, 0.2, 20.0);
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);

    let points = if is_vertical(p.direction) {
        let dy = slant(fixed, size, h, h);
        [
            Point::new(x, y),
            Point::new(x + w, y + dy),
            Point::new(x + w, y + h),
            Point::new(x, y + h - dy),
            Point::new(x, y),
        ]
    } else {
        let dx = slant(fixed, size, w * 0.5, w);
        [
            Point::new(x + dx, y),
            Point::new(x + w, y),
            Point::new(x + w - dx, y + h),
            Point::new(x, y + h),
            Point::new(x + dx, y),
        ]
    };

    outline_point(bounds, &points, next, orthogonal).unwrap_or(bounds.center())
}

/// mxPerimeter.TrapezoidPerimeter (Shapes.js).
fn trapezoid(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    let fixed = p.fixed_size;
    let size = slant_size(p, 0.2, 20.0);
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);

    let points = match p.direction.unwrap_or(Direction::East) {
        Direction::East => {
            let dx = slant(fixed, size, w * 0.5, w);
            [
                Point::new(x + dx, y),
                Point::new(x + w - dx, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h),
                Point::new(x + dx, y),
            ]
        }
        Direction::West => {
            let dx = slant(fixed, size, w, w);
            [
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x + w - dx, y + h),
                Point::new(x + dx, y + h),
                Point::new(x, y),
            ]
        }
        Direction::North => {
            let dy = slant(fixed, size, h, h);
            [
                Point::new(x, y + dy),
                Point::new(x + w, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h - dy),
                Point::new(x, y + dy),
            ]
        }
        Direction::South => {
            let dy = slant(fixed, size, h, h);
            [
                Point::new(x, y),
                Point::new(x + w, y + dy),
                Point::new(x + w, y + h - dy),
                Point::new(x, y + h),
                Point::new(x, y),
            ]
        }
    };

    outline_point(bounds, &points, next, orthogonal).unwrap_or(bounds.center())
}

/// mxPerimeter.StepPerimeter (Shapes.js).
fn step(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    let fixed = p.fixed_size;
    let size = slant_size(p, 0.2, 20.0);
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let Point { x: cx, y: cy } = bounds.center();

    let points = match p.direction.unwrap_or(Direction::East) {
        Direction::East => {
            let dx = slant(fixed, size, w, w);
            [
                Point::new(x, y),
                Point::new(x + w - dx, y),
                Point::new(x + w, cy),
                Point::new(x + w - dx, y + h),
                Point::new(x, y + h),
                Point::new(x + dx, cy),
                Point::new(x, y),
            ]
        }
        Direction::West => {
            let dx = slant(fixed, size, w, w);
            [
                Point::new(x + dx, y),
                Point::new(x + w, y),
                Point::new(x + w - dx, cy),
                Point::new(x + w, y + h),
                Point::new(x + dx, y + h),
                Point::new(x, cy),
                Point::new(x + dx, y),
            ]
        }
        Direction::North => {
            let dy = slant(fixed, size, h, h);
            [
                Point::new(x, y + dy),
                Point::new(cx, y),
                Point::new(x + w, y + dy),
                Point::new(x + w, y + h),
                Point::new(cx, y + h - dy),
                Point::new(x, y + h),
                Point::new(x, y + dy),
            ]
        }
        Direction::South => {
            let dy = slant(fixed, size, h, h);
            [
                Point::new(x, y),
                Point::new(cx, y + dy),
                Point::new(x + w, y),
                Point::new(x + w, y + h - dy),
                Point::new(cx, y + h),
                Point::new(x, y + h - dy),
                Point::new(x, y),
            ]
        }
    };

    outline_point(bounds, &points, next, orthogonal).unwrap_or(bounds.center())
}

/// mxPerimeter.HexagonPerimeter2 (Shapes.js).
fn hexagon2(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    let fixed = p.fixed_size;
    let size = slant_size(p, 0.25, 20.0);
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let Point { x: cx, y: cy } = bounds.center();

    let points = if is_vertical(p.direction) {
        let dy = slant(fixed, size, h, h);
        [
            Point::new(cx, y),
            Point::new(x + w, y + dy),
            Point::new(x + w, y + h - dy),
            Point::new(cx, y + h),
            Point::new(x, y + h - dy),
            Point::new(x, y + dy),
            Point::new(cx, y),
        ]
    } else {
        let dx = slant(fixed, size, w, w);
        [
            Point::new(x + dx, y),
            Point::new(x + w - dx, y),
            Point::new(x + w, cy),
            Point::new(x + w - dx, y + h),
            Point::new(x + dx, y + h),
            Point::new(x, cy),
            Point::new(x + dx, y),
        ]
    };

    outline_point(bounds, &points, next, orthogonal).unwrap_or(bounds.center())
}

/// Half the stroke width less one pixel, as the lifeline and backbone perimeters
/// start with. Upstream reads `strokeWidth || 1`, so 0 counts as 1.
fn half_stroke(p: &Params) -> f64 {
    let stroke_width = if p.stroke_width == 0.0 || p.stroke_width.is_nan() {
        1.0
    } else {
        p.stroke_width
    };
    stroke_width / 2.0 - 1.0
}

/// mxPerimeter.LifelinePerimeter (Shapes.js).
fn lifeline(bounds: Rect, p: &Params, next: Point) -> Point {
    let size = p.size.unwrap_or(40.0);
    let mut max = bounds.y + bounds.height;

    // Connections stay on the body line, off the mirrored foot box
    if p.lifeline_mirror {
        max -= size;
    }

    let cx = bounds.center().x;
    let mut sw = half_stroke(p);
    if next.x < cx {
        sw += 1.0;
        sw *= -1.0;
    }

    Point::new(cx + sw, js_min(max, js_max(bounds.y + size, next.y)))
}

/// mxPerimeter.BackbonePerimeter (Shapes.js).
fn backbone(bounds: Rect, p: &Params, next: Point) -> Point {
    let c = bounds.center();
    let mut sw = half_stroke(p);
    if let Some(backbone_size) = p.backbone_size {
        sw += backbone_size / 2.0 - 1.0;
    }

    if is_vertical(p.direction) {
        if next.x < c.x {
            sw += 1.0;
            sw *= -1.0;
        }
        Point::new(
            c.x + sw,
            js_min(bounds.y + bounds.height, js_max(bounds.y, next.y)),
        )
    } else {
        if next.y < c.y {
            sw += 1.0;
            sw *= -1.0;
        }
        Point::new(
            js_min(bounds.x + bounds.width, js_max(bounds.x, next.x)),
            c.y + sw,
        )
    }
}

/// mxUtils.getDirectedBounds for a margin with all four sides: `rect` less the
/// margin `(left, top, right, bottom)`, which is turned with the direction and
/// swapped for flips.
fn directed_bounds(rect: Rect, margin: [f64; 4], p: &Params) -> Rect {
    let d = p.direction.unwrap_or(Direction::East);
    let vertical = matches!(d, Direction::North | Direction::South);
    let [mut mx, mut my, mut mw, mut mh] = margin;

    mx = js_round(js_max(0.0, js_min(rect.width, mx)));
    my = js_round(js_max(0.0, js_min(rect.height, my)));
    mw = js_round(js_max(0.0, js_min(rect.width, mw)));
    mh = js_round(js_max(0.0, js_min(rect.height, mh)));

    if (p.flip_v && vertical) || (p.flip_h && !vertical) {
        std::mem::swap(&mut mx, &mut mw);
    }
    if (p.flip_h && vertical) || (p.flip_v && !vertical) {
        std::mem::swap(&mut my, &mut mh);
    }

    let (x2, y2, w2, h2) = match d {
        Direction::East => (mx, my, mw, mh),
        Direction::South => (mh, mx, my, mw),
        Direction::West => (mw, mh, mx, my),
        Direction::North => (my, mw, mh, mx),
    };

    Rect::new(
        rect.x + x2,
        rect.y + y2,
        rect.width - w2 - x2,
        rect.height - h2 - y2,
    )
}

/// getCalloutOutline (Shapes.js): the outline of the callout with sharp corners
/// and the pointer, turned for the direction of the shape.
fn callout_outline(bounds: Rect, p: &Params) -> [Point; 8] {
    let direction = p.direction.unwrap_or(Direction::East);
    let vertical = matches!(direction, Direction::North | Direction::South);
    let w = if vertical {
        bounds.height
    } else {
        bounds.width
    };
    let h = if vertical {
        bounds.width
    } else {
        bounds.height
    };
    let size = js_max(0.0, js_min(h, p.size.unwrap_or(30.0)));
    let dx = w * js_max(0.0, js_min(1.0, p.position.unwrap_or(0.5)));
    let dx2 = w * js_max(0.0, js_min(1.0, p.position2.unwrap_or(0.5)));
    let base = js_max(0.0, js_min(w, p.base.unwrap_or(20.0)));
    let mut pts = [
        Point::new(0.0, 0.0),
        Point::new(w, 0.0),
        Point::new(w, h - size),
        Point::new(js_min(w, dx + base), h - size),
        Point::new(dx2, h),
        Point::new(js_max(0.0, dx), h - size),
        Point::new(0.0, h - size),
        Point::new(0.0, 0.0),
    ];
    let rot: f64 = match direction {
        Direction::North => 270.0,
        Direction::West => 180.0,
        Direction::South => 90.0,
        Direction::East => 0.0,
    };
    let radians = std::f64::consts::PI * rot / 180.0;
    let (cos, sin) = (radians.cos(), radians.sin());
    let center = bounds.center();

    for pt in &mut pts {
        // mxUtils.getRotatedPoint around the centre.
        let x = center.x + pt.x - w / 2.0 - center.x;
        let y = center.y + pt.y - h / 2.0 - center.y;
        let x1 = x * cos - y * sin;
        let y1 = y * cos + x * sin;
        *pt = Point::new(x1 + center.x, y1 + center.y);
    }
    pts
}

/// mxPerimeter.CalloutPerimeter (Shapes.js), screen coordinates branch.
fn callout(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    let outline = bounds;
    let size = js_max(0.0, js_min(bounds.height, p.size.unwrap_or(30.0)));
    let body = directed_bounds(bounds, [0.0, 0.0, 0.0, size], p);
    let mut pt = rectangle(body, next, orthogonal);

    // Orthogonal ends that are not horizontal or vertical on the body (eg.
    // level with the pointer) or that end in the base of the pointer use the
    // outline with the pointer. Other ends keep the point on the body. Callouts
    // whose body is moved for a flip are not changed, as the next point is
    // already flipped by the caller.
    let flipped = if is_vertical(p.direction) {
        p.flip_h
    } else {
        p.flip_v
    };

    if orthogonal && !flipped {
        let hit = outline_point(outline, &callout_outline(outline, p), next, orthogonal);
        if let Some(o) = hit {
            if js_min((o.x - next.x).abs(), (o.y - next.y).abs()) < 0.01
                && js_max((o.x - pt.x).abs(), (o.y - pt.y).abs()) > 0.5
            {
                pt = o;
            }
        }
    }
    pt
}

/// mxPerimeter.TrianglePerimeter.
fn triangle(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    use std::f64::consts::PI;
    let direction = p.direction;
    let vertical = is_vertical(direction);
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);

    let mut cx = x + w / 2.0;
    let mut cy = y + h / 2.0;

    let mut start = Point::new(x, y);
    let mut corner = Point::new(x + w, cy);
    let mut end = Point::new(x, y + h);

    match direction {
        Some(Direction::North) => {
            start = end;
            corner = Point::new(cx, y);
            end = Point::new(x + w, y + h);
        }
        Some(Direction::South) => {
            corner = Point::new(cx, y + h);
            end = Point::new(x + w, y);
        }
        Some(Direction::West) => {
            start = Point::new(x + w, y);
            corner = Point::new(x, cy);
            end = Point::new(x + w, y + h);
        }
        Some(Direction::East) | None => {}
    }

    let dx = next.x - cx;
    let dy = next.y - cy;

    let alpha = if vertical { dx.atan2(dy) } else { dy.atan2(dx) };
    let t = if vertical { w.atan2(h) } else { h.atan2(w) };

    let base = if matches!(direction, Some(Direction::North | Direction::West)) {
        alpha > -t && alpha < t
    } else {
        alpha < -PI + t || alpha > PI - t
    };

    let result = if base {
        if orthogonal
            && ((vertical && next.x >= start.x && next.x <= end.x)
                || (!vertical && next.y >= start.y && next.y <= end.y))
        {
            if vertical {
                Some(Point::new(next.x, start.y))
            } else {
                Some(Point::new(start.x, next.y))
            }
        } else {
            Some(match direction {
                Some(Direction::North) => Point::new(x + w / 2.0 + h * alpha.tan() / 2.0, y + h),
                Some(Direction::South) => Point::new(x + w / 2.0 - h * alpha.tan() / 2.0, y),
                Some(Direction::West) => Point::new(x + w, y + h / 2.0 + w * alpha.tan() / 2.0),
                Some(Direction::East) | None => Point::new(x, y + h / 2.0 - w * alpha.tan() / 2.0),
            })
        }
    } else {
        if orthogonal {
            let mut pt = Point::new(cx, cy);

            if next.y >= y && next.y <= y + h {
                pt.x = if vertical {
                    cx
                } else if direction == Some(Direction::West) {
                    x + w
                } else {
                    x
                };
                pt.y = next.y;
            } else if next.x >= x && next.x <= x + w {
                pt.x = next.x;
                pt.y = if !vertical {
                    cy
                } else if direction == Some(Direction::North) {
                    y + h
                } else {
                    y
                };
            }

            cx = pt.x;
            cy = pt.y;
        }

        let c = Point::new(cx, cy);
        if (vertical && next.x <= x + w / 2.0) || (!vertical && next.y <= y + h / 2.0) {
            intersection(next, c, start, corner)
        } else {
            intersection(next, c, corner, end)
        }
    };

    result.unwrap_or(Point::new(cx, cy))
}

/// mxUtils.unscale at scale 1 without a translation: rounds to six decimals.
fn unscale(value: f64) -> f64 {
    js_round(value * 1e6) / 1e6
}

/// mxPerimeter.HexagonPerimeter: computed on bounds and a next point that are
/// rounded to six decimals, as upstream does to be independent of the view.
fn hexagon(bounds: Rect, p: &Params, next: Point, orthogonal: bool) -> Point {
    hexagon_point(
        Rect::new(
            unscale(bounds.x),
            unscale(bounds.y),
            unscale(bounds.width),
            unscale(bounds.height),
        ),
        p,
        Point::new(unscale(next.x), unscale(next.y)),
        orthogonal,
    )
}

/// mxPerimeter.getHexagonPerimeterPoint. The slanted sides are extended lines
/// whose ends upstream rounds down with Math.floor.
fn hexagon_point(bounds: Rect, p: &Params, next: Point, mut orthogonal: bool) -> Point {
    use std::f64::consts::{FRAC_PI_2 as pi2, PI as pi};
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let Point { x: cx, y: cy } = bounds.center();
    let (px, py) = (next.x, next.y);
    let dx = px - cx;
    let dy = py - cy;
    let alpha = -dy.atan2(dx);

    let vertical = is_vertical(p.direction);
    let mut a = Point::ZERO;
    let mut b = Point::ZERO;
    let pt = Point::new;

    // Only consider corrects quadrants for the orthogonal case.
    if (px < x) && (py < y)
        || (px < x) && (py > y + h)
        || (px > x + w) && (py < y)
        || (px > x + w) && (py > y + h)
    {
        orthogonal = false;
    }

    let result = if orthogonal {
        if vertical {
            // Special cases where intersects with hexagon corners
            if px == cx {
                if py <= y {
                    return pt(cx, y);
                } else if py >= y + h {
                    return pt(cx, y + h);
                }
            } else if px < x {
                if py == y + h / 4.0 {
                    return pt(x, y + h / 4.0);
                } else if py == y + 3.0 * h / 4.0 {
                    return pt(x, y + 3.0 * h / 4.0);
                }
            } else if px > x + w {
                if py == y + h / 4.0 {
                    return pt(x + w, y + h / 4.0);
                } else if py == y + 3.0 * h / 4.0 {
                    return pt(x + w, y + 3.0 * h / 4.0);
                }
            } else if px == x {
                if py < cy {
                    return pt(x, y + h / 4.0);
                } else if py > cy {
                    return pt(x, y + 3.0 * h / 4.0);
                }
            } else if px == x + w {
                if py < cy {
                    return pt(x + w, y + h / 4.0);
                } else if py > cy {
                    return pt(x + w, y + 3.0 * h / 4.0);
                }
            }
            if py == y {
                return pt(cx, y);
            } else if py == y + h {
                return pt(cx, y + h);
            }

            if px < cx {
                if (py > y + h / 4.0) && (py < y + 3.0 * h / 4.0) {
                    a = pt(x, y);
                    b = pt(x, y + h);
                } else if py < y + h / 4.0 {
                    a = pt(x - (0.5 * w).floor(), y + (0.5 * h).floor());
                    b = pt(x + w, y - (0.25 * h).floor());
                } else if py > y + 3.0 * h / 4.0 {
                    a = pt(x - (0.5 * w).floor(), y + (0.5 * h).floor());
                    b = pt(x + w, y + (1.25 * h).floor());
                }
            } else if px > cx {
                if (py > y + h / 4.0) && (py < y + 3.0 * h / 4.0) {
                    a = pt(x + w, y);
                    b = pt(x + w, y + h);
                } else if py < y + h / 4.0 {
                    a = pt(x, y - (0.25 * h).floor());
                    b = pt(x + (1.5 * w).floor(), y + (0.5 * h).floor());
                } else if py > y + 3.0 * h / 4.0 {
                    a = pt(x + (1.5 * w).floor(), y + (0.5 * h).floor());
                    b = pt(x, y + (1.25 * h).floor());
                }
            }
        } else {
            // Special cases where intersects with hexagon corners
            if py == cy {
                if px <= x {
                    return pt(x, y + h / 2.0);
                } else if px >= x + w {
                    return pt(x + w, y + h / 2.0);
                }
            } else if py < y {
                if px == x + w / 4.0 {
                    return pt(x + w / 4.0, y);
                } else if px == x + 3.0 * w / 4.0 {
                    return pt(x + 3.0 * w / 4.0, y);
                }
            } else if py > y + h {
                if px == x + w / 4.0 {
                    return pt(x + w / 4.0, y + h);
                } else if px == x + 3.0 * w / 4.0 {
                    return pt(x + 3.0 * w / 4.0, y + h);
                }
            } else if py == y {
                if px < cx {
                    return pt(x + w / 4.0, y);
                } else if px > cx {
                    return pt(x + 3.0 * w / 4.0, y);
                }
            } else if py == y + h {
                // Upstream tests py against cy in the second case, which never
                // holds here as py == y + h; kept as it is.
                if px < cx {
                    return pt(x + w / 4.0, y + h);
                } else if py > cy {
                    return pt(x + 3.0 * w / 4.0, y + h);
                }
            }
            if px == x {
                return pt(x, cy);
            } else if px == x + w {
                return pt(x + w, cy);
            }

            if py < cy {
                if (px > x + w / 4.0) && (px < x + 3.0 * w / 4.0) {
                    a = pt(x, y);
                    b = pt(x + w, y);
                } else if px < x + w / 4.0 {
                    a = pt(x - (0.25 * w).floor(), y + h);
                    b = pt(x + (0.5 * w).floor(), y - (0.5 * h).floor());
                } else if px > x + 3.0 * w / 4.0 {
                    a = pt(x + (0.5 * w).floor(), y - (0.5 * h).floor());
                    b = pt(x + (1.25 * w).floor(), y + h);
                }
            } else if py > cy {
                if (px > x + w / 4.0) && (px < x + 3.0 * w / 4.0) {
                    a = pt(x, y + h);
                    b = pt(x + w, y + h);
                } else if px < x + w / 4.0 {
                    a = pt(x - (0.25 * w).floor(), y);
                    b = pt(x + (0.5 * w).floor(), y + (1.5 * h).floor());
                } else if px > x + 3.0 * w / 4.0 {
                    a = pt(x + (0.5 * w).floor(), y + (1.5 * h).floor());
                    b = pt(x + (1.25 * w).floor(), y);
                }
            }
        }

        let mut tx = cx;
        let mut ty = cy;

        if px >= x && px <= x + w {
            tx = px;
            ty = if py < cy { y + h } else { y };
        } else if py >= y && py <= y + h {
            ty = py;
            tx = if px < cx { x + w } else { x };
        }

        intersection(pt(tx, ty), next, a, b)
    } else {
        if vertical {
            let beta = (h / 4.0).atan2(w / 2.0);

            // Special cases where intersects with hexagon corners
            if alpha == beta {
                return pt(x + w, y + (0.25 * h).floor());
            } else if alpha == pi2 {
                return pt(x + (0.5 * w).floor(), y);
            } else if alpha == (pi - beta) {
                return pt(x, y + (0.25 * h).floor());
            } else if alpha == -beta {
                return pt(x + w, y + (0.75 * h).floor());
            } else if alpha == (-pi2) {
                return pt(x + (0.5 * w).floor(), y + h);
            } else if alpha == (-pi + beta) {
                return pt(x, y + (0.75 * h).floor());
            }

            if (alpha < beta) && (alpha > -beta) {
                a = pt(x + w, y);
                b = pt(x + w, y + h);
            } else if (alpha > beta) && (alpha < pi2) {
                a = pt(x, y - (0.25 * h).floor());
                b = pt(x + (1.5 * w).floor(), y + (0.5 * h).floor());
            } else if (alpha > pi2) && (alpha < (pi - beta)) {
                a = pt(x - (0.5 * w).floor(), y + (0.5 * h).floor());
                b = pt(x + w, y - (0.25 * h).floor());
            } else if ((alpha > (pi - beta)) && (alpha <= pi))
                || ((alpha < (-pi + beta)) && (alpha >= -pi))
            {
                a = pt(x, y);
                b = pt(x, y + h);
            } else if (alpha < -beta) && (alpha > -pi2) {
                a = pt(x + (1.5 * w).floor(), y + (0.5 * h).floor());
                b = pt(x, y + (1.25 * h).floor());
            } else if (alpha < -pi2) && (alpha > (-pi + beta)) {
                a = pt(x - (0.5 * w).floor(), y + (0.5 * h).floor());
                b = pt(x + w, y + (1.25 * h).floor());
            }
        } else {
            let beta = (h / 2.0).atan2(w / 4.0);

            // Special cases where intersects with hexagon corners
            if alpha == beta {
                return pt(x + (0.75 * w).floor(), y);
            } else if alpha == (pi - beta) {
                return pt(x + (0.25 * w).floor(), y);
            } else if (alpha == pi) || (alpha == -pi) {
                return pt(x, y + (0.5 * h).floor());
            } else if alpha == 0.0 {
                return pt(x + w, y + (0.5 * h).floor());
            } else if alpha == -beta {
                return pt(x + (0.75 * w).floor(), y + h);
            } else if alpha == (-pi + beta) {
                return pt(x + (0.25 * w).floor(), y + h);
            }

            if (alpha > 0.0) && (alpha < beta) {
                a = pt(x + (0.5 * w).floor(), y - (0.5 * h).floor());
                b = pt(x + (1.25 * w).floor(), y + h);
            } else if (alpha > beta) && (alpha < (pi - beta)) {
                a = pt(x, y);
                b = pt(x + w, y);
            } else if (alpha > (pi - beta)) && (alpha < pi) {
                a = pt(x - (0.25 * w).floor(), y + h);
                b = pt(x + (0.5 * w).floor(), y - (0.5 * h).floor());
            } else if (alpha < 0.0) && (alpha > -beta) {
                a = pt(x + (0.5 * w).floor(), y + (1.5 * h).floor());
                b = pt(x + (1.25 * w).floor(), y);
            } else if (alpha < -beta) && (alpha > (-pi + beta)) {
                a = pt(x, y + h);
                b = pt(x + w, y + h);
            } else if (alpha < (-pi + beta)) && (alpha > -pi) {
                a = pt(x - (0.25 * w).floor(), y);
                b = pt(x + (0.5 * w).floor(), y + (1.5 * h).floor());
            }
        }

        intersection(Point::new(cx, cy), next, a, b)
    };

    result.unwrap_or(Point::new(cx, cy))
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Rect = Rect::new(0.0, 0.0, 100.0, 50.0);

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
    }

    #[test]
    fn rectangle_sides() {
        assert!(close(
            rectangle(B, Point::new(200.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        assert!(close(
            rectangle(B, Point::new(-50.0, 25.0), false),
            Point::new(0.0, 25.0)
        ));
        assert!(close(
            rectangle(B, Point::new(50.0, -80.0), false),
            Point::new(50.0, 0.0)
        ));
        assert!(close(
            rectangle(B, Point::new(50.0, 300.0), false),
            Point::new(50.0, 50.0)
        ));
        // Diagonal towards the corner hits the corner.
        assert!(close(
            rectangle(B, Point::new(150.0, 75.0), false),
            Point::new(100.0, 50.0)
        ));
    }

    #[test]
    fn ellipse_axes_and_diagonal() {
        assert!(close(
            ellipse(B, Point::new(300.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        assert!(close(
            ellipse(B, Point::new(50.0, -10.0), false),
            Point::new(50.0, 0.0)
        ));
        let p = ellipse(B, Point::new(150.0, 75.0), false);
        let (nx, ny) = ((p.x - 50.0) / 50.0, (p.y - 25.0) / 25.0);
        assert!((nx * nx + ny * ny - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rhombus_vertices_and_edge() {
        assert!(close(
            rhombus(B, Point::new(50.0, -20.0), false),
            Point::new(50.0, 0.0)
        ));
        assert!(close(
            rhombus(B, Point::new(500.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        let p = rhombus(B, Point::new(150.0, 75.0), false);
        assert!(close(p, Point::new(75.0, 37.5)));
    }

    // The expected values below are derived by hand from the upstream code for
    // the bounds B = (0, 0, 100, 50) with centre (50, 25) unless stated.

    fn pt(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn dir(d: Direction) -> Params {
        Params {
            direction: Some(d),
            ..Params::default()
        }
    }

    fn sized(size: f64, fixed_size: bool) -> Params {
        Params {
            size: Some(size),
            fixed_size,
            ..Params::default()
        }
    }

    #[track_caller]
    fn check(perimeter: Perimeter, bounds: Rect, next: Point, orthogonal: bool, want: Point) {
        let got = perimeter.point(bounds, next, orthogonal);
        assert!(
            close(got, want),
            "{perimeter:?}: got {got:?}, want {want:?}"
        );
    }

    #[test]
    fn style_names() {
        let d = Params::default();
        for (name, want) in [
            ("rectanglePerimeter", Perimeter::Rectangle),
            ("ellipsePerimeter", Perimeter::Ellipse),
            ("rhombusPerimeter", Perimeter::Rhombus),
            ("trianglePerimeter", Perimeter::Triangle(d)),
            ("parallelogramPerimeter", Perimeter::Parallelogram(d)),
            ("trapezoidPerimeter", Perimeter::Trapezoid(d)),
            ("stepPerimeter", Perimeter::Step(d)),
            ("hexagonPerimeter2", Perimeter::Hexagon2(d)),
            ("hexagonPerimeter", Perimeter::Hexagon(d)),
            ("orthogonalPerimeter", Perimeter::Orthogonal),
            ("lifelinePerimeter", Perimeter::Lifeline(d)),
            ("backbonePerimeter", Perimeter::Backbone(d)),
            ("calloutPerimeter", Perimeter::Callout(d)),
            ("centerPerimeter", Perimeter::Center),
        ] {
            assert_eq!(Perimeter::from_style(name), Some(want));
        }
        assert_eq!(Perimeter::from_style("cloudPerimeter"), None);
        let p = sized(7.0, true);
        assert_eq!(
            Perimeter::from_style_with("stepPerimeter", p),
            Some(Perimeter::Step(p))
        );
    }

    #[test]
    fn params_from_lookup() {
        let style = [
            ("direction", "south"),
            ("size", " 12.5 "),
            ("fixedSize", "1"),
            ("strokeWidth", "3"),
            ("backboneSize", "1e1"),
            ("lifelineMirror", "1"),
            ("position", "0.25"),
            ("position2", "abc"),
            ("base", "inf"),
            ("flipH", "1"),
            ("flipV", "0"),
        ];
        let get = |key: &str| style.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        assert_eq!(
            Params::from_lookup(get),
            Params {
                direction: Some(Direction::South),
                size: Some(12.5),
                fixed_size: true,
                stroke_width: 3.0,
                backbone_size: Some(10.0),
                lifeline_mirror: true,
                position: Some(0.25),
                position2: None,
                base: None,
                flip_h: true,
                flip_v: false,
            }
        );
        assert_eq!(Params::from_lookup(|_| None), Params::default());
        // fixedSize counts unless it is the number 0; unparsable numbers fall back.
        let odd = |key: &str| match key {
            "fixedSize" => Some("0"),
            "strokeWidth" => Some("NaN"),
            "direction" => Some("up"),
            _ => None,
        };
        assert_eq!(Params::from_lookup(odd), Params::default());
        assert!(Params::from_lookup(|k| (k == "fixedSize").then_some("true")).fixed_size);
    }

    #[test]
    fn intersection_tolerance() {
        // ua = 1 + 5e-7 is inside the 1e-6 tolerance, ua = 1 + 1e-5 is not.
        let (a, b) = (pt(0.0, -1.0), pt(0.0, 1.0));
        assert!(intersection(pt(-1.0, 0.0), pt(-5e-7, 0.0), a, b).is_some());
        assert!(intersection(pt(-1.0, 0.0), pt(-1e-5, 0.0), a, b).is_none());
        // Parallel and coincident lines divide by zero and never pass.
        assert!(intersection(pt(0.0, 0.0), pt(1.0, 0.0), pt(0.0, 1.0), pt(1.0, 1.0)).is_none());
        assert!(intersection(pt(0.0, 0.0), pt(1.0, 0.0), pt(0.0, 0.0), pt(1.0, 0.0)).is_none());
    }

    #[test]
    fn center_and_orthogonal() {
        check(Perimeter::Center, B, pt(900.0, -3.0), false, pt(50.0, 25.0));
        // Rectangle: right edge at y = 25 + 100 * tan(alpha) / 2 = 25 - 5 = 20;
        // the orthogonal step then takes next.y as it is within the bounds.
        check(
            Perimeter::Rectangle,
            B,
            pt(200.0, 10.0),
            false,
            pt(100.0, 20.0),
        );
        check(
            Perimeter::Orthogonal,
            B,
            pt(200.0, 10.0),
            false,
            pt(100.0, 10.0),
        );
        check(
            Perimeter::Orthogonal,
            B,
            pt(200.0, 10.0),
            true,
            pt(100.0, 10.0),
        );
        check(
            Perimeter::Orthogonal,
            B,
            pt(30.0, -40.0),
            false,
            pt(30.0, 0.0),
        );
        check(
            Perimeter::Orthogonal,
            B,
            pt(-9.0, 40.0),
            false,
            pt(0.0, 40.0),
        );
        check(
            Perimeter::Orthogonal,
            B,
            pt(30.0, 90.0),
            false,
            pt(30.0, 50.0),
        );
    }

    #[test]
    fn parallelogram_points() {
        // East, size 0.2: dx = 20, outline (20,0) (100,0) (80,50) (0,50).
        let e = Perimeter::Parallelogram(Params::default());
        // Right side (100,0)-(80,50) at y = 25 is x = 90; left side at y = 25 is x = 10.
        check(e, B, pt(200.0, 25.0), false, pt(90.0, 25.0));
        check(e, B, pt(-100.0, 25.0), false, pt(10.0, 25.0));
        check(e, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(e, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // Ray (50 + 100t, 25 + 50t) meets the right side x = 100 - 0.4y at t = 1/3.
        check(e, B, pt(150.0, 75.0), false, pt(250.0 / 3.0, 125.0 / 3.0));
        // Orthogonal: horizontal line y = 10 meets the right side at x = 96.
        check(e, B, pt(200.0, 10.0), true, pt(96.0, 10.0));
        // Vertical line x = 10 from the centre line meets the left side
        // (0,50)-(20,0) at its start (10,25), not the top edge.
        check(e, B, pt(10.0, -50.0), true, pt(10.0, 25.0));
        // x = 5: the left side is at y = 37.5, below the centre line, so the
        // first probe misses and the second from y = 51 finds 37.5 before 50.
        check(e, B, pt(5.0, -50.0), true, pt(5.0, 37.5));

        // fixedSize: dx = min(w / 2, size). Default 20 as above; 30 gives the
        // right side (100,0)-(70,50), x = 85 at y = 25; 80 is limited to 50.
        let fixed = |size| Perimeter::Parallelogram(sized(size, true));
        let fixed_default = Perimeter::Parallelogram(Params {
            fixed_size: true,
            ..Params::default()
        });
        check(fixed_default, B, pt(200.0, 25.0), false, pt(90.0, 25.0));
        check(fixed(30.0), B, pt(200.0, 25.0), false, pt(85.0, 25.0));
        check(fixed(80.0), B, pt(200.0, 25.0), false, pt(75.0, 25.0));
        // Relative size 0.4: dx = 40, right side (100,0)-(60,50), x = 80.
        let relative = Perimeter::Parallelogram(sized(0.4, false));
        check(relative, B, pt(200.0, 25.0), false, pt(80.0, 25.0));

        // North and south: dy = 10, outline (0,0) (100,10) (100,50) (0,40).
        for d in [Direction::North, Direction::South] {
            let v = Perimeter::Parallelogram(dir(d));
            check(v, B, pt(50.0, -50.0), false, pt(50.0, 5.0));
            check(v, B, pt(50.0, 100.0), false, pt(50.0, 45.0));
            check(v, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
            check(v, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        }
        // West is the same outline as east.
        let w = Perimeter::Parallelogram(dir(Direction::West));
        check(w, B, pt(200.0, 25.0), false, pt(90.0, 25.0));
    }

    #[test]
    fn trapezoid_points() {
        // East, size 0.2: dx = 20, outline (20,0) (80,0) (100,50) (0,50).
        let e = Perimeter::Trapezoid(Params::default());
        check(e, B, pt(200.0, 25.0), false, pt(90.0, 25.0));
        check(e, B, pt(-100.0, 25.0), false, pt(10.0, 25.0));
        check(e, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(e, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // Ray (50 + 100t, 25 + 50t) meets the bottom edge y = 50 at t = 0.5,
        // which is its corner (100,50).
        check(e, B, pt(150.0, 75.0), false, pt(100.0, 50.0));
        // Orthogonal y = 10: right side (80,0)-(100,50) at x = 84.
        check(e, B, pt(200.0, 10.0), true, pt(84.0, 10.0));
        // West: outline (0,0) (100,0) (80,50) (20,50); y = 10 on the right
        // side (100,0)-(80,50) is x = 96.
        let w = Perimeter::Trapezoid(dir(Direction::West));
        check(w, B, pt(200.0, 10.0), true, pt(96.0, 10.0));
        check(w, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        // North: dy = 10, outline (0,10) (100,0) (100,50) (0,40); x = 20 on
        // the top side is y = 8, x = 50 is y = 5 and 45 on the bottom side.
        let n = Perimeter::Trapezoid(dir(Direction::North));
        check(n, B, pt(20.0, -50.0), true, pt(20.0, 8.0));
        check(n, B, pt(50.0, -50.0), false, pt(50.0, 5.0));
        check(n, B, pt(50.0, 100.0), false, pt(50.0, 45.0));
        // South: outline (0,0) (100,10) (100,40) (0,50); x = 20 on top is y = 2.
        let s = Perimeter::Trapezoid(dir(Direction::South));
        check(s, B, pt(20.0, -50.0), true, pt(20.0, 2.0));
        check(s, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(s, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));

        // fixedSize 10: right side (90,0)-(100,50), x = 95 at y = 25.
        let fixed = Perimeter::Trapezoid(sized(10.0, true));
        check(fixed, B, pt(200.0, 25.0), false, pt(95.0, 25.0));
        // fixedSize 80 east is limited to w / 2: right side (50,0)-(100,50), x = 75.
        let limited = Perimeter::Trapezoid(sized(80.0, true));
        check(limited, B, pt(200.0, 25.0), false, pt(75.0, 25.0));
        // Relative size 0.4: right side (60,0)-(100,50), x = 80.
        let relative = Perimeter::Trapezoid(sized(0.4, false));
        check(relative, B, pt(200.0, 25.0), false, pt(80.0, 25.0));
    }

    #[test]
    fn step_points() {
        // East, size 0.2: dx = 20, outline (0,0) (80,0) (100,25) (80,50)
        // (0,50) (20,25).
        let e = Perimeter::Step(Params::default());
        check(e, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(e, B, pt(-100.0, 25.0), false, pt(20.0, 25.0));
        check(e, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(e, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // Ray (50 + 100t, 25 + 50t) meets the side (100,25)-(80,50) at t = 5/14.
        check(e, B, pt(150.0, 75.0), false, pt(600.0 / 7.0, 300.0 / 7.0));
        // Orthogonal y = 10: side (80,0)-(100,25) at x = 88.
        check(e, B, pt(200.0, 10.0), true, pt(88.0, 10.0));
        // West: outline (20,0) (100,0) (80,25) (100,50) (20,50) (0,25).
        let w = Perimeter::Step(dir(Direction::West));
        check(w, B, pt(200.0, 25.0), false, pt(80.0, 25.0));
        check(w, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        // North: dy = 10, outline (0,10) (50,0) (100,10) (100,50) (50,40) (0,50).
        let n = Perimeter::Step(dir(Direction::North));
        check(n, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(n, B, pt(50.0, 100.0), false, pt(50.0, 40.0));
        // South: outline (0,0) (50,10) (100,0) (100,40) (50,50) (0,40).
        let s = Perimeter::Step(dir(Direction::South));
        check(s, B, pt(50.0, -50.0), false, pt(50.0, 10.0));
        check(s, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // fixedSize 30: the notch is at (30,25); default fixed size is 20.
        let fixed = Perimeter::Step(sized(30.0, true));
        check(fixed, B, pt(-100.0, 25.0), false, pt(30.0, 25.0));
        let fixed_default = Perimeter::Step(Params {
            fixed_size: true,
            ..Params::default()
        });
        check(fixed_default, B, pt(-100.0, 25.0), false, pt(20.0, 25.0));
        // Relative size 0.4: the notch is at (40,25).
        let relative = Perimeter::Step(sized(0.4, false));
        check(relative, B, pt(-100.0, 25.0), false, pt(40.0, 25.0));
    }

    #[test]
    fn hexagon2_points() {
        // East, size 0.25: dx = 25, outline (25,0) (75,0) (100,25) (75,50)
        // (25,50) (0,25).
        let e = Perimeter::Hexagon2(Params::default());
        check(e, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(e, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        check(e, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(e, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // Ray (50 + 100t, 25 + 50t) meets the side x + y = 125 at t = 1/3.
        check(e, B, pt(150.0, 75.0), false, pt(250.0 / 3.0, 125.0 / 3.0));
        // Orthogonal y = 10: side (75,0)-(100,25) at x = 85.
        check(e, B, pt(200.0, 10.0), true, pt(85.0, 10.0));
        // North and south: dy = 12.5, outline (50,0) (100,12.5) (100,37.5)
        // (50,50) (0,37.5) (0,12.5); x = 20 on the side (0,12.5)-(50,0) is y = 7.5.
        for d in [Direction::North, Direction::South] {
            let v = Perimeter::Hexagon2(dir(d));
            check(v, B, pt(20.0, -50.0), true, pt(20.0, 7.5));
            check(v, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
            check(v, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        }
        // fixedSize, default 20: side (80,0)-(100,25) at y = 10 is x = 88.
        let fixed_default = Perimeter::Hexagon2(Params {
            fixed_size: true,
            ..Params::default()
        });
        check(fixed_default, B, pt(200.0, 10.0), true, pt(88.0, 10.0));
        // fixedSize 50: side (50,0)-(100,25) at y = 10 is x = 70.
        let fixed = Perimeter::Hexagon2(sized(50.0, true));
        check(fixed, B, pt(200.0, 10.0), true, pt(70.0, 10.0));
        // Relative size 0.5: the same outline.
        let relative = Perimeter::Hexagon2(sized(0.5, false));
        check(relative, B, pt(200.0, 10.0), true, pt(70.0, 10.0));
    }

    #[test]
    fn legacy_hexagon_points() {
        // East: beta = atan2(25, 25); alpha = -atan2(dy, dx).
        let e = Perimeter::Hexagon(Params::default());
        // alpha = 0 and alpha = -pi are corner cases: (x + w, y + floor(h / 2))
        // and (x, y + floor(h / 2)).
        check(e, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(e, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        // alpha = pi/2 and -pi/2 lie between beta and pi - beta: top and bottom edges.
        check(e, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(e, B, pt(50.0, 100.0), false, pt(50.0, 50.0));
        // -beta < alpha < 0: line a = (50,75), b = (125,0), x + y = 125; the ray
        // (50 + 100t, 25 + 50t) meets it at t = 1/3.
        check(e, B, pt(150.0, 75.0), false, pt(250.0 / 3.0, 125.0 / 3.0));
        // Orthogonal, py < cy and px > 75: a = (50,-25), b = (125,50), the line
        // x - y = 75, crossed by y = 10 at x = 85.
        check(e, B, pt(200.0, 10.0), true, pt(85.0, 10.0));
        // Orthogonal from above in the middle: top edge, probe from (50,50).
        check(e, B, pt(50.0, -50.0), true, pt(50.0, 0.0));
        // Orthogonal special case py == cy.
        check(e, B, pt(200.0, 25.0), true, pt(100.0, 25.0));

        // North: beta = atan2(12.5, 50).
        let n = Perimeter::Hexagon(dir(Direction::North));
        // alpha = pi/2 is the corner case (x + floor(w / 2), y).
        check(n, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        // alpha = 0 lies within (-beta, beta): the right side.
        check(n, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(n, B, pt(200.0, 25.0), true, pt(100.0, 25.0));
        // -pi/2 < alpha < -beta: a = (150,25), b = (0, floor(62.5)) = (0,62).
        // With s along a-b and the ray (50 + 100t, 25 + 50t): 50t = 37s and
        // 50 + 100t = 150 - 150s give s = 100/224.
        let s = 100.0 / 224.0;
        check(
            n,
            B,
            pt(150.0, 75.0),
            false,
            pt(150.0 - 150.0 * s, 25.0 + 37.0 * s),
        );
        // Orthogonal special case px == cx above the shape.
        check(n, B, pt(50.0, -50.0), true, pt(50.0, 0.0));
    }

    #[test]
    fn triangle_points() {
        // East (and no direction): start (0,0), corner (100,25), end (0,50);
        // t = atan2(50, 100); the base is hit for |alpha| > pi - t.
        for e in [
            Perimeter::Triangle(Params::default()),
            Perimeter::Triangle(dir(Direction::East)),
        ] {
            // alpha = pi: (x, y + h / 2 - w * tan(pi) / 2) = (0, 25).
            check(e, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
            // next.y <= cy: the side start-corner, y = x / 4, at y = 25.
            check(e, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
            check(e, B, pt(50.0, -50.0), false, pt(50.0, 12.5));
            // The side corner-end, y = 50 - x / 4, at x = 50.
            check(e, B, pt(50.0, 100.0), false, pt(50.0, 37.5));
            // Ray (50 + 100u, 25 + 50u) meets corner-end at u = 1/6.
            check(e, B, pt(150.0, 75.0), false, pt(200.0 / 3.0, 100.0 / 3.0));
            // Orthogonal on the base: (start.x, next.y).
            check(e, B, pt(-100.0, 10.0), true, pt(0.0, 10.0));
            // Orthogonal on a side: the probe starts at (x, next.y) = (0,10) and
            // y = 10 meets y = x / 4 at x = 40.
            check(e, B, pt(200.0, 10.0), true, pt(40.0, 10.0));
        }

        // West: start (100,0), corner (0,25), end (100,50); base for |alpha| < t.
        let w = Perimeter::Triangle(dir(Direction::West));
        check(w, B, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(w, B, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        check(w, B, pt(50.0, -50.0), false, pt(50.0, 12.5));
        check(w, B, pt(200.0, 10.0), true, pt(100.0, 10.0));
        // Orthogonal on a side: probe from (x + w, 10); (100,0)-(0,25) at y = 10 is x = 60.
        check(w, B, pt(-100.0, 10.0), true, pt(60.0, 10.0));

        // North: start (0,50), corner (50,0), end (100,50); alpha = atan2(dx, dy),
        // t = atan2(100, 50); base for |alpha| < t.
        let n = Perimeter::Triangle(dir(Direction::North));
        // alpha = 0: (x + w / 2 + h * tan(0) / 2, y + h).
        check(n, B, pt(50.0, 200.0), false, pt(50.0, 50.0));
        check(n, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        // The side corner-end (50,0)-(100,50) at y = 25 is x = 75; start-corner is x = 25.
        check(n, B, pt(200.0, 25.0), false, pt(75.0, 25.0));
        check(n, B, pt(-100.0, 25.0), false, pt(25.0, 25.0));
        // Orthogonal on the base: (next.x, start.y).
        check(n, B, pt(30.0, 200.0), true, pt(30.0, 50.0));
        // Orthogonal on a side: probe from (30, y + h); x = 30 on start-corner is y = 20.
        check(n, B, pt(30.0, -50.0), true, pt(30.0, 20.0));

        // South: start (0,0), corner (50,50), end (100,0); base for |alpha| > pi - t.
        let s = Perimeter::Triangle(dir(Direction::South));
        check(s, B, pt(50.0, -50.0), false, pt(50.0, 0.0));
        check(s, B, pt(50.0, 200.0), false, pt(50.0, 50.0));
        check(s, B, pt(200.0, 25.0), false, pt(75.0, 25.0));
        check(s, B, pt(30.0, -50.0), true, pt(30.0, 0.0));
        // Orthogonal on a side: probe from (30, y); x = 30 on start-corner is y = 30.
        check(s, B, pt(30.0, 200.0), true, pt(30.0, 30.0));
    }

    #[test]
    fn lifeline_points() {
        // Bounds (0,0,100,300), centre x 50, size 40. strokeWidth 1 gives
        // sw = 0.5 - 1 = -0.5 on the right and -(-0.5 + 1) = -0.5 on the left.
        const L: Rect = Rect::new(0.0, 0.0, 100.0, 300.0);
        let d = Perimeter::Lifeline(Params::default());
        check(d, L, pt(200.0, 100.0), false, pt(49.5, 100.0));
        check(d, L, pt(-10.0, 100.0), true, pt(49.5, 100.0));
        // y is limited to [y + size, y + h].
        check(d, L, pt(200.0, 10.0), false, pt(49.5, 40.0));
        check(d, L, pt(200.0, 1000.0), false, pt(49.5, 300.0));
        check(d, L, pt(50.0, -500.0), false, pt(49.5, 40.0));
        // strokeWidth 4: sw = 2 - 1 = 1 on the right, -(1 + 1) = -2 on the left.
        let thick = Perimeter::Lifeline(Params {
            stroke_width: 4.0,
            ..Params::default()
        });
        check(thick, L, pt(200.0, 100.0), false, pt(51.0, 100.0));
        check(thick, L, pt(-10.0, 100.0), false, pt(48.0, 100.0));
        // strokeWidth 0 reads as 1 (`strokeWidth || 1`).
        let zero = Perimeter::Lifeline(Params {
            stroke_width: 0.0,
            ..Params::default()
        });
        check(zero, L, pt(200.0, 100.0), false, pt(49.5, 100.0));
        // size 60 moves the top limit; the mirrored foot takes size off the bottom.
        let tall = Perimeter::Lifeline(sized(60.0, false));
        check(tall, L, pt(200.0, 10.0), false, pt(49.5, 60.0));
        let mirror = Perimeter::Lifeline(Params {
            lifeline_mirror: true,
            ..Params::default()
        });
        check(mirror, L, pt(200.0, 1000.0), false, pt(49.5, 260.0));
        check(mirror, L, pt(200.0, 10.0), false, pt(49.5, 40.0));
    }

    #[test]
    fn backbone_points() {
        // strokeWidth 1, backboneSize 10: sw = -0.5 + (5 - 1) = 3.5 below the
        // centre line and -(3.5 + 1) = -4.5 above it; x is limited to the bounds.
        let with = |direction| {
            Perimeter::Backbone(Params {
                direction,
                backbone_size: Some(10.0),
                ..Params::default()
            })
        };
        for d in [None, Some(Direction::East), Some(Direction::West)] {
            check(with(d), B, pt(30.0, -50.0), false, pt(30.0, 20.5));
            check(with(d), B, pt(30.0, 100.0), false, pt(30.0, 28.5));
            check(with(d), B, pt(200.0, 100.0), true, pt(100.0, 28.5));
            check(with(d), B, pt(-200.0, 0.0), false, pt(0.0, 20.5));
        }
        // North and south: the same offsets on x, y limited to the bounds.
        for d in [Some(Direction::North), Some(Direction::South)] {
            check(with(d), B, pt(-10.0, 30.0), false, pt(45.5, 30.0));
            check(with(d), B, pt(200.0, 80.0), false, pt(53.5, 50.0));
            check(with(d), B, pt(200.0, -80.0), true, pt(53.5, 0.0));
        }
        // No backboneSize: sw = -0.5 below and -(-0.5 + 1) = -0.5 above.
        let plain = Perimeter::Backbone(Params::default());
        check(plain, B, pt(30.0, 100.0), false, pt(30.0, 24.5));
        check(plain, B, pt(30.0, -50.0), false, pt(30.0, 24.5));
    }

    #[test]
    fn callout_points() {
        // Bounds (0,0,100,80), size 30, position and position2 0.5, base 20.
        // East: the body is (0,0,100,50); the outline is (0,0) (100,0) (100,50)
        // (70,50) (50,80) (50,50) (0,50).
        const C: Rect = Rect::new(0.0, 0.0, 100.0, 80.0);
        let e = Perimeter::Callout(Params::default());
        // Not orthogonal: the rectangle perimeter of the body.
        check(e, C, pt(200.0, 25.0), false, pt(100.0, 25.0));
        check(e, C, pt(-100.0, 25.0), false, pt(0.0, 25.0));
        check(e, C, pt(50.0, -100.0), false, pt(50.0, 0.0));
        check(e, C, pt(50.0, 200.0), false, pt(50.0, 50.0));
        // Towards the body's corner from its centre (50,25).
        check(e, C, pt(150.0, 75.0), false, pt(100.0, 50.0));
        // Orthogonal on the body away from the pointer: unchanged.
        check(e, C, pt(200.0, 25.0), true, pt(100.0, 25.0));
        check(e, C, pt(20.0, 200.0), true, pt(20.0, 50.0));
        // Orthogonal into the base of the pointer: x = 55 meets the pointer
        // side (70,50)-(50,80) at y = 72.5, which is 22.5 off the body point.
        check(e, C, pt(55.0, 200.0), true, pt(55.0, 72.5));
        // Level with the pointer: the body point is its corner (100,50), which
        // is not on y = 60; y = 60 meets (70,50)-(50,80) at x = 70 - 20 / 3.
        check(e, C, pt(200.0, 60.0), true, pt(190.0 / 3.0, 60.0));

        // flipV moves the body to (0,30,100,50) and keeps the body point.
        let flipped = Perimeter::Callout(Params {
            flip_v: true,
            ..Params::default()
        });
        check(flipped, C, pt(50.0, -100.0), false, pt(50.0, 30.0));
        check(flipped, C, pt(55.0, -100.0), true, pt(55.0, 30.0));
        check(flipped, C, pt(55.0, 200.0), true, pt(55.0, 80.0));

        // South: the margin turns to the left, body (30,0,70,80). The outline
        // is built for w = 80, h = 100 and turned by 90 degrees: the pointer is
        // (30,60) (0,40) (30,40).
        let s = Perimeter::Callout(dir(Direction::South));
        check(s, C, pt(-100.0, 40.0), false, pt(30.0, 40.0));
        check(s, C, pt(200.0, 40.0), false, pt(100.0, 40.0));
        // y = 45 meets the pointer side (30,60)-(0,40) at x = 7.5.
        check(s, C, pt(-100.0, 45.0), true, pt(7.5, 45.0));
        // West: body (0,30,100,50), pointer tip (50,0).
        let w = Perimeter::Callout(dir(Direction::West));
        check(w, C, pt(50.0, -100.0), false, pt(50.0, 30.0));
        check(w, C, pt(50.0, 200.0), false, pt(50.0, 80.0));
        // North: body (0,0,70,80), pointer tip (100,40).
        let n = Perimeter::Callout(dir(Direction::North));
        check(n, C, pt(200.0, 40.0), false, pt(70.0, 40.0));
        check(n, C, pt(-100.0, 40.0), false, pt(0.0, 40.0));

        // size 10: body (0,0,100,70).
        let small = Perimeter::Callout(sized(10.0, false));
        check(small, C, pt(50.0, 200.0), false, pt(50.0, 70.0));
    }

    #[test]
    fn degenerate_input_does_not_panic() {
        let values = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            -40.0,
            1e308,
            25.0,
        ];
        let mut params = vec![Params::default()];
        for &v in &values {
            for direction in [
                None,
                Some(Direction::North),
                Some(Direction::East),
                Some(Direction::South),
                Some(Direction::West),
            ] {
                for flag in [false, true] {
                    params.push(Params {
                        direction,
                        size: Some(v),
                        fixed_size: flag,
                        stroke_width: v,
                        backbone_size: Some(v),
                        lifeline_mirror: flag,
                        position: Some(v),
                        position2: Some(v),
                        base: Some(v),
                        flip_h: flag,
                        flip_v: !flag,
                    });
                }
            }
        }
        let mut count = 0_usize;
        for p in &params {
            let perimeters = [
                Perimeter::Rectangle,
                Perimeter::Ellipse,
                Perimeter::Rhombus,
                Perimeter::Triangle(*p),
                Perimeter::Parallelogram(*p),
                Perimeter::Trapezoid(*p),
                Perimeter::Step(*p),
                Perimeter::Hexagon2(*p),
                Perimeter::Hexagon(*p),
                Perimeter::Orthogonal,
                Perimeter::Lifeline(*p),
                Perimeter::Backbone(*p),
                Perimeter::Callout(*p),
                Perimeter::Center,
            ];
            for &a in &values {
                for &b in &values {
                    for bounds in [
                        Rect::new(a, b, 100.0, 50.0),
                        Rect::new(0.0, 0.0, a, b),
                        Rect::new(a, a, b, b),
                    ] {
                        for next in [pt(a, b), pt(b, a), pt(10.0, a), pt(500.0, -500.0)] {
                            for perimeter in perimeters {
                                let _ = perimeter.point(bounds, next, false);
                                let _ = perimeter.point(bounds, next, true);
                                count += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(count > 0);
    }
}
