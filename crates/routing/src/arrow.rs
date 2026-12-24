// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxArrowConnector.js,
// mxArrow.js, src/main/webapp/js/grapheditor/Shapes.js (LinkShape, FlexArrowShape)
// and src/main/webapp/mxgraph/src/util/mxUtils.js (relativeCcw)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Edges drawn as an outline around their route: `shape=flexArrow`, `shape=link`,
//! `shape=arrowConnector` and the fixed block arrow `shape=arrow`.

use diagrove_geom::{Path, Point};

/// mxConstants.ARROW_SPACING, ARROW_WIDTH and ARROW_SIZE.
pub const ARROW_SPACING: f64 = 0.0;
pub const ARROW_WIDTH: f64 = 30.0;
pub const ARROW_SIZE: f64 = 30.0;

/// The measures of an outlined edge, as its shape class resolves them from the style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowConnector {
    /// Width of the body.
    pub edge_width: f64,
    /// Full widths of the arrowheads, without the stroke width.
    pub start_width: f64,
    pub end_width: f64,
    /// Lengths of the arrowheads, without the stroke width (three times the
    /// `startSize` / `endSize` style values).
    pub start_size: f64,
    pub end_size: f64,
    pub stroke_width: f64,
    /// Whether the ends carry arrowheads (`startArrow` / `endArrow` not `none`).
    pub marker_start: bool,
    pub marker_end: bool,
    /// Two parallel lines and no heads (`shape=link`).
    pub open_ended: bool,
    pub rounded: bool,
    pub curved: bool,
}

/// What to paint for an outlined edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// The body: filled and stroked unless `open`, where it is only stroked.
    pub body: Path,
    pub open: bool,
    /// The arrowheads stroked once more over the body of an edge with waypoints.
    pub heads: Vec<Path>,
}

/// -1, 0 or 1 for the side of the line from `p1` to `p2` that `p` is on
/// (mxUtils.relativeCcw).
fn relative_ccw(p1: Point, p2: Point, p: Point) -> i32 {
    let (x2, y2) = (p2.x - p1.x, p2.y - p1.y);
    let (mut px, mut py) = (p.x - p1.x, p.y - p1.y);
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

/// The fine polyline an outlined curved edge is built along
/// (mxArrowConnector.getCurvePoints at scale 1).
fn curve_points(pts: &[Point]) -> Vec<Point> {
    let n = pts.len();
    let mut result = vec![pts[0]];
    let mut p0 = pts[0];
    for i in 1..n - 1 {
        let pc = pts[i];
        let pe = if i < n - 2 {
            Point::new(
                (pts[i].x + pts[i + 1].x) / 2.0,
                (pts[i].y + pts[i + 1].y) / 2.0,
            )
        } else {
            pts[i + 1]
        };
        let len = p0.distance(pc) + pc.distance(pe);
        let steps = ((len / 8.0).ceil() as usize).clamp(4, 64);
        for j in 1..=steps {
            let u = j as f64 / steps as f64;
            let iu = 1.0 - u;
            result.push(Point::new(
                iu * iu * p0.x + 2.0 * iu * u * pc.x + u * u * pe.x,
                iu * iu * p0.y + 2.0 * iu * u * pc.y + u * u * pe.y,
            ));
        }
        p0 = pe;
    }
    result
}

/// Cuts the fine polyline where a straight arrowhead of length `dist` starts.
fn trim_curve_for_marker(pts: &[Point], dist: f64, source: bool) -> Vec<Point> {
    let n = pts.len();
    let pc = if source { pts[0] } else { pts[n - 1] };
    let cut_point = |p0: Point, p1: Point| {
        let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
        let (fx, fy) = (p0.x - pc.x, p0.y - pc.y);
        let a = dx * dx + dy * dy;
        let b = 2.0 * (fx * dx + fy * dy);
        let c = fx * fx + fy * fy - dist * dist;
        let disc = b * b - 4.0 * a * c;
        if a == 0.0 || disc < 0.0 {
            return p0;
        }
        let t = ((-b - disc.sqrt()) / (2.0 * a)).clamp(0.0, 1.0);
        Point::new(p0.x + t * dx, p0.y + t * dy)
    };
    let far = |p: Point| (p.x - pc.x).powi(2) + (p.y - pc.y).powi(2) >= dist * dist;
    if source {
        for i in 1..n.saturating_sub(1) {
            if far(pts[i]) {
                let mut result = vec![pc, cut_point(pts[i], pts[i - 1])];
                result.extend_from_slice(&pts[i..]);
                return result;
            }
        }
    } else {
        for i in (1..n.saturating_sub(1)).rev() {
            if far(pts[i]) {
                let mut result = pts[..=i].to_vec();
                result.push(cut_point(pts[i], pts[i + 1]));
                result.push(pc);
                return result;
            }
        }
    }
    pts.to_vec()
}

#[allow(clippy::too_many_arguments)]
fn paint_marker(
    path: &mut Path,
    pt: Point,
    nx: f64,
    ny: f64,
    size: f64,
    arrow_width: f64,
    edge_width: f64,
    spacing: f64,
    initial_move: bool,
) {
    let ratio = edge_width / arrow_width;
    let orthx = edge_width * ny / 2.0;
    let orthy = -edge_width * nx / 2.0;
    let space_x = (spacing + size) * nx;
    let space_y = (spacing + size) * ny;
    if initial_move {
        path.move_to(pt.x - orthx + space_x, pt.y - orthy + space_y);
    } else {
        path.line_to(pt.x - orthx + space_x, pt.y - orthy + space_y);
    }
    path.line_to(
        pt.x - orthx / ratio + space_x,
        pt.y - orthy / ratio + space_y,
    );
    path.line_to(pt.x + spacing * nx, pt.y + spacing * ny);
    path.line_to(
        pt.x + orthx / ratio + space_x,
        pt.y + orthy / ratio + space_y,
    );
    path.line_to(pt.x + orthx + space_x, pt.y + orthy + space_y);
}

/// A step of the return side of the outline, recorded on the way out and replayed
/// in reverse.
enum Back {
    Line(Point),
    Quad(Point, Point),
    Move(Point),
}

/// The outline of an arrow-shaped edge through `route`. `None` when the first two
/// points coincide, where upstream paints nothing.
pub fn connector_outline(route: &[Point], a: &ArrowConnector) -> Option<Outline> {
    if route.len() < 2 {
        return None;
    }
    let is_curved = a.curved && route.len() > 2;
    let mut pts = if is_curved {
        curve_points(route)
    } else {
        route.to_vec()
    };
    let sw = a.stroke_width;
    let start_width = a.start_width + sw;
    let end_width = a.end_width + sw;
    let edge_width = a.edge_width;
    let open_ended = a.open_ended;
    let spacing = if open_ended {
        0.0
    } else {
        ARROW_SPACING + sw / 2.0
    };
    let start_size = a.start_size + sw;
    let end_size = a.end_size + sw;
    let is_rounded = !is_curved && a.rounded;

    if is_curved && !open_ended {
        if a.marker_start {
            pts = trim_curve_for_marker(&pts, spacing + start_size, true);
        }
        if a.marker_end {
            pts = trim_curve_for_marker(&pts, spacing + end_size, false);
        }
    }

    let pe = pts[pts.len() - 1];
    let dist = pts[0].distance(pts[1]);
    if dist == 0.0 {
        return None;
    }
    let mut nx = (pts[1].x - pts[0].x) / dist;
    let mut ny = (pts[1].y - pts[0].y) / dist;
    let (mut nx1, mut ny1) = (nx, ny);
    let mut orthx = edge_width * ny;
    let mut orthy = -edge_width * nx;
    let mut fns: Vec<Back> = Vec::new();
    let mut path = Path::new();
    let (start_nx, start_ny) = (nx, ny);

    if a.marker_start && !open_ended {
        paint_marker(
            &mut path,
            pts[0],
            nx,
            ny,
            start_size,
            start_width,
            edge_width,
            spacing,
            true,
        );
    } else {
        let out_start = Point::new(
            pts[0].x + orthx / 2.0 + spacing * nx,
            pts[0].y + orthy / 2.0 + spacing * ny,
        );
        let in_end = Point::new(
            pts[0].x - orthx / 2.0 + spacing * nx,
            pts[0].y - orthy / 2.0 + spacing * ny,
        );
        if open_ended {
            path.move_to(out_start.x, out_start.y);
            fns.push(Back::Line(in_end));
        } else {
            path.move_to(in_end.x, in_end.y);
            path.line_to(out_start.x, out_start.y);
        }
    }

    for i in 0..pts.len() - 2 {
        let pos = relative_ccw(pts[i], pts[i + 1], pts[i + 2]);
        let dx1 = pts[i + 2].x - pts[i + 1].x;
        let dy1 = pts[i + 2].y - pts[i + 1].y;
        let dist1 = dx1.hypot(dy1);
        if dist1 == 0.0 {
            continue;
        }
        nx1 = dx1 / dist1;
        ny1 = dy1 / dist1;
        let tmp1 = nx * nx1 + ny * ny1;
        let tmp = ((tmp1 + 1.0) / 2.0).sqrt().max(0.04);
        let mut nx2 = nx + nx1;
        let mut ny2 = ny + ny1;
        let dist2 = nx2.hypot(ny2);
        if dist2 == 0.0 {
            continue;
        }
        nx2 /= dist2;
        ny2 /= dist2;
        let stroke_width_factor = tmp.max((sw / 200.0 + 0.04).min(0.35));
        let angle_factor = if pos != 0 && is_rounded {
            stroke_width_factor.max(0.1)
        } else {
            tmp.max(0.06)
        };
        let c = pts[i + 1];
        let out = Point::new(
            c.x + ny2 * edge_width / 2.0 / angle_factor,
            c.y - nx2 * edge_width / 2.0 / angle_factor,
        );
        let inn = Point::new(
            c.x - ny2 * edge_width / 2.0 / angle_factor,
            c.y + nx2 * edge_width / 2.0 / angle_factor,
        );
        if pos == 0 || !is_rounded {
            path.line_to(out.x, out.y);
            fns.push(Back::Line(inn));
        } else if pos == -1 {
            let c1 = Point::new(inn.x + ny * edge_width, inn.y - nx * edge_width);
            let c2 = Point::new(inn.x + ny1 * edge_width, inn.y - nx1 * edge_width);
            path.line_to(c1.x, c1.y);
            path.quad_to(out.x, out.y, c2.x, c2.y);
            fns.push(Back::Line(inn));
        } else {
            path.line_to(out.x, out.y);
            let c1 = Point::new(out.x - ny * edge_width, out.y + nx * edge_width);
            let c2 = Point::new(out.x - ny1 * edge_width, out.y + nx1 * edge_width);
            fns.push(Back::Quad(inn, c1));
            fns.push(Back::Line(c2));
        }
        nx = nx1;
        ny = ny1;
    }

    orthx = edge_width * ny1;
    orthy = -edge_width * nx1;
    if a.marker_end && !open_ended {
        paint_marker(
            &mut path, pe, -nx, -ny, end_size, end_width, edge_width, spacing, false,
        );
    } else {
        path.line_to(
            pe.x - spacing * nx1 + orthx / 2.0,
            pe.y - spacing * ny1 + orthy / 2.0,
        );
        let in_start = Point::new(
            pe.x - spacing * nx1 - orthx / 2.0,
            pe.y - spacing * ny1 - orthy / 2.0,
        );
        if open_ended {
            path.move_to(in_start.x, in_start.y);
            fns.insert(0, Back::Move(in_start));
        } else {
            path.line_to(in_start.x, in_start.y);
        }
    }
    for f in fns.iter().rev() {
        match *f {
            Back::Line(p) => {
                path.line_to(p.x, p.y);
            }
            Back::Quad(c, p) => {
                path.quad_to(c.x, c.y, p.x, p.y);
            }
            Back::Move(p) => {
                path.move_to(p.x, p.y);
            }
        }
    }
    if !open_ended {
        path.close();
    }

    let mut heads = Vec::new();
    if pts.len() > 2 && !open_ended {
        if a.marker_start {
            let mut head = Path::new();
            paint_marker(
                &mut head,
                pts[0],
                start_nx,
                start_ny,
                start_size,
                start_width,
                edge_width,
                spacing,
                true,
            );
            heads.push(head);
        }
        if a.marker_end {
            let mut head = Path::new();
            paint_marker(
                &mut head, pe, -nx, -ny, end_size, end_width, edge_width, spacing, true,
            );
            heads.push(head);
        }
    }
    Some(Outline {
        body: path,
        open: open_ended,
        heads,
    })
}

/// The block arrow of `shape=arrow`: straight from the first to the last point of
/// the route with fixed measures.
pub fn block_arrow(route: &[Point]) -> Option<Path> {
    let p0 = *route.first()?;
    let pe = *route.last()?;
    let dx = pe.x - p0.x;
    let dy = pe.y - p0.y;
    let dist = dx.hypot(dy);
    if route.len() < 2 || dist == 0.0 {
        return None;
    }
    let spacing = ARROW_SPACING;
    let length = dist - 2.0 * spacing - ARROW_SIZE;
    let nx = dx / dist;
    let ny = dy / dist;
    let basex = length * nx;
    let basey = length * ny;
    let floorx = ARROW_WIDTH * ny / 3.0;
    let floory = -ARROW_WIDTH * nx / 3.0;

    let p0x = p0.x - floorx / 2.0 + spacing * nx;
    let p0y = p0.y - floory / 2.0 + spacing * ny;
    let p1x = p0x + floorx;
    let p1y = p0y + floory;
    let p2x = p1x + basex;
    let p2y = p1y + basey;
    let p3x = p2x + floorx;
    let p3y = p2y + floory;
    let p5x = p3x - 3.0 * floorx;
    let p5y = p3y - 3.0 * floory;

    let mut path = Path::new();
    path.move_to(p0x, p0y);
    path.line_to(p1x, p1y);
    path.line_to(p2x, p2y);
    path.line_to(p3x, p3y);
    path.line_to(pe.x - spacing * nx, pe.y - spacing * ny);
    path.line_to(p5x, p5y);
    path.line_to(p5x + floorx, p5y + floory);
    path.close();
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::PathEl;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn flex() -> ArrowConnector {
        ArrowConnector {
            edge_width: 10.0,
            start_width: 30.0,
            end_width: 30.0,
            start_size: 18.0,
            end_size: 18.0,
            stroke_width: 1.0,
            marker_start: false,
            marker_end: true,
            open_ended: false,
            rounded: false,
            curved: false,
        }
    }

    #[test]
    fn straight_flex_arrow_has_a_body_and_a_head() {
        let o = connector_outline(&[p(0.0, 0.0), p(100.0, 0.0)], &flex()).unwrap();
        assert!(!o.open && o.heads.is_empty());
        // Tip half a stroke width before the end.
        assert!(o.body.els.contains(&PathEl::LineTo(p(99.5, 0.0))));
        // Head as wide as edge + end width + stroke.
        assert!(o.body.els.contains(&PathEl::LineTo(p(80.5, -15.5))));
        assert_eq!(o.body.els.last(), Some(&PathEl::Close));
    }

    #[test]
    fn link_is_two_open_lines() {
        let a = ArrowConnector {
            edge_width: 4.0,
            open_ended: true,
            marker_end: false,
            ..flex()
        };
        let o = connector_outline(&[p(0.0, 0.0), p(100.0, 0.0)], &a).unwrap();
        assert!(o.open);
        assert_eq!(
            o.body.els,
            vec![
                PathEl::MoveTo(p(0.0, -2.0)),
                PathEl::LineTo(p(100.0, -2.0)),
                PathEl::MoveTo(p(100.0, 2.0)),
                PathEl::LineTo(p(0.0, 2.0)),
                // Upstream ends with the move it recorded first; it paints nothing.
                PathEl::MoveTo(p(100.0, 2.0)),
            ]
        );
    }

    #[test]
    fn bend_repaints_the_head() {
        let o = connector_outline(&[p(0.0, 0.0), p(100.0, 0.0), p(100.0, 100.0)], &flex()).unwrap();
        assert_eq!(o.heads.len(), 1);
    }

    #[test]
    fn block_arrow_points_at_the_end() {
        let path = block_arrow(&[p(0.0, 0.0), p(100.0, 0.0)]).unwrap();
        assert!(path.els.contains(&PathEl::LineTo(p(100.0, 0.0))));
        assert!(block_arrow(&[p(1.0, 1.0), p(1.0, 1.0)]).is_none());
    }
}
