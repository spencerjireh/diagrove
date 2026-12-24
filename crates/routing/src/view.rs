// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxGraphView.js
// (updateEdgeState and the terminal point functions it calls),
// src/main/webapp/mxgraph/src/view/mxGraph.js (getConnectionConstraint,
// isOrthogonal) and src/main/webapp/js/grapheditor/Graph.js
// (getLegacyConnectionPoint, centerPerimeter, updateFixedPointSpacing)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The absolute points of an edge, computed in upstream's order: fixed connection
//! points, the edge style, floating ends on the perimeters, spacing at fixed
//! points, removal of duplicate points.
//!
//! Not ported: source and target ports (`sourcePort`/`targetPort`), stencil
//! bounds, label perimeters, `snapToPoint`, `multiple` copies, ties, and the
//! rounded and outline perimeter variants of connection points.

use diagrove_geom::{Point, Rect};

use crate::edge_style::{self, Ctx};
use crate::{Direction, Edge, EdgeStyle, End, FixedPoint, Terminal};

/// Computes the absolute points of `edge` from `source` to `target` through
/// `waypoints` (absolute coordinates). Returns an empty list when upstream would
/// not draw the edge.
pub fn route(edge: &Edge, source: &End, target: &End, waypoints: &[Point]) -> Vec<Point> {
    let (src, source_point) = split(source);
    let (trg, target_point) = split(target);

    // Fixed connection points and unconnected ends.
    let p0 = fixed_terminal_point(src, edge.exit, source_point);
    let pe = fixed_terminal_point(trg, edge.entry, target_point);

    // Intermediate points from the edge style, or the waypoints as they are.
    let mut pts: Vec<Option<Point>> = vec![p0];
    match edge_style_for(edge, src.is_some() && trg.is_some(), waypoints) {
        Some(style) => {
            let cx = Ctx { edge, p0, pe };
            edge_style::apply(style, &cx, src, trg, waypoints, &mut pts);
        }
        None => pts.extend(waypoints.iter().copied().map(Some)),
    }
    pts.push(pe);

    // Floating ends, target first: each looks at its neighbour in the list, or at
    // the centre of the other terminal if that neighbour is not known yet.
    let orthogonal = is_orthogonal(edge);
    if let (Some(None), Some(t)) = (pts.last(), trg) {
        let next = next_point(&pts, src, false);
        let n = pts.len();
        pts[n - 1] = next.map(|next| floating_terminal_point(edge, t, next, false, orthogonal));
    }
    if let (Some(None), Some(s)) = (pts.first(), src) {
        let next = next_point(&pts, trg, true);
        pts[0] = next.map(|next| floating_terminal_point(edge, s, next, true, orthogonal));
    }

    if edge.fixed_point_spacing {
        update_fixed_point_spacing(
            edge,
            &mut pts,
            p0.is_some() && src.is_some(),
            pe.is_some() && trg.is_some(),
        );
    }

    remove_duplicate_points(edge, &mut pts, waypoints);

    if pts.len() < 2 || pts[0].is_none() || pts[pts.len() - 1].is_none() {
        return Vec::new();
    }
    pts.into_iter().flatten().collect()
}

fn split(end: &End) -> (Option<&Terminal>, Option<Point>) {
    match end {
        End::Terminal(t) => (Some(t), None),
        End::Point(p) => (None, Some(*p)),
    }
}

/// mxGraphView.getEdgeStyle. `connected` is whether both ends have a terminal.
fn edge_style_for(edge: &Edge, connected: bool, waypoints: &[Point]) -> Option<EdgeStyle> {
    // mxGraphView.isLoopStyleEnabled: self-loops use the loop style unless they
    // have two or more waypoints, or `orthogonalLoop` is set and an end is fixed.
    let loop_enabled = waypoints.len() < 2
        && (!edge.orthogonal_loop || (edge.exit.is_none() && edge.entry.is_none()))
        && connected
        && edge.is_loop;
    if loop_enabled {
        edge.loop_style
    } else {
        edge.style
    }
}

/// mxGraph.isOrthogonal with the isometric exception of Shapes.js. Upstream asks
/// for the edge style without terminals here, so loops do not count.
fn is_orthogonal(edge: &Edge) -> bool {
    if edge.style == Some(EdgeStyle::Isometric) {
        return false;
    }
    edge.orthogonal
        .unwrap_or_else(|| edge.style.is_some_and(EdgeStyle::is_orthogonal))
}

/// mxGraphView.getFixedTerminalPoint.
fn fixed_terminal_point(
    terminal: Option<&Terminal>,
    constraint: Option<FixedPoint>,
    terminal_point: Option<Point>,
) -> Option<Point> {
    match terminal {
        Some(t) if t.center_perimeter => Some(t.bounds.center()),
        Some(t) => constraint.map(|c| connection_point(t, c)),
        None => terminal_point,
    }
}

fn rotated(p: Point, cos: f64, sin: f64, c: Point) -> Point {
    let x = p.x - c.x;
    let y = p.y - c.y;
    Point::new(x * cos - y * sin + c.x, y * cos + x * sin + c.y)
}

/// mxRectangle.rotate90: the same centre with width and height swapped.
fn rotate90(r: Rect) -> Rect {
    let t = (r.width - r.height) / 2.0;
    Rect::new(r.x + t, r.y - t, r.height, r.width)
}

/// Graph.getLegacyConnectionPoint (`legacyAnchorPoints`, the default), without
/// rounding: the absolute position of a fixed connection point.
pub fn connection_point(vertex: &Terminal, constraint: FixedPoint) -> Point {
    let mut bounds = vertex.bounds.grow(vertex.spacing);
    let cx = bounds.center();
    let mut r1 = 0.0_f64;

    // The shape's direction turns its connection points.
    if let (Some(direction), true) = (vertex.direction, vertex.anchor_point_direction) {
        r1 = match direction {
            Direction::North => 270.0,
            Direction::West => 180.0,
            Direction::South => 90.0,
            Direction::East => 0.0,
        };
        if matches!(direction, Direction::North | Direction::South) {
            bounds = rotate90(bounds);
        }
    }

    let mut point = Point::new(
        bounds.x + constraint.x * bounds.width + constraint.dx,
        bounds.y + constraint.y * bounds.height + constraint.dy,
    );

    let mut r2 = if vertex.rotation.to_radians().is_finite() {
        vertex.rotation
    } else {
        0.0
    };

    if constraint.on_perimeter {
        if r1 != 0.0 {
            // Quarter turns only, so no trigonometry is needed.
            let (cos, sin) = match r1 as i32 {
                90 => (0.0, 1.0),
                180 => (-1.0, 0.0),
                _ => (0.0, -1.0),
            };
            point = rotated(point, cos, sin, cx);
        }
        point = perimeter_point(vertex, point, false, 0.0);
    } else {
        r2 += r1;
        let (mut flip_h, mut flip_v) = (vertex.flip_h, vertex.flip_v);
        if matches!(vertex.direction, Some(Direction::North | Direction::South)) {
            std::mem::swap(&mut flip_h, &mut flip_v);
        }
        if flip_h {
            point.x = 2.0 * bounds.center().x - point.x;
        }
        if flip_v {
            point.y = 2.0 * bounds.center().y - point.y;
        }
    }

    // General rotation after the projection onto the perimeter.
    if r2 != 0.0 {
        let (sin, cos) = r2.to_radians().sin_cos();
        point = rotated(point, cos, sin, cx);
    }
    point
}

/// mxGraphView.getPerimeterPoint: where the line from `next` meets the perimeter
/// of `terminal`, grown by `border` and the terminal's own spacing.
pub fn perimeter_point(terminal: &Terminal, next: Point, orthogonal: bool, border: f64) -> Point {
    let Some(perimeter) = terminal.perimeter else {
        return terminal.anchor.unwrap_or(terminal.bounds.center());
    };
    let bounds = terminal.bounds.grow(border + terminal.spacing);
    if !(bounds.width > 0.0 || bounds.height > 0.0) {
        return terminal.bounds.center();
    }
    let c = bounds.center();
    let mut point = next;
    if terminal.flip_h {
        point.x = 2.0 * c.x - point.x;
    }
    if terminal.flip_v {
        point.y = 2.0 * c.y - point.y;
    }
    point = perimeter.point(bounds, point, orthogonal);
    if terminal.flip_h {
        point.x = 2.0 * c.x - point.x;
    }
    if terminal.flip_v {
        point.y = 2.0 * c.y - point.y;
    }
    point
}

/// mxGraphView.getNextPoint: the neighbour of an end in the point list, or the
/// centre of the opposite terminal.
fn next_point(pts: &[Option<Point>], opposite: Option<&Terminal>, source: bool) -> Option<Point> {
    let mut point = None;
    if pts.len() >= 2 {
        point = pts[if source { 1 } else { pts.len() - 2 }];
    }
    point.or(opposite.map(|o| o.bounds.center()))
}

/// mxGraphView.getFloatingTerminalPoint.
fn floating_terminal_point(
    edge: &Edge,
    start: &Terminal,
    mut next: Point,
    source: bool,
    orthogonal: bool,
) -> Point {
    let mut rotation = start.rotation;
    if !rotation.to_radians().is_finite() {
        rotation = 0.0;
    }
    let alpha = rotation.to_radians();
    let center = start.bounds.center();
    // Quarter turns keep vertical and horizontal lines, so orthogonal ends are
    // projected onto the unrotated shape, with exact sines and cosines.
    let quarter = rotation % 90.0 == 0.0;
    let trig = |angle: f64| {
        let (sin, cos) = angle.sin_cos();
        if quarter {
            (cos.round(), sin.round())
        } else {
            (cos, sin)
        }
    };

    if alpha != 0.0 {
        let (cos, sin) = trig(-alpha);
        next = rotated(next, cos, sin, center);
    }

    let border = edge.perimeter_spacing
        + if source {
            edge.source_perimeter_spacing
        } else {
            edge.target_perimeter_spacing
        };
    let mut pt = perimeter_point(start, next, quarter && orthogonal, border);

    if alpha != 0.0 {
        let (cos, sin) = trig(alpha);
        pt = rotated(pt, cos, sin, center);
    }
    pt
}

/// mxGraphView.updateFixedPointSpacing (`fixedPointSpacing=1`): moves ends at
/// fixed connection points along their segment by the perimeter spacing.
fn update_fixed_point_spacing(edge: &Edge, pts: &mut [Option<Point>], source: bool, target: bool) {
    let n = pts.len();
    let (Some(p0), Some(pe)) = (
        pts.first().copied().flatten(),
        pts.last().copied().flatten(),
    ) else {
        return;
    };
    if n < 2 {
        return;
    }

    let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
    let mut ds = if source {
        finite(edge.source_perimeter_spacing)
    } else {
        0.0
    };
    let mut dt = if target {
        finite(edge.target_perimeter_spacing)
    } else {
        0.0
    };

    // Index of the first point that differs from the end.
    let neighbour = |index: usize, forward: bool| -> Option<usize> {
        let pt = pts[index]?;
        let candidates: Box<dyn Iterator<Item = usize>> = if forward {
            Box::new(index + 1..n)
        } else {
            Box::new((0..index).rev())
        };
        candidates
            .into_iter()
            .find(|&i| pts[i].is_some_and(|q| q.x != pt.x || q.y != pt.y))
    };
    let ns = if ds != 0.0 { neighbour(0, true) } else { None };
    let nt = if dt != 0.0 {
        neighbour(n - 1, false)
    } else {
        None
    };

    // Neighbours are taken before any end is moved.
    let qs = ns.and_then(|i| pts[i]);
    let qt = nt.and_then(|i| pts[i]);
    let ls = qs.map_or(0.0, |q| q.distance(p0));
    let lt = qt.map_or(0.0, |q| q.distance(pe));

    // Clamps to the segment and splits a segment shared by both ends, keeping one
    // unit of it so that the direction of markers stays defined.
    let ms = (ls - 1.0).max(0.0);
    ds = ds.min(ms);
    dt = dt.min((lt - 1.0).max(0.0));
    if ns == Some(n - 1) && nt == Some(0) && ds > 0.0 && dt > 0.0 && ds + dt > ms {
        let f = ms / (ds + dt);
        ds *= f;
        dt *= f;
    }

    if let Some(q) = qs {
        if ds != 0.0 {
            pts[0] = Some(Point::new(
                p0.x + (q.x - p0.x) * ds / ls,
                p0.y + (q.y - p0.y) * ds / ls,
            ));
        }
    }
    if let Some(q) = qt {
        if dt != 0.0 {
            pts[n - 1] = Some(Point::new(
                pe.x + (q.x - pe.x) * dt / lt,
                pe.y + (q.y - pe.y) * dt / lt,
            ));
        }
    }
}

/// mxGraphView.removeDuplicatePoints: computed routes drop intermediate points
/// that coincide with a neighbour.
fn remove_duplicate_points(edge: &Edge, pts: &mut Vec<Option<Point>>, waypoints: &[Point]) {
    if pts.len() <= 2 {
        return;
    }
    let tol = 0.01;
    let equals = |a: Option<Point>, b: Option<Point>| match (a, b) {
        (Some(a), Some(b)) => (a.x - b.x).abs() < tol && (a.y - b.y).abs() < tol,
        _ => false,
    };
    if !pts.windows(2).any(|w| equals(w[0], w[1])) {
        return;
    }

    // mxGraphView.isDuplicatePointsRemoved, for the style of the edge itself.
    let removed = match edge.style {
        Some(EdgeStyle::Orthogonal) => waypoints.is_empty(),
        Some(
            EdgeStyle::Elbow
            | EdgeStyle::SideToSide
            | EdgeStyle::TopToBottom
            | EdgeStyle::EntityRelation
            | EdgeStyle::Isometric,
        ) => true,
        _ => false,
    };
    if !removed {
        return;
    }

    let mut i = pts.len() - 2;
    while i > 0 && pts.len() > 2 {
        if equals(pts[i], pts[i + 1]) || equals(pts[i], pts[i - 1]) {
            pts.remove(i);
        }
        i -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Perimeter;

    fn term(x: f64, y: f64) -> Terminal {
        Terminal::new(Rect::new(x, y, 120.0, 60.0))
    }

    fn styled(style: EdgeStyle) -> Edge {
        Edge {
            style: Some(style),
            ..Edge::default()
        }
    }

    fn pts(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn connect(edge: &Edge, a: Terminal, b: Terminal, waypoints: &[(f64, f64)]) -> Vec<Point> {
        route(edge, &End::Terminal(a), &End::Terminal(b), &pts(waypoints))
    }

    #[test]
    fn orthogonal_below_right() {
        let route = connect(
            &styled(EdgeStyle::Orthogonal),
            term(40.0, 40.0),
            term(280.0, 180.0),
            &[],
        );
        assert_eq!(route, pts(&[(160.0, 70.0), (340.0, 70.0), (340.0, 180.0)]));
    }

    #[test]
    fn orthogonal_aligned_is_one_segment() {
        let route = connect(
            &styled(EdgeStyle::Orthogonal),
            term(40.0, 40.0),
            term(280.0, 40.0),
            &[],
        );
        assert_eq!(route, pts(&[(160.0, 70.0), (280.0, 70.0)]));
    }

    #[test]
    fn orthogonal_fixed_exit_and_entry() {
        let edge = Edge {
            exit: Some(FixedPoint {
                x: 0.5,
                y: 1.0,
                dx: 0.0,
                dy: 0.0,
                on_perimeter: true,
            }),
            entry: Some(FixedPoint {
                x: 0.0,
                y: 0.5,
                dx: 0.0,
                dy: 0.0,
                on_perimeter: true,
            }),
            ..styled(EdgeStyle::Orthogonal)
        };
        let route = connect(&edge, term(40.0, 40.0), term(280.0, 180.0), &[]);
        assert_eq!(
            route,
            pts(&[(100.0, 100.0), (100.0, 210.0), (280.0, 210.0)])
        );
    }

    #[test]
    fn elbow_between_offset_terminals() {
        let route = connect(
            &styled(EdgeStyle::Elbow),
            term(40.0, 40.0),
            term(280.0, 180.0),
            &[],
        );
        assert_eq!(
            route,
            pts(&[(160.0, 70.0), (220.0, 70.0), (220.0, 210.0), (280.0, 210.0)])
        );
    }

    #[test]
    fn entity_relation_route() {
        let route = connect(
            &styled(EdgeStyle::EntityRelation),
            term(40.0, 40.0),
            term(280.0, 180.0),
            &[],
        );
        assert_eq!(
            route,
            pts(&[(160.0, 70.0), (190.0, 70.0), (250.0, 210.0), (280.0, 210.0)])
        );
    }

    #[test]
    fn self_loop_uses_the_loop_style() {
        let edge = Edge {
            is_loop: true,
            orthogonal_loop: true,
            ..styled(EdgeStyle::Orthogonal)
        };
        let t = term(40.0, 40.0);
        let route = connect(&edge, t, t, &[]);
        assert_eq!(
            route,
            pts(&[(160.0, 60.0), (180.0, 60.0), (180.0, 80.0), (160.0, 80.0)])
        );
    }

    #[test]
    fn segment_with_one_waypoint() {
        let route = connect(
            &styled(EdgeStyle::Segment),
            term(40.0, 40.0),
            term(280.0, 180.0),
            &[(220.0, 140.0)],
        );
        assert_eq!(
            route,
            pts(&[
                (100.0, 100.0),
                (100.0, 140.0),
                (220.0, 140.0),
                (220.0, 210.0),
                (280.0, 210.0)
            ])
        );
    }

    #[test]
    fn orthogonal_ends_project_straight_onto_an_ellipse() {
        let mut b = term(280.0, 180.0);
        b.perimeter = Some(Perimeter::Ellipse);
        let route = connect(&styled(EdgeStyle::Orthogonal), term(40.0, 40.0), b, &[]);
        // The last segment is vertical and ends on top of the ellipse.
        assert_eq!(route[route.len() - 1], Point::new(340.0, 180.0));
    }

    #[test]
    fn fixed_point_follows_shape_rotation() {
        let mut t = term(0.0, 0.0);
        t.rotation = 90.0;
        let p = connection_point(
            &t,
            FixedPoint {
                x: 1.0,
                y: 0.5,
                dx: 0.0,
                dy: 0.0,
                on_perimeter: true,
            },
        );
        // The middle of the right side turns to the middle of the bottom side.
        assert!(p.distance(Point::new(60.0, 90.0)) < 1e-9);
    }

    #[test]
    fn fixed_point_spacing_shortens_fixed_ends() {
        let edge = Edge {
            exit: Some(FixedPoint {
                x: 1.0,
                y: 0.5,
                dx: 0.0,
                dy: 0.0,
                on_perimeter: true,
            }),
            source_perimeter_spacing: 5.0,
            fixed_point_spacing: true,
            ..Edge::default()
        };
        let route = connect(&edge, term(40.0, 40.0), term(280.0, 40.0), &[]);
        assert_eq!(route[0], Point::new(165.0, 70.0));
    }

    #[test]
    fn unconnected_edge_without_points_is_dropped() {
        let t = term(0.0, 0.0);
        let mut no_perimeter = t;
        no_perimeter.perimeter = None;
        // perimeter=none still gives an end: the centre.
        let route = connect(&Edge::default(), no_perimeter, term(300.0, 0.0), &[]);
        assert_eq!(route[0], Point::new(60.0, 30.0));
    }
}
