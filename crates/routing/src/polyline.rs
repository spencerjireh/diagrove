// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxShape.js
// (addPoints, getWaypoints) and mxPolyline.js (paintLine)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The painted line of an edge: straight segments, optionally with rounded corners.

use diagrove_geom::{Path, Point};

use crate::js_round;

/// Default `arcSize` of a rounded edge (mxConstants.LINE_ARCSIZE).
pub const LINE_ARC_SIZE: f64 = 20.0;

/// The points of a route that are painted: a point within one unit of the point
/// before it, on both axes, is left out (mxShape.getWaypoints). A route that ends
/// in such a stub is therefore painted, and its arrowhead aimed, without it.
pub fn waypoints(pts: &[Point]) -> Vec<Point> {
    let mut result = Vec::with_capacity(pts.len());
    let Some((&first, rest)) = pts.split_first() else {
        return result;
    };
    result.push(first);
    let mut p0 = first;
    for &pe in rest {
        if (p0.x - pe.x).abs() >= 1.0 || (p0.y - pe.y).abs() >= 1.0 {
            result.push(pe);
        }
        p0 = pe;
    }
    result
}

/// Builds the open path through `pts`. With `rounded`, each bend is cut back by
/// `arc_size` (half the `arcSize` style value), or by half the segment if that is
/// shorter, and joined with a quadratic curve through the corner.
pub fn line_path(pts: &[Point], rounded: bool, arc_size: f64) -> Path {
    let mut path = Path::new();
    add_points(&mut path, pts, rounded, arc_size, true);
    path
}

/// Appends the line through `pts` to `path` as [`line_path`] builds it, starting
/// with a move to the first point, or with a line to it when `initial_move` is off.
pub fn add_points(
    path: &mut Path,
    pts: &[Point],
    rounded: bool,
    arc_size: f64,
    initial_move: bool,
) {
    let Some((&first, _)) = pts.split_first() else {
        return;
    };
    let pe = pts[pts.len() - 1];
    let mut pt = first;
    if initial_move {
        path.move_to(pt.x, pt.y);
    } else {
        path.line_to(pt.x, pt.y);
    }

    let mut i = 1;
    while i + 1 < pts.len() {
        let mut tmp = pts[i];
        let mut dx = pt.x - tmp.x;
        let mut dy = pt.y - tmp.y;

        if rounded && (dx != 0.0 || dy != 0.0) {
            // Line towards the corner, stopping short of it.
            let mut dist = dx.hypot(dy);
            let nx1 = dx * arc_size.min(dist / 2.0) / dist;
            let ny1 = dy * arc_size.min(dist / 2.0) / dist;
            path.line_to(tmp.x + nx1, tmp.y + ny1);

            // Curve around the corner towards the next point that does not coincide
            // with it.
            let mut next = pts[i + 1];
            while i + 2 < pts.len()
                && js_round(next.x - tmp.x) == 0.0
                && js_round(next.y - tmp.y) == 0.0
            {
                next = pts[i + 2];
                i += 1;
            }
            dx = next.x - tmp.x;
            dy = next.y - tmp.y;
            dist = dx.hypot(dy).max(1.0);
            let x2 = tmp.x + dx * arc_size.min(dist / 2.0) / dist;
            let y2 = tmp.y + dy * arc_size.min(dist / 2.0) / dist;
            path.quad_to(tmp.x, tmp.y, x2, y2);
            tmp = Point::new(x2, y2);
        } else {
            path.line_to(tmp.x, tmp.y);
        }
        pt = tmp;
        i += 1;
    }
    path.line_to(pe.x, pe.y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::PathEl;

    #[test]
    fn waypoints_drop_points_next_to_their_predecessor() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(0.5, 0.2),
            Point::new(1.2, 0.2),
            Point::new(50.0, 0.2),
            Point::new(50.0, 40.0),
            Point::new(50.7, 40.0),
        ];
        // Each point is compared with the one before it in the route, kept or not.
        assert_eq!(
            waypoints(&pts),
            vec![
                Point::new(0.0, 0.0),
                Point::new(50.0, 0.2),
                Point::new(50.0, 40.0)
            ]
        );
    }

    #[test]
    fn straight_line_is_two_elements() {
        let p = line_path(&[Point::new(0.0, 0.0), Point::new(10.0, 0.0)], true, 10.0);
        assert_eq!(p.els.len(), 2);
    }

    #[test]
    fn unrounded_passes_through_the_corner() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
        ];
        let p = line_path(&pts, false, 10.0);
        assert_eq!(p.els[1], PathEl::LineTo(Point::new(100.0, 0.0)));
        assert_eq!(p.els.len(), 3);
    }

    #[test]
    fn rounded_corner_is_cut_by_the_arc_size() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
        ];
        let p = line_path(&pts, true, 10.0);
        assert_eq!(
            p.els,
            vec![
                PathEl::MoveTo(Point::new(0.0, 0.0)),
                PathEl::LineTo(Point::new(90.0, 0.0)),
                PathEl::QuadTo(Point::new(100.0, 0.0), Point::new(100.0, 10.0)),
                PathEl::LineTo(Point::new(100.0, 100.0)),
            ]
        );
    }

    #[test]
    fn short_segments_limit_the_arc() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(8.0, 0.0),
            Point::new(8.0, 100.0),
        ];
        let p = line_path(&pts, true, 10.0);
        assert_eq!(p.els[1], PathEl::LineTo(Point::new(4.0, 0.0)));
        assert_eq!(
            p.els[2],
            PathEl::QuadTo(Point::new(8.0, 0.0), Point::new(8.0, 10.0))
        );
    }
}
