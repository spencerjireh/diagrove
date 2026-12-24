// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxShape.js
// (addPoints, paintGlassEffect, getArcSize) and
// src/main/webapp/js/grapheditor/Shapes.js (paintGlassEffectPath)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Outlines through a list of corner points with `rounded=1` honoured, and the
//! highlight of `glass=1`.

use diagrove_geom::{Path, Point, Rect, KAPPA};
use diagrove_style::Style;

use crate::ShapeKind;

/// The corner cut of a rounded polygon: half the `arcSize` style value, whose
/// default is mxConstants.LINE_ARCSIZE.
pub fn polygon_arc(style: &Style) -> f64 {
    style.f64_or("arcSize", 20.0) / 2.0
}

/// The outline of a polygon shape: closed, with rounded corners when the style
/// says `rounded=1`.
pub fn polygon(points: &[Point], style: &Style) -> Path {
    let mut path = Path::new();
    add_points(
        &mut path,
        points,
        style.flag("rounded", false),
        polygon_arc(style),
        true,
    );
    path
}

/// Appends the line through `pts` to `path` (mxShape.addPoints). With `rounded`,
/// each corner is cut back by `arc_size`, or by half the side if that is shorter,
/// and joined with a quadratic curve through the corner. A closed rounded outline
/// starts in the middle of its last side so that every corner is rounded.
pub fn add_points(path: &mut Path, pts: &[Point], rounded: bool, arc_size: f64, close: bool) {
    let Some(&pe) = pts.last() else {
        return;
    };
    let mut pts = pts.to_vec();
    if close && rounded {
        let p0 = pts[0];
        pts.insert(
            0,
            Point::new(pe.x + (p0.x - pe.x) / 2.0, pe.y + (p0.y - pe.y) / 2.0),
        );
    }
    let len = pts.len();
    let mut pt = pts[0];
    path.move_to(pt.x, pt.y);

    let end = if close { len } else { len - 1 };
    let mut i = 1;
    while i < end {
        let mut tmp = pts[i % len];
        let (mut dx, mut dy) = (pt.x - tmp.x, pt.y - tmp.y);
        if rounded && (dx != 0.0 || dy != 0.0) {
            // Line towards the corner, stopping short of it.
            let mut dist = dx.hypot(dy);
            let nx1 = dx * arc_size.min(dist / 2.0) / dist;
            let ny1 = dy * arc_size.min(dist / 2.0) / dist;
            path.line_to(tmp.x + nx1, tmp.y + ny1);

            // Curve through the corner towards the next point that does not
            // coincide with it.
            let mut next = pts[(i + 1) % len];
            while i + 2 < len && (next.x - tmp.x).round() == 0.0 && (next.y - tmp.y).round() == 0.0
            {
                next = pts[(i + 2) % len];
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
    if close {
        path.close();
    } else {
        path.line_to(pe.x, pe.y);
    }
}

/// The corner radius of a rounded rectangle of the given size (mxShape.getArcSize).
pub fn rectangle_arc(style: &Style, w: f64, h: f64) -> f64 {
    if style.flag("absoluteArcSize", false) {
        (style.f64_or("arcSize", 20.0) / 2.0)
            .min(w / 2.0)
            .min(h / 2.0)
    } else {
        let f = style.f64_or("arcSize", 15.0) / 100.0;
        (w * f).min(h * f)
    }
}

/// The area the `glass=1` highlight covers on a shape of `kind` in `r`: the upper
/// part of the shape, reaching out over its stroke, with a curved lower edge. It is
/// filled with white fading from 90% to 10% opacity downwards. `None` for shapes
/// that have no highlight.
pub fn glass(kind: &ShapeKind, r: Rect, style: &Style) -> Option<Path> {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let stroke_width = style.f64_or("strokeWidth", 1.0);
    let sw = (stroke_width / 2.0).ceil();
    let mut p = Path::new();
    match kind {
        ShapeKind::Rectangle => {
            if style.flag("rounded", false) {
                let arc = rectangle_arc(style, w + stroke_width, h + stroke_width) + 2.0 * sw;
                p.move_to(x - sw + arc, y - sw);
                p.quad_to(x - sw, y - sw, x - sw, y - sw + arc);
                p.line_to(x - sw, y + h * 0.4);
                p.quad_to(x + w * 0.5, y + h * 0.7, x + w + sw, y + h * 0.4);
                p.line_to(x + w + sw, y - sw + arc);
                p.quad_to(x + w + sw, y - sw, x + w + sw - arc, y - sw);
            } else {
                p.move_to(x - sw, y - sw);
                p.line_to(x - sw, y + h * 0.4);
                p.quad_to(x + w * 0.5, y + h * 0.7, x + w + sw, y + h * 0.4);
                p.line_to(x + w + sw, y - sw);
            }
        }
        ShapeKind::Ellipse => {
            let (rx, ry) = (w / 2.0 + sw, h / 2.0 + sw);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            p.move_to(cx - rx, cy);
            p.cubic_to(
                Point::new(cx - rx, cy - ry * KAPPA),
                Point::new(cx - rx * KAPPA, cy - ry),
                Point::new(cx, cy - ry),
            );
            p.cubic_to(
                Point::new(cx + rx * KAPPA, cy - ry),
                Point::new(cx + rx, cy - ry * KAPPA),
                Point::new(cx + rx, cy),
            );
            p.quad_to(cx, cy + h * 0.2, cx - rx, cy);
        }
        ShapeKind::Rhombus => {
            let (hw, hh) = (w / 2.0, h / 2.0);
            add_points(
                &mut p,
                &[
                    Point::new(x, y + hh),
                    Point::new(x + hw, y),
                    Point::new(x + w, y + hh),
                ],
                style.flag("rounded", false),
                polygon_arc(style),
                false,
            );
            p.quad_to(x + hw, y + h * 0.7, x, y + hh);
        }
        _ => return None,
    }
    p.close();
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::PathEl::{Close, LineTo, MoveTo, QuadTo};

    fn pt(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn unrounded_polygon_is_the_points() {
        let pts = [pt(0.0, 0.0), pt(100.0, 30.0), pt(0.0, 60.0)];
        let path = polygon(&pts, &Style::parse("triangle;"));
        assert_eq!(path, Path::polygon(&pts, true));
    }

    #[test]
    fn rounded_polygon_cuts_every_corner() {
        // A square of side 100 with the default arc of 10.
        let pts = [
            pt(0.0, 0.0),
            pt(100.0, 0.0),
            pt(100.0, 100.0),
            pt(0.0, 100.0),
        ];
        let path = polygon(&pts, &Style::parse("rounded=1;"));
        assert_eq!(
            path.els,
            vec![
                MoveTo(pt(0.0, 50.0)),
                LineTo(pt(0.0, 10.0)),
                QuadTo(pt(0.0, 0.0), pt(10.0, 0.0)),
                LineTo(pt(90.0, 0.0)),
                QuadTo(pt(100.0, 0.0), pt(100.0, 10.0)),
                LineTo(pt(100.0, 90.0)),
                QuadTo(pt(100.0, 100.0), pt(90.0, 100.0)),
                LineTo(pt(10.0, 100.0)),
                QuadTo(pt(0.0, 100.0), pt(0.0, 90.0)),
                Close,
            ]
        );
    }

    #[test]
    fn short_sides_limit_the_cut_to_half_the_side() {
        let pts = [pt(0.0, 0.0), pt(8.0, 0.0), pt(8.0, 100.0), pt(0.0, 100.0)];
        let path = polygon(&pts, &Style::parse("rounded=1;arcSize=40;"));
        // The top side is 8 long: both of its corners are cut by 4.
        assert!(path.els.contains(&QuadTo(pt(0.0, 0.0), pt(4.0, 0.0))));
        assert!(path.els.contains(&QuadTo(pt(8.0, 0.0), pt(8.0, 20.0))));
    }

    #[test]
    fn degenerate_input_does_not_panic() {
        for rounded in [false, true] {
            for close in [false, true] {
                for pts in [
                    vec![],
                    vec![pt(1.0, 1.0)],
                    vec![pt(1.0, 1.0), pt(1.0, 1.0)],
                    vec![pt(1.0, 1.0), pt(1.2, 1.1), pt(1.0, 1.0)],
                    vec![pt(f64::NAN, 0.0), pt(1e308, -1e308), pt(0.0, f64::INFINITY)],
                ] {
                    let mut path = Path::new();
                    add_points(&mut path, &pts, rounded, 10.0, close);
                    add_points(&mut path, &pts, rounded, f64::NAN, close);
                }
            }
        }
    }

    #[test]
    fn glass_reaches_over_the_stroke() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        let style = Style::parse("glass=1;strokeWidth=3;");
        let path = glass(&ShapeKind::Rectangle, r, &style).unwrap();
        // ceil(3 / 2) = 2 beyond the bounds on the left, top and right.
        assert_eq!(path.els[0], MoveTo(pt(8.0, 18.0)));
        assert_eq!(path.els[1], LineTo(pt(8.0, 40.0)));
        assert_eq!(path.els[2], QuadTo(pt(60.0, 55.0), pt(112.0, 40.0)));
        assert!(glass(&ShapeKind::Ellipse, r, &style).is_some());
        assert!(glass(&ShapeKind::Rhombus, r, &style).is_some());
        assert!(glass(&ShapeKind::Triangle, r, &style).is_none());
    }
}
