// Shapes ported from jgraph/drawio src/main/webapp/js/grapheditor/Shapes.js and
// src/main/webapp/mxgraph/src/shape/ (mxLine.js, mxDoubleEllipse.js) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Shapes with more than one painted part: notes, cubes, folders, the rectangle
//! and ellipse variants with inner lines, and the line.

use diagrove_geom::Rect;
use diagrove_style::{Color, Style};

use crate::canvas::Canvas;
use crate::{basic, limit, line_arc, num, rounded, FillColor};

/// The `darkOpacity` overlay colour: white for negative values, black otherwise.
fn shade(opacity: f64) -> Option<FillColor> {
    let base = if opacity < 0.0 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    Some(FillColor::Color(base.with_opacity(opacity.abs())))
}

fn opacity(style: &Style, key: &str) -> f64 {
    num(style, key, 0.0).clamp(-1.0, 1.0)
}

/// The rectangle background shared by the shapes upstream derives from
/// mxRectangleShape.
fn rectangle(c: &mut Canvas, r: Rect, style: &Style) {
    if rounded(style) {
        c.roundrect(r.x, r.y, r.width, r.height, basic::radius(r, style));
    } else {
        c.rect(r.x, r.y, r.width, r.height);
    }
    c.fill_and_stroke();
}

pub(crate) fn line(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, _style: &Style) {
    c.begin();
    let mid = y + h / 2.0;
    c.move_to(x, mid);
    c.line_to(x + w, mid);
    c.stroke();
}

pub(crate) fn note(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let s = limit(num(style, "size", 30.0), w.min(h));
    let op = opacity(style, "darkOpacity");
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, 0.0);
    c.line_to(w - s, 0.0);
    c.line_to(w, s);
    c.line_to(w, h);
    c.line_to(0.0, h);
    c.line_to(0.0, 0.0);
    c.close();
    c.fill_and_stroke();
    if op != 0.0 {
        c.set_fill_color(shade(op));
        c.begin();
        c.move_to(w - s, 0.0);
        c.line_to(w - s, s);
        c.line_to(w, s);
        c.close();
        c.fill();
    }
    c.begin();
    c.move_to(w - s, 0.0);
    c.line_to(w - s, s);
    c.line_to(w, s);
    c.stroke();
}

pub(crate) fn cube(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let s = limit(num(style, "size", 20.0), w.min(h));
    let op = opacity(style, "darkOpacity");
    let op2 = opacity(style, "darkOpacity2");
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, 0.0);
    c.line_to(w - s, 0.0);
    c.line_to(w, s);
    c.line_to(w, h);
    c.line_to(s, h);
    c.line_to(0.0, h - s);
    c.line_to(0.0, 0.0);
    c.close();
    c.fill_and_stroke();
    if op != 0.0 {
        c.set_fill_color(shade(op));
        c.begin();
        c.move_to(0.0, 0.0);
        c.line_to(w - s, 0.0);
        c.line_to(w, s);
        c.line_to(s, s);
        c.close();
        c.fill();
    }
    if op2 != 0.0 {
        c.set_fill_color(shade(op2));
        c.begin();
        c.move_to(0.0, 0.0);
        c.line_to(s, s);
        c.line_to(s, h);
        c.line_to(0.0, h - s);
        c.close();
        c.fill();
    }
    c.begin();
    c.move_to(s, h);
    c.line_to(s, s);
    c.line_to(0.0, 0.0);
    c.move_to(s, s);
    c.line_to(w, s);
    c.stroke();
}

pub(crate) fn folder(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    c.translate(x, y);
    let mut dx = limit(num(style, "tabWidth", 60.0), w);
    let dy = limit(num(style, "tabHeight", 20.0), h);
    let left = style.get("tabPosition") == Some("left");
    let is_rounded = rounded(style);
    let mut arc = num(style, "arcSize", 0.1);
    if !style.flag("absoluteArcSize", false) {
        arc *= w.min(h);
    }
    arc = arc.min(w * 0.5).min((h - dy) * 0.5);
    dx = dx.max(arc);
    dx = (w - arc).min(dx);
    if !is_rounded {
        arc = 0.0;
    }
    let a0 = arc.max(0.0);
    c.begin();
    if left {
        c.move_to(a0, dy);
        c.line_to(a0, 0.0);
        c.line_to(dx, 0.0);
        c.line_to(dx, dy);
    } else {
        c.move_to(w - dx, dy);
        c.line_to(w - dx, 0.0);
        c.line_to(w - a0, 0.0);
        c.line_to(w - a0, dy);
    }
    if is_rounded {
        c.move_to(0.0, arc + dy);
        c.arc_to(arc, arc, 0.0, false, true, arc, dy);
        c.line_to(w - arc, dy);
        c.arc_to(arc, arc, 0.0, false, true, w, arc + dy);
        c.line_to(w, h - arc);
        c.arc_to(arc, arc, 0.0, false, true, w - arc, h);
        c.line_to(arc, h);
        c.arc_to(arc, arc, 0.0, false, true, 0.0, h - arc);
    } else {
        c.move_to(0.0, dy);
        c.line_to(w, dy);
        c.line_to(w, h);
        c.line_to(0.0, h);
    }
    c.close();
    c.fill_and_stroke();
    if style.get("folderSymbol") == Some("triangle") {
        c.begin();
        c.move_to(w - 30.0, dy + 20.0);
        c.line_to(w - 20.0, dy + 10.0);
        c.line_to(w - 10.0, dy + 20.0);
        c.close();
        c.stroke();
    }
}

/// The inset of the inner lines of a `process` shape.
pub(crate) fn process_inset(style: &Style, w: f64, h: f64) -> f64 {
    let fixed = style
        .get("fixedSize")
        .is_some_and(|v| !matches!(v.trim(), "0" | "false" | ""));
    let mut inset = num(style, "size", 0.1);
    if fixed {
        inset = limit(inset, w);
    } else {
        inset = w * limit(inset, 1.0);
    }
    if rounded(style) {
        let f = num(style, "arcSize", 15.0) / 100.0;
        inset = inset.max((w * f).min(h * f));
    }
    inset.round()
}

pub(crate) fn process(c: &mut Canvas, r: Rect, style: &Style) {
    rectangle(c, r, style);
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let inset = process_inset(style, w, h);
    c.begin();
    c.move_to(x + inset, y);
    c.line_to(x + inset, y + h);
    c.move_to(x + w - inset, y);
    c.line_to(x + w - inset, y + h);
    c.stroke();
}

pub(crate) fn internal_storage(c: &mut Canvas, r: Rect, style: &Style) {
    rectangle(c, r, style);
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let mut inset: f64 = 0.0;
    if rounded(style) {
        let f = num(style, "arcSize", 15.0) / 100.0;
        inset = inset.max((w * f).min(h * f));
    }
    let dx = inset.max(w.min(num(style, "dx", 20.0)));
    let dy = inset.max(h.min(num(style, "dy", 20.0)));
    c.begin();
    c.move_to(x, y + dy);
    c.line_to(x + w, y + dy);
    c.stroke();
    c.begin();
    c.move_to(x + dx, y);
    c.line_to(x + dx, y + h);
    c.stroke();
}

/// ExtendedShape (`shape=ext`): a rectangle with the `double` border. The
/// `symbol0..n` sub-shapes are not drawn.
pub(crate) fn ext(c: &mut Canvas, r: Rect, style: &Style, sw: f64) {
    rectangle(c, r, style);
    if style.flag("double", false) {
        let margin = (sw + 1.0).max(2.0) + num(style, "margin", 0.0);
        let inner = Rect::new(
            r.x + margin,
            r.y + margin,
            r.width - 2.0 * margin,
            r.height - 2.0 * margin,
        );
        if inner.width > 0.0 && inner.height > 0.0 {
            rectangle(c, inner, style);
        }
    }
}

pub(crate) fn plus(c: &mut Canvas, r: Rect, style: &Style) {
    rectangle(c, r, style);
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let border = (w / 5.0).min(h / 5.0) + 1.0;
    c.begin();
    c.move_to(x + w / 2.0, y + border);
    c.line_to(x + w / 2.0, y + h - border);
    c.move_to(x + border, y + h / 2.0);
    c.line_to(x + w - border, y + h / 2.0);
    c.stroke();
}

pub(crate) fn associative_entity(c: &mut Canvas, r: Rect, style: &Style) {
    rectangle(c, r, style);
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let (hw, hh) = (w / 2.0, h / 2.0);
    c.begin();
    c.add_points(
        &[(x + hw, y), (x + w, y + hh), (x + hw, y + h), (x, y + hh)],
        rounded(style),
        line_arc(style),
        true,
        &[],
    );
    c.stroke();
}

fn ellipse(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.ellipse(x, y, w, h);
    c.fill_and_stroke();
}

fn segment(c: &mut Canvas, x0: f64, y0: f64, x1: f64, y1: f64) {
    c.begin();
    c.move_to(x0, y0);
    c.line_to(x1, y1);
    c.stroke();
}

pub(crate) fn sum_ellipse(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    ellipse(c, x, y, w, h);
    let s2 = 0.145;
    segment(
        c,
        x + w * s2,
        y + h * s2,
        x + w * (1.0 - s2),
        y + h * (1.0 - s2),
    );
    segment(
        c,
        x + w * (1.0 - s2),
        y + h * s2,
        x + w * s2,
        y + h * (1.0 - s2),
    );
}

pub(crate) fn or_ellipse(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    ellipse(c, x, y, w, h);
    segment(c, x, y + h / 2.0, x + w, y + h / 2.0);
    segment(c, x + w / 2.0, y, x + w / 2.0, y + h);
}

pub(crate) fn line_ellipse(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    ellipse(c, x, y, w, h);
    if style.get("line") == Some("vertical") {
        segment(c, x + w / 2.0, y, x + w / 2.0, y + h);
    } else {
        segment(c, x, y + h / 2.0, x + w, y + h / 2.0);
    }
}

pub(crate) fn tape_data(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    ellipse(c, x, y, w, h);
    segment(c, x + w / 2.0, y + h, x + w, y + h);
}

/// The margin between the two outlines of a `doubleEllipse`.
pub(crate) fn double_ellipse_margin(style: &Style, w: f64, h: f64, sw: f64) -> f64 {
    num(style, "margin", (3.0 + sw).min((w / 5.0).min(h / 5.0)))
}

pub(crate) fn double_ellipse(
    c: &mut Canvas,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    style: &Style,
    sw: f64,
) {
    ellipse(c, x, y, w, h);
    let margin = double_ellipse_margin(style, w, h, sw);
    let (w2, h2) = (w - 2.0 * margin, h - 2.0 * margin);
    if w2 > 0.0 && h2 > 0.0 {
        c.ellipse(x + margin, y + margin, w2, h2);
        c.stroke();
    }
}

/// StateShape: `endState` (with the outer ring) and `startState`.
pub(crate) fn state(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, outer: bool) {
    let inset = 4.0_f64.min((w / 5.0).min(h / 5.0));
    if w > 0.0 && h > 0.0 {
        ellipse(c, x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset);
    }
    if outer {
        c.ellipse(x, y, w, h);
        c.stroke();
    }
}

pub(crate) fn waypoint(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style, sw: f64) {
    c.set_fill_color(Some(FillColor::Stroke));
    let s = (num(style, "size", 6.0) - 2.0).max(0.0) + 2.0 * sw;
    c.ellipse(x + (w - s) * 0.5, y + (h - s) * 0.5, s, s);
    c.fill();
}
