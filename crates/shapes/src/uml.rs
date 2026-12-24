// Shapes ported from jgraph/drawio src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! UML shapes: actor, lifeline, frame, boundary, entity, control, destroy and the
//! provided-interface lollipop.

use diagrove_geom::Rect;
use diagrove_style::{ColorValue, Style};

use crate::canvas::Canvas;
use crate::{basic, limit, num, rounded, FillColor};

pub(crate) fn actor(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.translate(x, y);
    // Head
    c.ellipse(w / 4.0, 0.0, w / 2.0, h / 4.0);
    c.fill_and_stroke();
    c.begin();
    c.move_to(w / 2.0, h / 4.0);
    c.line_to(w / 2.0, 2.0 * h / 3.0);
    // Arms
    c.move_to(w / 2.0, h / 3.0);
    c.line_to(0.0, h / 3.0);
    c.move_to(w / 2.0, h / 3.0);
    c.line_to(w, h / 3.0);
    // Legs
    c.move_to(w / 2.0, 2.0 * h / 3.0);
    c.line_to(0.0, h);
    c.move_to(w / 2.0, 2.0 * h / 3.0);
    c.line_to(w, h);
    c.stroke();
}

/// The height of a lifeline's head box (UmlLifeline.getHeadSize).
pub(crate) fn lifeline_head(style: &Style, h: f64) -> f64 {
    let mirror = style.get("lifelineMirror") == Some("1");
    limit(num(style, "size", 40.0), if mirror { h / 2.0 } else { h })
}

/// UmlLifeline. The head is always the participant box: the `participant` icon
/// shapes and the label copy in a mirrored foot are not drawn.
pub(crate) fn lifeline(c: &mut Canvas, r: Rect, style: &Style) {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let size = lifeline_head(style, h);
    let mirror = style.get("lifelineMirror") == Some("1");
    let head = |c: &mut Canvas, top: f64| {
        let b = Rect::new(x, top, w, size);
        if rounded(style) {
            c.roundrect(b.x, b.y, b.width, b.height, basic::radius(b, style));
        } else {
            c.rect(b.x, b.y, b.width, b.height);
        }
        c.fill_and_stroke();
    };
    head(c, y);
    if mirror {
        head(c, y + h - size);
    }
    let line_end = if mirror { h - size } else { h };
    if size < line_end {
        c.set_dashed(style.get("lifelineDashed").is_none_or(|v| v.trim() == "1"));
        if let Some(ColorValue::Color(color)) = style.color("lifelineColor") {
            c.set_stroke_color(Some(color));
        }
        c.begin();
        c.move_to(x + w / 2.0, y + size);
        c.line_to(x + w / 2.0, y + line_end);
        c.stroke();
    }
}

/// The size of a frame's label tab (UmlFrame.paintBackground).
pub(crate) fn frame_tab(style: &Style, w: f64, h: f64) -> (f64, f64) {
    let co = 10.0;
    let w0 = w.min(num(style, "width", 60.0).max(co));
    let h0 = h.min(num(style, "height", 30.0).max(co * 1.5));
    (w0, h0)
}

pub(crate) fn frame(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let co = 10.0;
    let (w0, h0) = frame_tab(style, w, h);
    if let Some(ColorValue::Color(bg)) = style.color("swimlaneFillColor") {
        c.set_fill_color(Some(FillColor::Color(bg)));
        c.rect(x, y, w, h);
        c.fill();
    }
    c.set_fill_color(None);
    c.begin();
    c.move_to(x, y);
    c.line_to(x + w0, y);
    c.line_to(x + w0, y + (h0 - co * 1.5).max(0.0));
    c.line_to(x + (w0 - co).max(0.0), y + h0);
    c.line_to(x, y + h0);
    c.close();
    c.fill_and_stroke();
    c.begin();
    c.move_to(x + w0, y);
    c.line_to(x + w, y);
    c.line_to(x + w, y + h);
    c.line_to(x, y + h);
    c.line_to(x, y + h0);
    c.stroke();
}

pub(crate) fn boundary(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.translate(x, y);
    c.begin();
    c.move_to(0.0, h / 4.0);
    c.line_to(0.0, h * 3.0 / 4.0);
    c.stroke();
    c.begin();
    c.move_to(0.0, h / 2.0);
    c.line_to(w / 6.0, h / 2.0);
    c.stroke();
    c.ellipse(w / 6.0, 0.0, w * 5.0 / 6.0, h);
    c.fill_and_stroke();
}

pub(crate) fn entity(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.ellipse(x, y, w, h);
    c.fill_and_stroke();
    c.begin();
    c.move_to(x + w / 8.0, y + h);
    c.line_to(x + w * 7.0 / 8.0, y + h);
    c.stroke();
}

pub(crate) fn control(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.translate(x, y);
    // Upper line
    c.begin();
    c.move_to(w * 3.0 / 8.0, h / 8.0 * 1.1);
    c.line_to(w * 5.0 / 8.0, 0.0);
    c.stroke();
    // Circle
    c.ellipse(0.0, h / 8.0, w, h * 7.0 / 8.0);
    c.fill_and_stroke();
    // Lower line
    c.begin();
    c.move_to(w * 3.0 / 8.0, h / 8.0 * 1.1);
    c.line_to(w * 5.0 / 8.0, h / 4.0);
    c.stroke();
}

pub(crate) fn destroy(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64) {
    c.translate(x, y);
    c.begin();
    c.move_to(w, 0.0);
    c.line_to(0.0, h);
    c.move_to(0.0, 0.0);
    c.line_to(w, h);
    c.stroke();
}

pub(crate) fn lollipop(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let sz = num(style, "size", 10.0);
    c.translate(x, y);
    c.ellipse((w - sz) / 2.0, 0.0, sz, sz);
    c.fill_and_stroke();
    c.begin();
    c.move_to(w / 2.0, sz);
    c.line_to(w / 2.0, h);
    c.stroke();
}
