// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxCylinder.js) and
// src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The cylinder family: `cylinder3`, the legacy `cylinder` and `cylinder2`,
//! `datastore`, and the shapes upstream derives from mxCylinder (`message`,
//! `module`, `component`).

use diagrove_geom::Rect;
use diagrove_style::Style;

use crate::canvas::Canvas;
use crate::{limit, num, Part};

/// CylinderShape3 (`shape=cylinder3`), with the `size` and `lid` styles.
pub(crate) fn cylinder3(r: Rect, style: &Style) -> Vec<Part> {
    let mut c = Canvas::for_style(style);
    let (w, h) = (r.width, r.height);
    let size = limit(num(style, "size", 15.0), h * 0.5);
    let lid = style.flag("lid", true);
    c.translate(r.x, r.y);
    if size == 0.0 {
        c.rect(0.0, 0.0, w, h);
        c.fill_and_stroke();
    } else {
        c.begin();
        if lid {
            c.move_to(0.0, size);
            c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, 0.0);
            c.arc_to(w * 0.5, size, 0.0, false, true, w, size);
        } else {
            c.move_to(0.0, 0.0);
            c.arc_to(w * 0.5, size, 0.0, false, false, w * 0.5, size);
            c.arc_to(w * 0.5, size, 0.0, false, false, w, 0.0);
        }
        c.line_to(w, h - size);
        c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, h);
        c.arc_to(w * 0.5, size, 0.0, false, true, 0.0, h - size);
        c.close();
        c.fill_and_stroke();
        if lid {
            c.begin();
            c.move_to(w, size);
            c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, 2.0 * size);
            c.arc_to(w * 0.5, size, 0.0, false, true, 0.0, size);
            c.stroke();
        }
    }
    c.finish()
}

/// The legacy flexible cylinder (`shape=cylinder2`).
pub(crate) fn cylinder2(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let size = limit(num(style, "size", 15.0), h * 0.5);
    c.translate(x, y);
    if size == 0.0 {
        c.rect(0.0, 0.0, w, h);
        c.fill_and_stroke();
    } else {
        c.begin();
        c.move_to(0.0, size);
        c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, 0.0);
        c.arc_to(w * 0.5, size, 0.0, false, true, w, size);
        c.line_to(w, h - size);
        c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, h);
        c.arc_to(w * 0.5, size, 0.0, false, true, 0.0, h - size);
        c.close();
        c.fill_and_stroke();
        c.begin();
        c.move_to(w, size);
        c.arc_to(w * 0.5, size, 0.0, false, true, w * 0.5, 2.0 * size);
        c.arc_to(w * 0.5, size, 0.0, false, true, 0.0, size);
        c.stroke();
    }
}

/// mxCylinder (`shape=cylinder`). The size follows the height, up to 40; the
/// `size` style is not read by this shape.
pub(crate) fn cylinder(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, _style: &Style) {
    let dy = 40.0_f64.min((h / 5.0).round());
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, dy);
    c.curve_to(0.0, -dy / 3.0, w, -dy / 3.0, w, dy);
    c.line_to(w, h - dy);
    c.curve_to(w, h + dy / 3.0, 0.0, h + dy / 3.0, 0.0, h - dy);
    c.close();
    c.fill_and_stroke();
    c.begin();
    c.move_to(0.0, dy);
    c.curve_to(0.0, 2.0 * dy, w, 2.0 * dy, w, dy);
    c.stroke();
}

/// DataStoreShape (`shape=datastore`): a cylinder with three rings.
pub(crate) fn datastore(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, _style: &Style, sw: f64) {
    let dy = (h / 2.0).min((h / 8.0).round() + sw - 1.0);
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, dy);
    c.curve_to(0.0, -dy / 3.0, w, -dy / 3.0, w, dy);
    c.line_to(w, h - dy);
    c.curve_to(w, h + dy / 3.0, 0.0, h + dy / 3.0, 0.0, h - dy);
    c.close();
    c.fill_and_stroke();
    c.begin();
    for i in 0..3 {
        // Upstream moves the canvas down between the three curves. The rough canvas
        // builds its path without the canvas translate, so a sketched datastore has
        // all three in the first one's place.
        let o = if c.is_rough() {
            0.0
        } else {
            f64::from(i) * dy / 2.0
        };
        c.move_to(0.0, dy + o);
        c.curve_to(0.0, 2.0 * dy + o, w, 2.0 * dy + o, w, dy + o);
    }
    c.stroke();
}

/// MessageShape (`shape=message`): an envelope.
pub(crate) fn message(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, 0.0);
    c.line_to(w, 0.0);
    c.line_to(w, h);
    c.line_to(0.0, h);
    c.close();
    c.fill_and_stroke();
    c.begin();
    c.move_to(0.0, 0.0);
    c.line_to(w / 2.0, h / 2.0);
    c.line_to(w, 0.0);
    c.stroke();
}

/// ModuleShape (`shape=module`) and ComponentShape (`shape=component`).
pub(crate) fn module(
    c: &mut Canvas,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    style: &Style,
    component: bool,
) {
    let (dx, dy, y0, y1);
    if component {
        dx = num(style, "jettyWidth", 32.0);
        dy = num(style, "jettyHeight", 12.0);
        y0 = 0.3 * h - dy / 2.0;
        y1 = 0.7 * h - dy / 2.0;
    } else {
        dx = num(style, "jettyWidth", 20.0);
        dy = num(style, "jettyHeight", 10.0);
        y0 = dy.min(h - dy);
        y1 = (y0 + 2.0 * dy).min(h - dy);
    }
    let x0 = dx / 2.0;
    let x1 = x0 + dx / 2.0;
    c.translate(x, y);
    c.begin();
    c.move_to(x0, 0.0);
    c.line_to(w, 0.0);
    c.line_to(w, h);
    c.line_to(x0, h);
    c.line_to(x0, y1 + dy);
    c.line_to(0.0, y1 + dy);
    c.line_to(0.0, y1);
    c.line_to(x0, y1);
    c.line_to(x0, y0 + dy);
    c.line_to(0.0, y0 + dy);
    c.line_to(0.0, y0);
    c.line_to(x0, y0);
    c.close();
    c.fill_and_stroke();
    c.begin();
    c.move_to(x0, y0);
    c.line_to(x1, y0);
    c.line_to(x1, y0 + dy);
    c.line_to(x0, y0 + dy);
    c.move_to(x0, y1);
    c.line_to(x1, y1);
    c.line_to(x1, y1 + dy);
    c.line_to(x0, y1 + dy);
    c.stroke();
}
