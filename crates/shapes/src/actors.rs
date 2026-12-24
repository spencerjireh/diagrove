// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxActor.js, mxCloud.js) and src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Shapes that are one closed outline, filled and stroked (upstream's mxActor
//! family): each function is the shape's `redrawPath`.

use diagrove_style::Style;

use crate::canvas::{Canvas, Seg};
use crate::{fixed_size, limit, line_arc, num, rounded, FillColor};

/// mxActor.paintVertexShape around a `redrawPath`.
fn outline(c: &mut Canvas, x: f64, y: f64, path: impl FnOnce(&mut Canvas)) {
    c.translate(x, y);
    c.begin();
    path(c);
    c.fill_and_stroke();
}

/// `fixedSize` aware size: an absolute size limited to `max`, or a fraction of
/// `extent` limited to `max_fraction`.
fn sized(
    style: &Style,
    extent: f64,
    fixed_default: f64,
    fixed_max: f64,
    relative_default: f64,
    max_fraction: f64,
) -> f64 {
    if fixed_size(style) {
        limit(num(style, "size", fixed_default), fixed_max)
    } else {
        extent * limit(num(style, "size", relative_default), max_fraction)
    }
}

pub(crate) fn cloud(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    outline(c, x, y, |c| {
        c.move_to(0.25 * w, 0.25 * h);
        c.curve_to(0.05 * w, 0.25 * h, 0.0, 0.5 * h, 0.16 * w, 0.55 * h);
        c.curve_to(0.0, 0.66 * h, 0.18 * w, 0.9 * h, 0.31 * w, 0.8 * h);
        c.curve_to(0.4 * w, h, 0.7 * w, h, 0.8 * w, 0.8 * h);
        c.curve_to(w, 0.8 * h, w, 0.6 * h, 0.875 * w, 0.5 * h);
        c.curve_to(w, 0.3 * h, 0.8 * w, 0.1 * h, 0.625 * w, 0.2 * h);
        c.curve_to(0.5 * w, 0.05 * h, 0.3 * w, 0.05 * h, 0.25 * w, 0.25 * h);
        c.close();
    });
}

pub(crate) fn actor(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    outline(c, x, y, |c| {
        let width = w / 3.0;
        c.move_to(0.0, h);
        c.curve_to(
            0.0,
            3.0 * h / 5.0,
            0.0,
            2.0 * h / 5.0,
            w / 2.0,
            2.0 * h / 5.0,
        );
        c.curve_to(
            w / 2.0 - width,
            2.0 * h / 5.0,
            w / 2.0 - width,
            0.0,
            w / 2.0,
            0.0,
        );
        c.curve_to(
            w / 2.0 + width,
            0.0,
            w / 2.0 + width,
            2.0 * h / 5.0,
            w / 2.0,
            2.0 * h / 5.0,
        );
        c.curve_to(w, 2.0 * h / 5.0, w, 3.0 * h / 5.0, w, h);
        c.close();
    });
}

pub(crate) fn card(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = limit(num(style, "size", 30.0), w.min(h));
        c.add_points(
            &[(s, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, s)],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn tape(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dy = h * limit(num(style, "size", 0.4), 1.0);
        let fy = 1.4;
        c.add_curved_path(
            0.0,
            dy / 2.0,
            &[
                Seg::Quad(w / 4.0, dy * fy, w / 2.0, dy / 2.0),
                Seg::Quad(w * 3.0 / 4.0, dy * (1.0 - fy), w, dy / 2.0),
                Seg::Line(w, h - dy / 2.0),
                Seg::Quad(w * 3.0 / 4.0, h - dy * fy, w / 2.0, h - dy / 2.0),
                Seg::Quad(w / 4.0, h - dy * (1.0 - fy), 0.0, h - dy / 2.0),
                Seg::Line(0.0, dy / 2.0),
            ],
            rounded(style),
            line_arc(style),
        );
    });
}

pub(crate) fn document(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dy = h * limit(num(style, "size", 0.3), 1.0);
        let fy = 1.4;
        let is_rounded = rounded(style);
        c.add_curved_path(
            0.0,
            0.0,
            &[
                Seg::Line(w, 0.0),
                Seg::Line(w, h - dy / 2.0),
                Seg::Quad(w * 3.0 / 4.0, h - dy * fy, w / 2.0, h - dy / 2.0),
                Seg::Quad(w / 4.0, h - dy * (1.0 - fy), 0.0, h - dy / 2.0),
                Seg::Line(0.0, if is_rounded { 0.0 } else { dy / 2.0 }),
            ],
            is_rounded,
            line_arc(style),
        );
    });
}

pub(crate) fn trapezoid(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dx = sized(style, w, 20.0, w * 0.5, 0.2, 0.5);
        c.add_points(
            &[(0.0, h), (dx, 0.0), (w - dx, 0.0), (w, h)],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn step(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = sized(style, w, 20.0, w, 0.2, 1.0);
        c.add_points(
            &[
                (0.0, 0.0),
                (w - s, 0.0),
                (w, h / 2.0),
                (w - s, h),
                (0.0, h),
                (s, h / 2.0),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn callout(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = limit(num(style, "size", 30.0), h);
        let dx = w * limit(num(style, "position", 0.5), 1.0);
        let dx2 = w * limit(num(style, "position2", 0.5), 1.0);
        let base = limit(num(style, "base", 20.0), w);
        c.add_points(
            &[
                (0.0, 0.0),
                (w, 0.0),
                (w, h - s),
                (w.min(dx + base), h - s),
                (dx2, h),
                (dx.max(0.0), h - s),
                (0.0, h - s),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[4],
        );
    });
}

pub(crate) fn manual_input(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = h.min(num(style, "size", 30.0));
        c.add_points(
            &[(0.0, h), (0.0, s), (w, 0.0), (w, h)],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

/// The arrow width and head length shared by `singleArrow` and `doubleArrow`.
fn arrow_metrics(w: f64, h: f64, style: &Style) -> (f64, f64, f64) {
    let aw = h * limit(num(style, "arrowWidth", 0.3), 1.0);
    let head = w * limit(num(style, "arrowSize", 0.2), 1.0);
    let at = (h - aw) / 2.0;
    (head, at, at + aw)
}

pub(crate) fn single_arrow(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let (head, at, ab) = arrow_metrics(w, h, style);
        c.add_points(
            &[
                (0.0, at),
                (w - head, at),
                (w - head, 0.0),
                (w, h / 2.0),
                (w - head, h),
                (w - head, ab),
                (0.0, ab),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn double_arrow(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let (head, at, ab) = arrow_metrics(w, h, style);
        c.add_points(
            &[
                (0.0, h / 2.0),
                (head, 0.0),
                (head, at),
                (w - head, at),
                (w - head, 0.0),
                (w, h / 2.0),
                (w - head, h),
                (w - head, ab),
                (head, ab),
                (head, h),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn data_storage(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = sized(style, w, 20.0, w, 0.1, 1.0);
        c.add_curved_path(
            s,
            0.0,
            &[
                Seg::Line(w, 0.0),
                Seg::Quad(w - s * 2.0, h / 2.0, w, h),
                Seg::Line(s, h),
                Seg::Quad(s - s * 2.0, h / 2.0, s, 0.0),
            ],
            rounded(style),
            line_arc(style),
        );
    });
}

pub(crate) fn or(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        c.add_curved_path(
            0.0,
            0.0,
            &[Seg::Quad(w, 0.0, w, h / 2.0), Seg::Quad(w, h, 0.0, h)],
            rounded(style),
            line_arc(style),
        );
    });
}

pub(crate) fn xor(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        c.add_curved_path(
            0.0,
            0.0,
            &[
                Seg::Quad(w, 0.0, w, h / 2.0),
                Seg::Quad(w, h, 0.0, h),
                Seg::Quad(w / 2.0, h / 2.0, 0.0, 0.0),
            ],
            rounded(style),
            line_arc(style),
        );
    });
}

pub(crate) fn loop_limit(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = (w / 2.0).min(h.min(num(style, "size", 20.0)));
        c.add_points(
            &[
                (s, 0.0),
                (w - s, 0.0),
                (w, s * 0.8),
                (w, h),
                (0.0, h),
                (0.0, s * 0.8),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn off_page_connector(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let s = h * limit(num(style, "size", 3.0 / 8.0), 1.0);
        c.add_points(
            &[(0.0, 0.0), (w, 0.0), (w, h - s), (w / 2.0, h), (0.0, h - s)],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn delay(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    outline(c, x, y, |c| {
        let dx = w.min(h / 2.0);
        c.move_to(0.0, 0.0);
        c.line_to(w - dx, 0.0);
        c.quad_to(w, 0.0, w, h / 2.0);
        c.quad_to(w, h, w - dx, h);
        c.line_to(0.0, h);
        c.close();
    });
}

pub(crate) fn cross(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let m = h.min(w);
        let size = limit(m * num(style, "size", 0.2), m);
        let t = (h - size) / 2.0;
        let b = t + size;
        let l = (w - size) / 2.0;
        let r = l + size;
        c.move_to(0.0, t);
        c.line_to(l, t);
        c.line_to(l, 0.0);
        c.line_to(r, 0.0);
        c.line_to(r, t);
        c.line_to(w, t);
        c.line_to(w, b);
        c.line_to(r, b);
        c.line_to(r, h);
        c.line_to(l, h);
        c.line_to(l, b);
        c.line_to(0.0, b);
        c.close();
    });
}

pub(crate) fn display(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dx = w.min(h / 2.0);
        let s = (w - dx).min(num(style, "size", 0.25).max(0.0) * w);
        c.move_to(0.0, h / 2.0);
        c.line_to(s, 0.0);
        c.line_to(w - dx, 0.0);
        c.quad_to(w, 0.0, w, h / 2.0);
        c.quad_to(w, h, w - dx, h);
        c.line_to(s, h);
        c.close();
    });
}

pub(crate) fn corner(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dx = limit(num(style, "dx", 20.0), w);
        let dy = limit(num(style, "dy", 20.0), h);
        c.add_points(
            &[(0.0, 0.0), (w, 0.0), (w, dy), (dx, dy), (dx, h), (0.0, h)],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn tee(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    outline(c, x, y, |c| {
        let dx = limit(num(style, "dx", 20.0), w);
        let dy = limit(num(style, "dy", 20.0), h);
        c.add_points(
            &[
                (0.0, 0.0),
                (w, 0.0),
                (w, dy),
                ((w + dx) / 2.0, dy),
                ((w + dx) / 2.0, h),
                ((w - dx) / 2.0, h),
                ((w - dx) / 2.0, dy),
                (0.0, dy),
            ],
            rounded(style),
            line_arc(style),
            true,
            &[],
        );
    });
}

pub(crate) fn crossbar(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    outline(c, x, y, |c| {
        c.move_to(0.0, 0.0);
        c.line_to(0.0, h);
        c.move_to(w, 0.0);
        c.line_to(w, h);
        c.move_to(0.0, h / 2.0);
        c.line_to(w, h / 2.0);
    });
}

pub(crate) fn curly_bracket(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    c.set_fill_color(Some(FillColor::None));
    outline(c, x, y, |c| {
        let s = w * limit(num(style, "size", 0.5), 1.0);
        c.add_points(
            &[
                (w, 0.0),
                (s, 0.0),
                (s, h / 2.0),
                (0.0, h / 2.0),
                (s, h / 2.0),
                (s, h),
                (w, h),
            ],
            rounded(style),
            line_arc(style),
            false,
            &[],
        );
    });
}
