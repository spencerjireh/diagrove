// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxPolyline.js
// (paintCurvedLine, paintBezierLine) and src/main/webapp/js/grapheditor/Graph.js
// (Graph.getCurvePoints) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Curved edges (`curved=1`, `bezier=1`): the route points are control points.

use diagrove_geom::{Path, PathEl, Point, Rect};

/// Number of points per curve segment in [`curve_points`] (Graph.curvePointSteps).
pub const CURVE_POINT_STEPS: usize = 16;

fn mid(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// Whether `bezier=1` reads `n` points as cubic segments: an anchor, then two control
/// points and an anchor per segment.
fn is_cubic(n: usize, bezier: bool) -> bool {
    bezier && n > 2 && (n - 1) % 3 == 0
}

/// The line of a `curved=1` edge: quadratic curves with the inner route points as
/// control points, joined at the midpoints between them. With `bezier` the points
/// are cubic control points when their number fits.
pub fn curved_path(pts: &[Point], bezier: bool) -> Path {
    let mut path = Path::new();
    let n = pts.len();
    if n < 2 {
        return path;
    }
    path.move_to(pts[0].x, pts[0].y);
    if bezier && n == 2 {
        path.line_to(pts[1].x, pts[1].y);
    } else if is_cubic(n, bezier) {
        let mut i = 1;
        while i + 2 < n {
            path.cubic_to(pts[i], pts[i + 1], pts[i + 2]);
            i += 3;
        }
    } else {
        for i in 1..n.saturating_sub(2) {
            let m = mid(pts[i], pts[i + 1]);
            path.quad_to(pts[i].x, pts[i].y, m.x, m.y);
        }
        path.quad_to(pts[n - 2].x, pts[n - 2].y, pts[n - 1].x, pts[n - 1].y);
    }
    path
}

/// A fine polyline along the painted curve; the points unchanged when there are
/// fewer than three.
pub fn curve_points(pts: &[Point], bezier: bool) -> Vec<Point> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let steps = CURVE_POINT_STEPS;
    let mut result = vec![pts[0]];
    if is_cubic(n, bezier) {
        let mut i = 1;
        while i + 2 < n {
            let (p0, c1, c2, p1) = (pts[i - 1], pts[i], pts[i + 1], pts[i + 2]);
            for t in 1..=steps {
                let u = t as f64 / steps as f64;
                let iu = 1.0 - u;
                result.push(Point::new(
                    iu * iu * iu * p0.x
                        + 3.0 * iu * iu * u * c1.x
                        + 3.0 * iu * u * u * c2.x
                        + u * u * u * p1.x,
                    iu * iu * iu * p0.y
                        + 3.0 * iu * iu * u * c1.y
                        + 3.0 * iu * u * u * c2.y
                        + u * u * u * p1.y,
                ));
            }
            i += 3;
        }
    } else {
        let mut quad = |p0: Point, pc: Point, p1: Point| {
            for t in 1..=steps {
                let u = t as f64 / steps as f64;
                let iu = 1.0 - u;
                result.push(Point::new(
                    iu * iu * p0.x + 2.0 * iu * u * pc.x + u * u * p1.x,
                    iu * iu * p0.y + 2.0 * iu * u * pc.y + u * u * p1.y,
                ));
            }
        };
        let mut prev = pts[0];
        for i in 1..n - 2 {
            let m = mid(pts[i], pts[i + 1]);
            quad(prev, pts[i], m);
            prev = m;
        }
        quad(prev, pts[n - 2], pts[n - 1]);
    }
    result
}

/// The box a browser reports (`getBBox`) for `path` once it is written to SVG the
/// way draw.io writes it, with coordinates rounded to two decimals.
pub fn svg_bounds(path: &Path) -> Option<Rect> {
    let r = |p: Point| Point::new((p.x * 100.0).round() / 100.0, (p.y * 100.0).round() / 100.0);
    let rounded = Path {
        els: path
            .els
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(r(p)),
                PathEl::LineTo(p) => PathEl::LineTo(r(p)),
                PathEl::QuadTo(c, p) => PathEl::QuadTo(r(c), r(p)),
                PathEl::CubicTo(c1, c2, p) => PathEl::CubicTo(r(c1), r(c2), r(p)),
                PathEl::Close => PathEl::Close,
            })
            .collect(),
    };
    tight_bounds(&rounded)
}

/// The box around the geometry of `path` itself, curves included, as opposed to the
/// box around its control points.
pub fn tight_bounds(path: &Path) -> Option<Rect> {
    let mut min = Point::new(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |p: Point| {
        min = Point::new(min.x.min(p.x), min.y.min(p.y));
        max = Point::new(max.x.max(p.x), max.y.max(p.y));
    };
    let mut cur = Point::ZERO;
    let mut start = Point::ZERO;
    for el in &path.els {
        match *el {
            PathEl::MoveTo(p) => {
                add(p);
                cur = p;
                start = p;
            }
            PathEl::LineTo(p) => {
                add(p);
                cur = p;
            }
            PathEl::QuadTo(c, p) => {
                add(p);
                for axis in 0..2 {
                    let (a, b, d) = pick3(cur, c, p, axis);
                    let denom = a - 2.0 * b + d;
                    if denom != 0.0 {
                        let t = (a - b) / denom;
                        if t > 0.0 && t < 1.0 {
                            let u = 1.0 - t;
                            add(Point::new(
                                u * u * cur.x + 2.0 * u * t * c.x + t * t * p.x,
                                u * u * cur.y + 2.0 * u * t * c.y + t * t * p.y,
                            ));
                        }
                    }
                }
                cur = p;
            }
            PathEl::CubicTo(c1, c2, p) => {
                add(p);
                for axis in 0..2 {
                    let get = |q: Point| if axis == 0 { q.x } else { q.y };
                    let (p0, p1, p2, p3) = (get(cur), get(c1), get(c2), get(p));
                    // Derivative: a t^2 + b t + c.
                    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
                    let b = 2.0 * (p0 - 2.0 * p1 + p2);
                    let c = p1 - p0;
                    let mut roots = Vec::new();
                    if a.abs() < 1e-12 {
                        if b != 0.0 {
                            roots.push(-c / b);
                        }
                    } else {
                        let disc = b * b - 4.0 * a * c;
                        if disc >= 0.0 {
                            let s = disc.sqrt();
                            roots.push((-b + s) / (2.0 * a));
                            roots.push((-b - s) / (2.0 * a));
                        }
                    }
                    for t in roots {
                        if t > 0.0 && t < 1.0 {
                            let u = 1.0 - t;
                            let at = |q0: f64, q1: f64, q2: f64, q3: f64| {
                                u * u * u * q0
                                    + 3.0 * u * u * t * q1
                                    + 3.0 * u * t * t * q2
                                    + t * t * t * q3
                            };
                            add(Point::new(
                                at(cur.x, c1.x, c2.x, p.x),
                                at(cur.y, c1.y, c2.y, p.y),
                            ));
                        }
                    }
                }
                cur = p;
            }
            PathEl::Close => cur = start,
        }
    }
    (min.x.is_finite() && min.y.is_finite())
        .then(|| Rect::new(min.x, min.y, max.x - min.x, max.y - min.y))
}

fn pick3(a: Point, b: Point, c: Point, axis: usize) -> (f64, f64, f64) {
    if axis == 0 {
        (a.x, b.x, c.x)
    } else {
        (a.y, b.y, c.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn two_points_make_one_curve_through_no_bend() {
        let path = curved_path(&[p(0.0, 0.0), p(10.0, 0.0)], false);
        assert_eq!(
            path.els,
            vec![
                PathEl::MoveTo(p(0.0, 0.0)),
                PathEl::QuadTo(p(0.0, 0.0), p(10.0, 0.0))
            ]
        );
    }

    #[test]
    fn inner_points_are_controls_joined_at_midpoints() {
        let pts = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(20.0, 10.0)];
        let path = curved_path(&pts, false);
        assert_eq!(
            path.els,
            vec![
                PathEl::MoveTo(p(0.0, 0.0)),
                PathEl::QuadTo(p(10.0, 0.0), p(10.0, 5.0)),
                PathEl::QuadTo(p(10.0, 10.0), p(20.0, 10.0)),
            ]
        );
        let fine = curve_points(&pts, false);
        assert_eq!(fine.len(), 1 + 2 * CURVE_POINT_STEPS);
        assert_eq!(fine[CURVE_POINT_STEPS], p(10.0, 5.0));
    }

    #[test]
    fn bezier_uses_cubics_when_the_count_fits() {
        let pts = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(20.0, 10.0)];
        let path = curved_path(&pts, true);
        assert_eq!(
            path.els[1],
            PathEl::CubicTo(p(10.0, 0.0), p(10.0, 10.0), p(20.0, 10.0))
        );
    }

    #[test]
    fn tight_bounds_follow_the_curve_not_the_control_point() {
        let mut path = Path::new();
        path.move_to(0.0, 0.0);
        path.quad_to(10.0, 20.0, 20.0, 0.0);
        let b = tight_bounds(&path).unwrap();
        assert!((b.height - 10.0).abs() < 1e-9 && (b.width - 20.0).abs() < 1e-9);
    }
}
