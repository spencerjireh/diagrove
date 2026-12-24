// Ported from jgraph/drawio mxgraph/src/handler/mxConstraintHandler.js,
// mxgraph/src/handler/mxConnectionHandler.js, mxgraph/src/view/mxGraph.js,
// mxgraph/src/view/mxGraphView.js, js/grapheditor/Graph.js (HoverIcons, connection
// constraints, edge label positions) and js/grapheditor/Shapes.js (connection
// points of the shapes) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Connection points and the geometry of connecting.
//!
//! What a shape offers to edges ([`constraints`]: its fixed connection points),
//! where those points are on the page ([`connection_point`]), the fixed point an
//! end gets when it is dropped on a shape's outline ([`outline_constraint`]), the
//! hover arrows that start a new edge ([`hover_arrows`]), and the label position
//! along an edge's route ([`label_point`], [`relative_point`]). Nothing here holds
//! state: the gestures in [`crate::edges`] use these functions.

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind};
use diagrove_routing::{port_constraint_mask, Direction, FixedPoint, Perimeter, Terminal};
use diagrove_shapes::ShapeKind;

pub use crate::geometry::js_round;
use crate::geometry::{absolute_rect, Draft, Model};

/// draw.io's `mxGraph.tolerance`, in screen points: how far a press may move
/// before it is a drag, and the slack around connection points.
pub const TOLERANCE: f64 = 4.0;
/// Size of the connection point images (`mxConstraintHandler.pointImage`).
pub const POINT_SIZE: f64 = 5.0;
/// `HoverIcons.prototype.arrowSpacing`.
const ARROW_SPACING: f64 = 2.0;
/// `HoverIcons.triangles`: width and height of each hover arrow.
pub const ARROW_UP: (f64, f64) = (18.0, 28.0);
pub const ARROW_RIGHT: (f64, f64) = (26.0, 18.0);
pub const ARROW_DOWN: (f64, f64) = (18.0, 26.0);
pub const ARROW_LEFT: (f64, f64) = (28.0, 18.0);

/// A connection point (`mxConnectionConstraint`): a position as fractions of the
/// shape's size plus an absolute offset; `perimeter` projects it onto the outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraint {
    pub x: f64,
    pub y: f64,
    pub perimeter: bool,
    pub dx: f64,
    pub dy: f64,
}

impl Constraint {
    pub const fn new(x: f64, y: f64, perimeter: bool) -> Self {
        Self {
            x,
            y,
            perimeter,
            dx: 0.0,
            dy: 0.0,
        }
    }

    const fn offset(x: f64, y: f64, perimeter: bool, dx: f64, dy: f64) -> Self {
        Self {
            x,
            y,
            perimeter,
            dx,
            dy,
        }
    }

    pub fn fixed(self) -> FixedPoint {
        FixedPoint {
            x: self.x,
            y: self.y,
            dx: self.dx,
            dy: self.dy,
            on_perimeter: self.perimeter,
        }
    }
}

const fn c(x: f64, y: f64) -> Constraint {
    Constraint::new(x, y, true)
}

const fn cf(x: f64, y: f64) -> Constraint {
    Constraint::new(x, y, false)
}

/// `mxRectangleShape.prototype.constraints`.
pub const RECTANGLE: [Constraint; 16] = [
    c(0.0, 0.0),
    c(0.25, 0.0),
    c(0.5, 0.0),
    c(0.75, 0.0),
    c(1.0, 0.0),
    c(0.0, 0.25),
    c(0.0, 0.5),
    c(0.0, 0.75),
    c(1.0, 0.25),
    c(1.0, 0.5),
    c(1.0, 0.75),
    c(0.0, 1.0),
    c(0.25, 1.0),
    c(0.5, 1.0),
    c(0.75, 1.0),
    c(1.0, 1.0),
];

/// `mxEllipse.prototype.constraints`, also those of rhombi and double ellipses.
pub const ELLIPSE: [Constraint; 8] = [
    c(0.0, 0.0),
    c(1.0, 0.0),
    c(0.0, 1.0),
    c(1.0, 1.0),
    c(0.5, 0.0),
    c(0.5, 1.0),
    c(0.0, 0.5),
    c(1.0, 0.5),
];

/// `mxTriangle.prototype.constraints`.
const TRIANGLE: [Constraint; 6] = [
    c(0.0, 0.25),
    c(0.0, 0.5),
    c(0.0, 0.75),
    c(0.5, 0.0),
    c(0.5, 1.0),
    c(1.0, 0.5),
];

/// `mxHexagon.prototype.constraints`.
const HEXAGON: [Constraint; 12] = [
    c(0.375, 0.0),
    c(0.5, 0.0),
    c(0.625, 0.0),
    c(0.0, 0.25),
    c(0.0, 0.5),
    c(0.0, 0.75),
    c(1.0, 0.25),
    c(1.0, 0.5),
    c(1.0, 0.75),
    c(0.375, 1.0),
    c(0.5, 1.0),
    c(0.625, 1.0),
];

/// `mxCylinder.prototype.constraints` (`shape=cylinder`).
const CYLINDER: [Constraint; 12] = [
    cf(0.15, 0.05),
    c(0.5, 0.0),
    cf(0.85, 0.05),
    c(0.0, 0.3),
    c(0.0, 0.5),
    c(0.0, 0.7),
    c(1.0, 0.3),
    c(1.0, 0.5),
    c(1.0, 0.7),
    cf(0.15, 0.95),
    c(0.5, 1.0),
    cf(0.85, 0.95),
];

/// `CylinderShape3.createConstraints` (`shape=cylinder3`) for the lid size `s`.
fn cylinder3(s: f64, lid: bool) -> Vec<Constraint> {
    let t = if lid { s } else { 0.0 };
    let o = Constraint::offset;
    vec![
        o(0.5, 0.0, false, 0.0, if lid { 0.0 } else { s }),
        o(0.0, 0.5, false, 0.0, (t - s) * 0.5),
        cf(0.5, 1.0),
        o(1.0, 0.5, false, 0.0, (t - s) * 0.5),
        o(0.0, 0.0, false, 0.0, t),
        o(1.0, 0.0, false, 0.0, t),
        o(1.0, 1.0, false, 0.0, -s),
        o(0.0, 1.0, false, 0.0, -s),
        o(0.0, 0.25, false, 0.0, t * 0.75 - s * 0.25),
        o(1.0, 0.25, false, 0.0, t * 0.75 - s * 0.25),
        o(1.0, 0.75, false, 0.0, t * 0.25 - s * 0.75),
        o(0.0, 0.75, false, 0.0, t * 0.25 - s * 0.75),
        o(0.145, 0.0, false, 0.0, s * if lid { 0.29 } else { 0.704 }),
        o(0.855, 0.0, false, 0.0, s * if lid { 0.29 } else { 0.704 }),
        o(0.855, 1.0, false, 0.0, -s * 0.29),
        o(0.145, 1.0, false, 0.0, -s * 0.29),
    ]
}

/// The shape name draw.io resolves for a vertex: `shape=` or the first named
/// style token that is a shape, else `rectangle`.
fn shape_name(e: &Element) -> &str {
    if let Some(name) = e.style.get("shape") {
        return name;
    }
    for token in e.style.tokens() {
        match token {
            "ellipse" | "rhombus" | "triangle" | "swimlane" | "image" | "line" | "label"
            | "text" | "group" | "icon" => return token,
            _ => {}
        }
    }
    "rectangle"
}

/// `Graph.getAllConnectionConstraints`: the connection points of a vertex, from
/// its `points` style or its shape. Empty when it has none (floating ends only).
pub fn constraints(e: &Element) -> Vec<Constraint> {
    if let Some(points) = e.style.get("points") {
        return parse_points(points);
    }
    match shape_name(e) {
        "rectangle" | "label" | "swimlane" | "image" | "text" | "group" | "icon"
        | "parallelogram" | "trapezoid" | "plus" | "internalStorage" | "wedgeCallout" => {
            RECTANGLE.to_vec()
        }
        "ellipse" | "doubleEllipse" | "rhombus" | "mindmapBang" | "odd" | "smiley" | "tapeData"
        | "orEllipse" | "sumEllipse" | "lineEllipse" => ELLIPSE.to_vec(),
        "triangle" => TRIANGLE.to_vec(),
        "hexagon" => HEXAGON.to_vec(),
        "cylinder" => CYLINDER.to_vec(),
        "cylinder3" => {
            let height = e.geometry.as_ref().map_or(0.0, |g| g.height);
            let size = e
                .style
                .f64("size")
                .filter(|v| v.is_finite())
                .unwrap_or(15.0);
            let s = size.min(height * 0.5).max(0.0);
            cylinder3(s, e.style.flag("lid", true))
        }
        _ => Vec::new(),
    }
}

/// The `points` style: `[[x, y, perimeter?, dx?, dy?], ...]`. Invalid input gives
/// no points, as upstream's `JSON.parse` failure does.
fn parse_points(text: &str) -> Vec<Constraint> {
    let mut out = Vec::new();
    let s = text.trim();
    let Some(inner) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return out;
    };
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let Some(open) = rest.strip_prefix('[') else {
            return Vec::new();
        };
        let Some(close) = open.find(']') else {
            return Vec::new();
        };
        let values: Vec<&str> = open[..close].split(',').map(str::trim).collect();
        let num = |i: usize| values.get(i).and_then(|v| v.parse::<f64>().ok());
        let (Some(x), Some(y)) = (num(0), num(1)) else {
            return Vec::new();
        };
        let perimeter = values.get(2).is_none_or(|v| *v != "0");
        out.push(Constraint::offset(
            x,
            y,
            perimeter,
            num(3).unwrap_or(0.0),
            num(4).unwrap_or(0.0),
        ));
        rest = open[close + 1..].trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    out
}

/// The routing view of a vertex: its absolute bounds and the style keys that
/// place connection points and perimeter points. Follows the scene builder.
pub fn terminal(m: &Model, d: &Draft, id: &str) -> Option<Terminal> {
    let e = m.get(id).filter(|e| e.kind == ElementKind::Shape)?;
    let bounds = absolute_rect(m, d, id)?;
    let style = &e.style;
    let kind = ShapeKind::from_style(style);
    let name = style
        .get("perimeter")
        .unwrap_or_else(|| kind.default_perimeter());
    let center_perimeter = name == "centerPerimeter";
    let perimeter = if name == "none" || center_perimeter {
        None
    } else {
        Some(Perimeter::from_style(name).unwrap_or(Perimeter::Rectangle))
    };
    let rotation = d.rotation(m, id);
    Some(Terminal {
        bounds,
        rotation,
        perimeter,
        spacing: style.f64_or("perimeterSpacing", 0.0),
        flip_h: style.flag("flipH", false),
        flip_v: style.flag("flipV", false),
        direction: style.get("direction").and_then(Direction::from_style),
        anchor_point_direction: style.flag("anchorPointDirection", true),
        port_constraint: style.get("portConstraint").map(port_constraint_mask),
        port_constraint_rotation: style.flag("portConstraintRotation", false),
        routing_center: Point::new(
            style.f64_or("routingCenterX", 0.0),
            style.f64_or("routingCenterY", 0.0),
        ),
        relative_x: e.geometry.as_ref().filter(|g| g.relative).map(|g| g.x),
        center_perimeter,
        anchor: None,
    })
}

/// `Graph.getConnectionPoint`: where a connection point is on the page, rounded
/// to whole units as upstream rounds it by default.
pub fn connection_point(t: &Terminal, c: Constraint, round: bool) -> Point {
    let p = diagrove_routing::connection_point(t, c.fixed());
    if round {
        Point::new(js_round(p.x), js_round(p.y))
    } else {
        p
    }
}

/// `mxGraph.getOutlineConstraint`: the fixed point, without projection, where a
/// point on or near a shape's outline lies, in fractions rounded to thousandths.
pub fn outline_constraint(t: &Terminal, point: Point) -> Constraint {
    let mut bounds = t.bounds.grow(t.spacing);
    if matches!(t.direction, Some(Direction::North | Direction::South)) {
        bounds = Rect::new(
            bounds.x + bounds.width / 2.0 - bounds.height / 2.0,
            bounds.y + bounds.height / 2.0 - bounds.width / 2.0,
            bounds.height,
            bounds.width,
        );
    }
    let mut point = point;
    if t.rotation != 0.0 && t.rotation.is_finite() {
        point = point.rotate_around(-t.rotation, bounds.center());
    }
    let (mut flip_h, mut flip_v) = (t.flip_h, t.flip_v);
    if matches!(t.direction, Some(Direction::North | Direction::South)) {
        std::mem::swap(&mut flip_h, &mut flip_v);
    }
    let (sx, dx) = if flip_h {
        (-1.0, -bounds.width)
    } else {
        (1.0, 0.0)
    };
    let (sy, dy) = if flip_v {
        (-1.0, -bounds.height)
    } else {
        (1.0, 0.0)
    };
    let p = Point::new(
        (point.x - bounds.x) * sx - dx + bounds.x,
        (point.y - bounds.y) * sy - dy + bounds.y,
    );
    let x = if bounds.width == 0.0 {
        0.0
    } else {
        js_round((p.x - bounds.x) * 1000.0 / bounds.width) / 1000.0
    };
    let y = if bounds.height == 0.0 {
        0.0
    } else {
        js_round((p.y - bounds.y) * 1000.0 / bounds.height) / 1000.0
    };
    Constraint::new(x, y, false)
}

/// The routing centre of a terminal (`mxGraphView.getRoutingCenterX/Y`).
pub fn routing_center(t: &Terminal) -> Point {
    let c = t.bounds.center();
    Point::new(
        c.x + t.routing_center.x * t.bounds.width,
        c.y + t.routing_center.y * t.bounds.height,
    )
}

// ---- hover arrows ----------------------------------------------------------------

/// The four hover arrows of `HoverIcons`, in the order up, right, down, left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Right,
    Down,
    Left,
}

/// Where draw.io puts the hover arrows of a vertex (`HoverIcons.repaint`), as
/// page rectangles for the view `screen = (page - origin) * zoom`. Positions are
/// rounded in screen pixels as upstream rounds them. `bbox` is the shape's
/// bounding box (rotated, grown by half its stroke), `center` the centre of its
/// bounds; `sides_only` is `portConstraint=eastwest`.
pub fn hover_arrows(
    bbox: Rect,
    center: Point,
    origin: Point,
    zoom: f64,
    sides_only: bool,
) -> Vec<(Arrow, Rect)> {
    let to_screen = |p: Point| Point::new((p.x - origin.x) * zoom, (p.y - origin.y) * zoom);
    let lo = to_screen(bbox.origin());
    let grow = TOLERANCE + ARROW_SPACING;
    let bds = Rect::new(
        lo.x - grow,
        lo.y - grow,
        bbox.width * zoom + 2.0 * grow,
        bbox.height * zoom + 2.0 * grow,
    );
    let c = to_screen(center);
    let up_x = js_round(c.x - ARROW_UP.0 / 2.0);
    let right_y = js_round(c.y - ARROW_RIGHT.1 / 2.0);
    let mut out = Vec::new();
    let mut push = |arrow, x: f64, y: f64, (w, h): (f64, f64)| {
        out.push((
            arrow,
            Rect::new(origin.x + x / zoom, origin.y + y / zoom, w / zoom, h / zoom),
        ));
    };
    if !sides_only {
        push(Arrow::Up, up_x, js_round(bds.y - ARROW_UP.1), ARROW_UP);
    }
    push(Arrow::Right, js_round(bds.right()), right_y, ARROW_RIGHT);
    if !sides_only {
        push(Arrow::Down, up_x, js_round(bds.bottom()), ARROW_DOWN);
    }
    push(
        Arrow::Left,
        js_round(bds.x - ARROW_LEFT.0),
        right_y,
        ARROW_LEFT,
    );
    out
}

/// draw.io's bounding box of a vertex shape: its bounds grown by half the stroke
/// width when it has a stroke, then rotated (`mxShape.updateBoundingBox`).
pub fn vertex_bbox(e: &Element, rect: Rect, rotation: f64) -> Rect {
    let stroked = e.style.get("strokeColor").is_none_or(|c| c != "none");
    let sw = e.style.f64_or("strokeWidth", 1.0).max(0.0);
    let grow = if stroked { sw / 2.0 } else { 0.0 };
    rect.grow(grow).rotated_bounds(rotation)
}

// ---- labels along a route ---------------------------------------------------------

/// Lengths of the segments of a route and their total (`updateEdgeBounds`).
pub fn segments(route: &[Point]) -> (Vec<f64>, f64) {
    let mut segs = Vec::with_capacity(route.len().saturating_sub(1));
    let mut total = 0.0;
    for w in route.windows(2) {
        let d = w[0].distance(w[1]);
        segs.push(d);
        total += d;
    }
    (segs, total)
}

/// `mxGraphView.getPoint` for an edge at scale 1: the point of a relative label
/// geometry (`x` along the route from -1 to 1, `y` across it, then the offset).
pub fn label_point(route: &[Point], gx: f64, gy: f64, offset: Point) -> Point {
    if route.len() < 2 {
        return route.first().copied().unwrap_or(Point::ZERO);
    }
    let (segs, total) = segments(route);
    let dist = js_round((gx / 2.0 + 0.5) * total);
    let mut lengths = vec![0.0];
    for s in &segs {
        let last = *lengths.last().unwrap_or(&0.0);
        lengths.push(last + s);
    }
    let n = route.len();
    let (mut index, mut hi) = (1, n - 1);
    while index < hi {
        let mid = (index + hi) >> 1;
        if dist >= js_round(lengths[mid]) {
            index = mid + 1;
        } else {
            hi = mid;
        }
    }
    let segment = segs[index - 1];
    let length = lengths[index - 1];
    let factor = if segment == 0.0 {
        0.0
    } else {
        (dist - length) / segment
    };
    let (p0, pe) = (route[index - 1], route[index]);
    let (dx, dy) = (pe.x - p0.x, pe.y - p0.y);
    let nx = if segment == 0.0 { 0.0 } else { dy / segment };
    let ny = if segment == 0.0 { 0.0 } else { dx / segment };
    Point::new(
        p0.x + dx * factor + (nx * gy + offset.x),
        p0.y + dy * factor - (ny * gy - offset.y),
    )
}

/// `mxUtils.ptSegDistSq`.
pub fn pt_seg_dist_sq(a: Point, b: Point, p: Point) -> f64 {
    let (x1, y1, x2, y2) = (a.x, a.y, b.x, b.y);
    let (mut px, mut py) = (p.x, p.y);
    let x2 = x2 - x1;
    let y2 = y2 - y1;
    px -= x1;
    py -= y1;
    let mut dotprod = px * x2 + py * y2;
    let projlen_sq = if dotprod <= 0.0 {
        0.0
    } else {
        px = x2 - px;
        py = y2 - py;
        dotprod = px * x2 + py * y2;
        if dotprod <= 0.0 {
            0.0
        } else {
            dotprod * dotprod / (x2 * x2 + y2 * y2)
        }
    };
    (px * px + py * py - projlen_sq).max(0.0)
}

/// `mxUtils.relativeCcw`.
fn relative_ccw(a: Point, b: Point, p: Point) -> i32 {
    let (x2, y2) = (b.x - a.x, b.y - a.y);
    let (mut px, mut py) = (p.x - a.x, p.y - a.y);
    let mut ccw = px * y2 - py * x2;
    if ccw == 0.0 {
        ccw = px * x2 + py * y2;
        if ccw > 0.0 {
            px -= x2;
            py -= y2;
            ccw = px * x2 + py * y2;
            if ccw < 0.0 {
                ccw = 0.0;
            }
        }
    }
    if ccw < 0.0 {
        -1
    } else if ccw > 0.0 {
        1
    } else {
        0
    }
}

/// `mxGraphView.getRelativePoint` at scale 1: the relative label geometry
/// (`x`, `y`) of the point nearest `p` on the route.
pub fn relative_point(route: &[Point], p: Point) -> Point {
    let n = route.len();
    if n < 2 {
        return Point::ZERO;
    }
    let (segs, total) = segments(route);
    let (mut p0, mut pe) = (route[0], route[1]);
    let mut min = pt_seg_dist_sq(p0, pe, p);
    let (mut length, mut index, mut tmp) = (0.0, 0, 0.0);
    for i in 2..n {
        p0 = pe;
        pe = route[i];
        let dist = pt_seg_dist_sq(p0, pe, p);
        tmp += segs[i - 2];
        if dist <= min {
            min = dist;
            index = i - 1;
            length = tmp;
        }
    }
    let seg = segs[index];
    let (p0, pe) = (route[index], route[index + 1]);
    let (x2, y2, x1, y1) = (p0.x, p0.y, pe.x, pe.y);
    let (xs, ys) = (x2 - x1, y2 - y1);
    let (px, py) = (xs - (p.x - x1), ys - (p.y - y1));
    let dot = px * xs + py * ys;
    let projlen_sq = if dot <= 0.0 {
        0.0
    } else {
        dot * dot / (xs * xs + ys * ys)
    };
    let projlen = projlen_sq.sqrt().min(seg);
    let mut y = pt_seg_dist_sq(p0, pe, p).sqrt();
    if relative_ccw(p0, pe, p) == -1 {
        y = -y;
    }
    let x = if total > 0.0 {
        ((total / 2.0 - length - projlen) / total) * -2.0
    } else {
        0.0
    };
    Point::new(x, y)
}

/// The nearest point to `p` on the segment `a`-`b`.
pub fn nearest_on_segment(a: Point, b: Point, p: Point) -> Point {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx * dx + dy * dy;
    if len == 0.0 {
        return a;
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len).clamp(0.0, 1.0);
    Point::new(a.x + t * dx, a.y + t * dy)
}

/// Distance from `p` to the outline of `t` (its perimeter, rotated with it),
/// approximated by the polygon or ellipse that routing projects onto.
pub fn outline_distance(t: &Terminal, p: Point) -> f64 {
    let local = if t.rotation != 0.0 && t.rotation.is_finite() {
        p.rotate_around(-t.rotation, t.bounds.center())
    } else {
        p
    };
    let b = t.bounds.grow(t.spacing);
    let poly: Vec<Point> = match t.perimeter {
        Some(Perimeter::Ellipse) => (0..64)
            .map(|i| {
                let a = f64::from(i) / 64.0 * std::f64::consts::TAU;
                Point::new(
                    b.center().x + a.cos() * b.width / 2.0,
                    b.center().y + a.sin() * b.height / 2.0,
                )
            })
            .collect(),
        Some(Perimeter::Rhombus) => vec![
            Point::new(b.center().x, b.y),
            Point::new(b.right(), b.center().y),
            Point::new(b.center().x, b.bottom()),
            Point::new(b.x, b.center().y),
        ],
        _ => vec![
            Point::new(b.x, b.y),
            Point::new(b.right(), b.y),
            Point::new(b.right(), b.bottom()),
            Point::new(b.x, b.bottom()),
        ],
    };
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let (a, bb) = (poly[i], poly[(i + 1) % poly.len()]);
        best = best.min(pt_seg_dist_sq(a, bb, local));
    }
    best.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_style_parses_like_upstream() {
        let p = parse_points("[[0,0,1,-10,10],[0,1,0],[1,1]]");
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], Constraint::offset(0.0, 0.0, true, -10.0, 10.0));
        assert_eq!(p[1], Constraint::new(0.0, 1.0, false));
        assert_eq!(p[2], Constraint::new(1.0, 1.0, true));
        assert!(parse_points("[[0,]]").is_empty());
        assert!(parse_points("nonsense").is_empty());
        assert!(parse_points("[]").is_empty());
    }

    #[test]
    fn rectangle_points_and_outline_constraint() {
        let t = Terminal::new(Rect::new(280.0, 40.0, 120.0, 60.0));
        let left = connection_point(&t, Constraint::new(0.0, 0.5, true), true);
        assert_eq!(left, Point::new(280.0, 70.0));
        let oc = outline_constraint(&t, Point::new(325.0, 40.0));
        assert_eq!(oc, Constraint::new(0.375, 0.0, false));
    }

    #[test]
    fn hover_arrows_match_upstream_positions() {
        // Measured in draw.io: a 120 x 60 rectangle at (40, 40) with a stroke of
        // 1, at scale 1, has its up arrow at (91, 6) and its right arrow at
        // (167, 61).
        let bbox = Rect::new(40.0, 40.0, 120.0, 60.0).grow(0.5);
        let arrows = hover_arrows(bbox, Point::new(100.0, 70.0), Point::ZERO, 1.0, false);
        assert_eq!(arrows[0], (Arrow::Up, Rect::new(91.0, 6.0, 18.0, 28.0)));
        assert_eq!(
            arrows[1],
            (Arrow::Right, Rect::new(167.0, 61.0, 26.0, 18.0))
        );
    }

    #[test]
    fn label_point_and_relative_point_round_trip() {
        let route = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
        ];
        let mid = label_point(&route, 0.0, 0.0, Point::ZERO);
        assert_eq!(mid, Point::new(100.0, 0.0));
        let r = relative_point(&route, Point::new(50.0, 10.0));
        let back = label_point(&route, r.x, r.y, Point::ZERO);
        assert!(
            (back.x - 50.0).abs() < 1e-9 && (back.y - 10.0).abs() < 1e-9,
            "{back:?}"
        );
    }
}
