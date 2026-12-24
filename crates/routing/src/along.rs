// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxGraphView.js
// (getPoint, updateEdgeBounds, getSegmentLengths)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Positions relative to an edge: where its label and its child cells sit.

use diagrove_geom::Point;

use crate::js_round;

/// The point of a relative geometry on the edge with the given route: `x` runs from
/// -1 at the source over 0 in the middle to 1 at the target, `y` is the distance
/// perpendicular to the segment the point falls on, and `offset` is added as is.
/// The distance along the route is rounded to whole units, as upstream does.
pub fn point_at(route: &[Point], x: f64, y: f64, offset: Point) -> Point {
    let Some(&first) = route.first() else {
        return offset;
    };
    if route.len() < 2 {
        return first + offset;
    }
    let segments: Vec<f64> = route.windows(2).map(|w| w[0].distance(w[1])).collect();
    let mut lengths = Vec::with_capacity(route.len());
    lengths.push(0.0);
    for s in &segments {
        lengths.push(lengths[lengths.len() - 1] + s);
    }
    let length = lengths[lengths.len() - 1];
    let dist = js_round((x / 2.0 + 0.5) * length);

    let mut index = 1;
    let mut hi = route.len() - 1;
    while index < hi {
        let m = (index + hi) >> 1;
        if dist >= js_round(lengths[m]) {
            index = m + 1;
        } else {
            hi = m;
        }
    }
    let segment = segments[index - 1];
    let factor = if segment == 0.0 {
        0.0
    } else {
        (dist - lengths[index - 1]) / segment
    };
    let p0 = route[index - 1];
    let pe = route[index];
    let dx = pe.x - p0.x;
    let dy = pe.y - p0.y;
    let nx = if segment == 0.0 { 0.0 } else { dy / segment };
    let ny = if segment == 0.0 { 0.0 } else { dx / segment };
    Point::new(
        p0.x + dx * factor + (nx * y + offset.x),
        p0.y + dy * factor - (ny * y - offset.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn middle_ends_and_perpendicular_offset() {
        let route = [p(0.0, 0.0), p(100.0, 0.0), p(100.0, 100.0)];
        assert_eq!(point_at(&route, 0.0, 0.0, Point::ZERO), p(100.0, 0.0));
        assert_eq!(point_at(&route, -1.0, 0.0, Point::ZERO), p(0.0, 0.0));
        assert_eq!(point_at(&route, 1.0, 0.0, Point::ZERO), p(100.0, 100.0));
        // On the first, rightward segment a positive y moves the point up.
        assert_eq!(point_at(&route, -0.5, 10.0, Point::ZERO), p(50.0, -10.0));
        // On the second, downward segment it moves the point right.
        assert_eq!(point_at(&route, 0.5, 10.0, p(1.0, 2.0)), p(111.0, 52.0));
    }

    #[test]
    fn distance_is_rounded_to_whole_units() {
        let route = [p(0.0, 0.0), p(33.0, 0.0)];
        assert_eq!(point_at(&route, 0.0, 0.0, Point::ZERO), p(17.0, 0.0));
    }
}
