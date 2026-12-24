// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js
// (mxGraphView.updateLineJumps, getLineJumpSegments, mxConnector.paintLine,
// getLineJumpSize) and src/main/webapp/mxgraph/src/util/mxUtils.js (intersection,
// intersects, ptSegDistSq, ptLineDist)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Line jumps (`jumpStyle`): where an edge crosses an edge painted before it, its
//! line hops over, leaves a gap or draws a bracket. Curved edges take no part.

use diagrove_geom::{Path, Point, Rect};

use crate::{js_round, polyline};

/// Default `jumpSize` (Graph.defaultJumpSize).
pub const DEFAULT_JUMP_SIZE: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpStyle {
    Arc,
    Gap,
    Sharp,
    Line,
}

impl JumpStyle {
    /// `None` for `none` or no value: the edge has no jumps. Any other unknown
    /// value leaves a gap, as upstream's painter does.
    pub fn from_style(value: Option<&str>) -> Option<JumpStyle> {
        match value {
            None | Some("none") => None,
            Some("arc") => Some(JumpStyle::Arc),
            Some("sharp") => Some(JumpStyle::Sharp),
            Some("line") => Some(JumpStyle::Line),
            Some(_) => Some(JumpStyle::Gap),
        }
    }
}

/// A point of an edge's line: a point of its route or a crossing with another edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Routed {
    pub point: Point,
    pub jump: bool,
}

/// The half length of a jump: `(jumpSize - 2) / 2 + strokeWidth`. Upstream reads
/// the size with `parseInt`, so a fraction is cut off.
pub fn jump_size(jump_size: f64, stroke_width: f64) -> f64 {
    (jump_size.trunc() - 2.0) / 2.0 + stroke_width
}

/// The box upstream keeps for an edge state: around its route points, at least one
/// unit wide and high (mxGraphView.updateEdgeBounds).
pub fn state_bounds(pts: &[Point]) -> Option<Rect> {
    let first = *pts.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
    for p in pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Some(Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)))
}

fn intersects(a: &Rect, b: &Rect) -> bool {
    if a.width <= 0.0 || a.height <= 0.0 || b.width <= 0.0 || b.height <= 0.0 {
        return false;
    }
    b.right() > a.x && b.bottom() > a.y && a.right() > b.x && a.bottom() > b.y
}

fn pt_seg_dist_sq(p1: Point, p2: Point, p: Point) -> f64 {
    let (x2, y2) = (p2.x - p1.x, p2.y - p1.y);
    let (mut px, mut py) = (p.x - p1.x, p.y - p1.y);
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

fn pt_line_dist(p1: Point, p2: Point, p: Point) -> f64 {
    ((p2.y - p1.y) * p.x - (p2.x - p1.x) * p.y + p2.x * p1.y - p2.y * p1.x).abs()
        / ((p2.y - p1.y).powi(2) + (p2.x - p1.x).powi(2)).sqrt()
}

fn intersection(p0: Point, p1: Point, p2: Point, p3: Point) -> Option<Point> {
    let denom = (p3.y - p2.y) * (p1.x - p0.x) - (p3.x - p2.x) * (p1.y - p0.y);
    let nume_a = (p3.x - p2.x) * (p0.y - p2.y) - (p3.y - p2.y) * (p0.x - p2.x);
    let nume_b = (p1.x - p0.x) * (p0.y - p2.y) - (p1.y - p0.y) * (p0.x - p2.x);
    let ua = nume_a / denom;
    let ub = nume_b / denom;
    let eps = 0.000_001;
    (ua >= -eps && ua <= 1.0 + eps && ub >= -eps && ub <= 1.0 + eps)
        .then(|| Point::new(p0.x + ua * (p1.x - p0.x), p0.y + ua * (p1.y - p0.y)))
}

struct Segment {
    p2: Point,
    p3: Point,
    /// The point after the segment and the start of the segment before it.
    pn: Option<Point>,
    pl: Option<Point>,
}

/// The segments of an earlier edge, with waypoints on straight runs left out.
fn segments(pts: &[Point]) -> Vec<Segment> {
    let mut result = Vec::new();
    let mut pl = None;
    let mut j = 0;
    while j + 1 < pts.len() {
        let p2 = pts[j];
        let mut p3 = pts[j + 1];
        let mut pn = pts.get(j + 2).copied();
        while let Some(next) = pn {
            if j + 2 < pts.len() && pt_seg_dist_sq(p2, next, p3) < 1.0 {
                p3 = next;
                j += 1;
                pn = pts.get(j + 2).copied();
            } else {
                break;
            }
        }
        result.push(Segment { p2, p3, pn, pl });
        pl = Some(p2);
        j += 1;
    }
    result
}

/// The points of the line of an edge with route `pts` that jumps over the edges in
/// `earlier` (the routes of the edges painted before it that allow jumps, in
/// painting order): its route points without those on straight runs, with the
/// crossings between them in order.
pub fn routed_points(pts: &[Point], earlier: &[&[Point]]) -> Vec<Routed> {
    let thresh = 0.5;
    let mut actual = Vec::new();
    let Some(own) = state_bounds(pts) else {
        return actual;
    };
    let near: Vec<Vec<Segment>> = earlier
        .iter()
        .filter(|other| state_bounds(other).is_some_and(|b| intersects(&own, &b)))
        .map(|other| segments(other))
        .collect();

    let mut i = 0;
    while i + 1 < pts.len() {
        let p0 = pts[i];
        let mut p1 = pts[i + 1];
        while i + 2 < pts.len() && pt_seg_dist_sq(p0, pts[i + 2], p1) < 1.0 {
            p1 = pts[i + 2];
            i += 1;
        }
        actual.push(Routed {
            point: p0,
            jump: false,
        });

        // Crossings of this segment, ordered by distance from its start.
        let mut list: Vec<(f64, Point)> = Vec::new();
        for segs in &near {
            for seg in segs {
                let Some(pt) = intersection(p0, p1, seg.p2, seg.p3) else {
                    continue;
                };
                let off_start = (pt.x - p0.x).abs() > thresh || (pt.y - p0.y).abs() > thresh;
                let off_end = (pt.x - p1.x).abs() > thresh || (pt.y - p1.y).abs() > thresh;
                // No jump where the other edge runs along this segment before or
                // after the crossing.
                let incoming = seg.pl.is_none_or(|pl| {
                    pt_line_dist(p0, p1, pl) > thresh || pt_line_dist(p0, p1, seg.p2) > thresh
                });
                let outgoing = seg.pn.is_none_or(|pn| {
                    pt_line_dist(p0, p1, pn) > thresh || pt_line_dist(p0, p1, seg.p3) > thresh
                });
                if !(off_start && off_end && incoming && outgoing) {
                    continue;
                }
                let dist_sq = (pt.x - p0.x).powi(2) + (pt.y - p0.y).powi(2);
                let idx = list.partition_point(|(d, _)| *d <= dist_sq);
                let apart = |q: Point| (q.x - pt.x).abs() > thresh || (q.y - pt.y).abs() > thresh;
                if (idx == 0 || apart(list[idx - 1].1)) && (idx == list.len() || apart(list[idx].1))
                {
                    list.insert(idx, (dist_sq, pt));
                }
            }
        }
        actual.extend(
            list.into_iter()
                .map(|(_, point)| Routed { point, jump: true }),
        );
        i += 1;
    }
    if let Some(&last) = pts.last() {
        actual.push(Routed {
            point: last,
            jump: false,
        });
    }
    actual
}

/// The painted line through `routed`, starting and ending at `first` and `last`
/// (the ends as the markers moved them), with a jump of half length `size` at each
/// crossing that is far enough from its neighbours.
pub fn line_path(
    routed: &[Routed],
    first: Point,
    last: Point,
    rounded: bool,
    arc_size: f64,
    size: f64,
    style: JumpStyle,
) -> Path {
    let mut path = Path::new();
    let mut move_to = true;
    let mut prev: Option<Point> = None;
    let mut len = 0.0;
    let mut pts: Vec<Point> = Vec::new();
    let mut n: Option<Point> = None;

    for (i, rpt) in routed.iter().enumerate() {
        let pt = if i == 0 {
            first
        } else if i == routed.len() - 1 {
            last
        } else {
            rpt.point
        };
        let mut done = false;
        match (prev, rpt.jump, routed.get(i + 1)) {
            (Some(before), true, Some(next)) => {
                let dist = (next.point.x - pt.x).powi(2) + (next.point.y - pt.y).powi(2);
                if n.is_none() {
                    let v = Point::new(pt.x - before.x, pt.y - before.y);
                    len = v.x.hypot(v.y);
                    if len > 0.0 {
                        n = Some(Point::new(v.x * size / len, v.y * size / len));
                    }
                }
                if let Some(n) = n.filter(|_| dist > size * size && len > 0.0) {
                    let back = (before.x - pt.x).powi(2) + (before.y - pt.y).powi(2);
                    if back > size * size {
                        let p0 = Point::new(pt.x - n.x, pt.y - n.y);
                        let p1 = Point::new(pt.x + n.x, pt.y + n.y);
                        pts.push(p0);
                        polyline::add_points(&mut path, &pts, rounded, arc_size, move_to);
                        let mut f = if js_round(n.x) < 0.0
                            || (js_round(n.x) == 0.0 && js_round(n.y) <= 0.0)
                        {
                            1.0
                        } else {
                            -1.0
                        };
                        move_to = false;
                        match style {
                            JumpStyle::Sharp => {
                                path.line_to(p0.x - n.y * f, p0.y + n.x * f);
                                path.line_to(p1.x - n.y * f, p1.y + n.x * f);
                                path.line_to(p1.x, p1.y);
                            }
                            JumpStyle::Line => {
                                path.move_to(p0.x + n.y * f, p0.y - n.x * f);
                                path.line_to(p0.x - n.y * f, p0.y + n.x * f);
                                path.move_to(p1.x - n.y * f, p1.y + n.x * f);
                                path.line_to(p1.x + n.y * f, p1.y - n.x * f);
                                path.move_to(p1.x, p1.y);
                            }
                            JumpStyle::Arc => {
                                f *= 1.3;
                                path.cubic_to(
                                    Point::new(p0.x - n.y * f, p0.y + n.x * f),
                                    Point::new(p1.x - n.y * f, p1.y + n.x * f),
                                    p1,
                                );
                            }
                            JumpStyle::Gap => {
                                path.move_to(p1.x, p1.y);
                                move_to = true;
                            }
                        }
                        pts = vec![p1];
                        done = true;
                    }
                }
            }
            (Some(_), true, None) => {}
            _ => n = None,
        }
        if !done {
            pts.push(pt);
            prev = Some(pt);
        }
    }
    polyline::add_points(&mut path, &pts, rounded, arc_size, move_to);
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::PathEl;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn crossing_is_found_and_ordered() {
        let own = [p(0.0, 50.0), p(200.0, 50.0)];
        let a = [p(150.0, 0.0), p(150.0, 100.0)];
        let b = [p(50.0, 0.0), p(50.0, 100.0)];
        let routed = routed_points(&own, &[&a, &b]);
        let jumps: Vec<Point> = routed.iter().filter(|r| r.jump).map(|r| r.point).collect();
        assert_eq!(jumps, vec![p(50.0, 50.0), p(150.0, 50.0)]);
        assert_eq!(routed.len(), 4);
    }

    #[test]
    fn an_edge_that_only_touches_does_not_cross() {
        let own = [p(0.0, 50.0), p(200.0, 50.0)];
        let t = [p(100.0, 0.0), p(100.0, 50.0)];
        assert!(routed_points(&own, &[&t]).iter().all(|r| !r.jump));
    }

    #[test]
    fn arc_jump_is_a_cubic_over_the_crossing() {
        let own = [p(0.0, 50.0), p(200.0, 50.0)];
        let other = [p(100.0, 0.0), p(100.0, 100.0)];
        let routed = routed_points(&own, &[&other]);
        let size = jump_size(DEFAULT_JUMP_SIZE, 1.0);
        assert_eq!(size, 3.0);
        let path = line_path(&routed, own[0], own[1], false, 10.0, size, JumpStyle::Arc);
        assert_eq!(
            path.els,
            vec![
                PathEl::MoveTo(p(0.0, 50.0)),
                PathEl::LineTo(p(97.0, 50.0)),
                PathEl::CubicTo(p(97.0, 50.0 - 3.9), p(103.0, 50.0 - 3.9), p(103.0, 50.0)),
                PathEl::LineTo(p(103.0, 50.0)),
                PathEl::LineTo(p(200.0, 50.0)),
            ]
        );
    }

    #[test]
    fn gap_leaves_the_crossing_out() {
        let own = [p(0.0, 50.0), p(200.0, 50.0)];
        let other = [p(100.0, 0.0), p(100.0, 100.0)];
        let routed = routed_points(&own, &[&other]);
        let path = line_path(&routed, own[0], own[1], false, 10.0, 3.0, JumpStyle::Gap);
        let moves = path
            .els
            .iter()
            .filter(|e| matches!(e, PathEl::MoveTo(_)))
            .count();
        assert_eq!(moves, 3);
    }
}
