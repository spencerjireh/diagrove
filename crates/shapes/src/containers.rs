// Shapes ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxSwimlane.js, mxImageShape.js, mxLabel.js) and
// src/main/webapp/js/grapheditor/Shapes.js (TableShape, TableRowShape,
// PartialRectangleShape) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Containers and image cells: the swimlane, the table and its rows, the partial
//! rectangle that table cells use, the image shape and the image of a label.
//!
//! The grid lines of a table depend on its rows and cells, so the scene builder
//! adds them (`diagrove-scene`, `table.rs`).

use diagrove_style::{ColorValue, Style};

use crate::canvas::Canvas;
use crate::{arc_size, num, rounded, FillColor};

/// `mxUtils.getValue(style, key, 1) == 1` for the swimlane part switches.
fn on(style: &Style, key: &str) -> bool {
    style.get(key).is_none_or(|v| v.trim() == "1")
}

/// The swimlane's `horizontal` style: the title is at the top when set (the
/// default), at the left otherwise.
pub fn swimlane_horizontal(style: &Style) -> bool {
    on(style, "horizontal")
}

/// mxSwimlane.getTitleSize: `startSize`, 40 when absent.
pub fn title_size(style: &Style) -> f64 {
    num(style, "startSize", 40.0).max(0.0)
}

fn lane_fill(style: &Style) -> Option<FillColor> {
    match style.color("swimlaneFillColor") {
        Some(ColorValue::Color(c)) => Some(FillColor::Color(c)),
        _ => None,
    }
}

/// mxSwimlane.getSwimlaneArcSize.
fn swimlane_arc_size(style: &Style, w: f64, h: f64, start: f64) -> f64 {
    if style.flag("absoluteArcSize", false) {
        (w / 2.0).min((h / 2.0).min(num(style, "arcSize", 20.0) / 2.0))
    } else {
        let f = num(style, "arcSize", 15.0) / 100.0;
        start * f * 3.0
    }
}

/// mxSwimlane.getSwimlaneCornerSize. `corners` is `swimlaneCorners=1`, which a
/// table never honours.
fn swimlane_corner_size(style: &Style, w: f64, h: f64, start: f64, corners: bool) -> f64 {
    let size = if swimlane_horizontal(style) { h } else { w };
    if !corners {
        return (size - start).min(start.min(swimlane_arc_size(style, w, h, start)));
    }
    let mut base = start;
    if !style.flag("absoluteArcSize", false) {
        base = start.max(20.0_f64.min(w.min(h) / 3.0));
    }
    (size / 2.0)
        .min(size - start)
        .min(swimlane_arc_size(style, w, h, base))
        .max(0.0)
}

/// mxSwimlane.getCornerInset.
fn corner_inset(d: f64, r: f64, rr: f64) -> f64 {
    let t = 1.0 - (d.max(0.0) / r).sqrt();
    rr * t * t
}

/// Ends a body path: stroked, filled with the lane fill, or both.
fn body_paint(c: &mut Canvas, body: bool, filled: bool) {
    if body {
        if filled {
            c.fill_and_stroke();
        } else {
            c.stroke();
        }
    } else if filled {
        c.fill();
    }
}

fn head_paint(c: &mut Canvas, head: bool) {
    if head {
        c.fill_and_stroke();
    } else {
        c.fill();
    }
}

/// mxSwimlane.paintVertexShape.
pub(crate) fn swimlane(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    swimlane_with(
        c,
        x,
        y,
        w,
        h,
        style,
        true,
        style.flag("swimlaneCorners", false),
    );
}

#[allow(clippy::too_many_arguments)]
fn swimlane_with(
    c: &mut Canvas,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    style: &Style,
    fixed_header_default: bool,
    corners: bool,
) {
    let mut start = title_size(style);
    let fixed_header = style
        .get("fixedHeader")
        .map_or(fixed_header_default, |v| !matches!(v.trim(), "0" | "false"));
    if start == 0.0 && !fixed_header {
        return;
    }
    let horizontal = swimlane_horizontal(style);
    start = start.min(if horizontal { h } else { w });
    c.translate(x, y);
    let mut r = 0.0;
    if rounded(style) {
        r = swimlane_corner_size(style, w, h, start, corners);
        paint_rounded_swimlane(c, w, h, start, r, style);
    } else {
        paint_swimlane(c, w, h, start, style);
    }
    paint_footer(c, w, h, start, r, style);
    paint_separator(c, w, h, start, r, style);
    if style.get("image").is_some() {
        let size = 16.0;
        if horizontal {
            c.image(w - size, 0.0, size, size, false);
        } else {
            c.image(0.0, 0.0, size, size, false);
        }
    }
}

fn paint_swimlane(c: &mut Canvas, w: f64, h: f64, start: f64, style: &Style) {
    let fill = lane_fill(style);
    let line = on(style, "swimlaneLine");
    let head = on(style, "swimlaneHead");
    let body = on(style, "swimlaneBody");
    if swimlane_horizontal(style) {
        c.begin();
        c.move_to(0.0, start);
        c.line_to(0.0, 0.0);
        c.line_to(w, 0.0);
        c.line_to(w, start);
        head_paint(c, head);
        if start < h {
            if fill.is_some() {
                c.set_fill_color(fill);
            }
            c.begin();
            c.move_to(0.0, start);
            c.line_to(0.0, h);
            c.line_to(w, h);
            c.line_to(w, start);
            body_paint(c, body, fill.is_some());
        }
    } else {
        c.begin();
        c.move_to(start, 0.0);
        c.line_to(0.0, 0.0);
        c.line_to(0.0, h);
        c.line_to(start, h);
        head_paint(c, head);
        if start < w {
            if fill.is_some() {
                c.set_fill_color(fill);
            }
            c.begin();
            c.move_to(start, 0.0);
            c.line_to(w, 0.0);
            c.line_to(w, h);
            c.line_to(start, h);
            body_paint(c, body, fill.is_some());
        }
    }
    if line {
        paint_divider(c, w, h, start, None, style);
    }
}

fn paint_rounded_swimlane(c: &mut Canvas, w: f64, h: f64, start: f64, r: f64, style: &Style) {
    let fill = lane_fill(style);
    let line = on(style, "swimlaneLine");
    let head = on(style, "swimlaneHead");
    let body = on(style, "swimlaneBody");
    let horizontal = swimlane_horizontal(style);
    let rr = ((if horizontal { w } else { h }) / 2.0).min(r);
    let split = start < r;
    let (mut ins, mut ctl, mut cb) = (0.0, 0.0, 0.0);
    if split {
        ins = corner_inset(start, r, rr);
        ctl = rr * (1.0 - (start / r).sqrt());
        cb = (start * r).sqrt();
    }
    if horizontal {
        c.begin();
        if split {
            c.move_to(w - ins, start);
            c.quad_to(w - ctl, 0.0, w - rr, 0.0);
            c.line_to(rr, 0.0);
            c.quad_to(ctl, 0.0, ins, start);
        } else {
            c.move_to(w, start);
            c.line_to(w, r);
            c.quad_to(w, 0.0, w - (w / 2.0).min(r), 0.0);
            c.line_to((w / 2.0).min(r), 0.0);
            c.quad_to(0.0, 0.0, 0.0, r);
            c.line_to(0.0, start);
        }
        head_paint(c, head);
        if start < h {
            if fill.is_some() {
                c.set_fill_color(fill);
            }
            c.begin();
            if split {
                c.move_to(ins, start);
                c.quad_to(0.0, cb, 0.0, r);
            } else {
                c.move_to(0.0, start);
            }
            c.line_to(0.0, h - r);
            c.quad_to(0.0, h, (w / 2.0).min(r), h);
            c.line_to(w - (w / 2.0).min(r), h);
            c.quad_to(w, h, w, h - r);
            if split {
                c.line_to(w, r);
                c.quad_to(w, cb, w - ins, start);
            } else {
                c.line_to(w, start);
            }
            body_paint(c, body, fill.is_some());
        }
    } else {
        c.begin();
        if split {
            c.move_to(start, ins);
            c.quad_to(0.0, ctl, 0.0, rr);
            c.line_to(0.0, h - rr);
            c.quad_to(0.0, h - ctl, start, h - ins);
        } else {
            c.move_to(start, 0.0);
            c.line_to(r, 0.0);
            c.quad_to(0.0, 0.0, 0.0, (h / 2.0).min(r));
            c.line_to(0.0, h - (h / 2.0).min(r));
            c.quad_to(0.0, h, r, h);
            c.line_to(start, h);
        }
        head_paint(c, head);
        if start < w {
            if fill.is_some() {
                c.set_fill_color(fill);
            }
            c.begin();
            if split {
                c.move_to(start, h - ins);
                c.quad_to(cb, h, r, h);
            } else {
                c.move_to(start, h);
            }
            c.line_to(w - r, h);
            c.quad_to(w, h, w, h - (h / 2.0).min(r));
            c.line_to(w, (h / 2.0).min(r));
            c.quad_to(w, 0.0, w - r, 0.0);
            if split {
                c.line_to(r, 0.0);
                c.quad_to(cb, 0.0, start, ins);
            } else {
                c.line_to(start, 0.0);
            }
            body_paint(c, body, fill.is_some());
        }
    }
    if line {
        paint_divider(c, w, h, start, Some(r), style);
    }
}

fn paint_footer(c: &mut Canvas, w: f64, h: f64, start: f64, r: f64, style: &Style) {
    let horizontal = swimlane_horizontal(style);
    let size = if horizontal { h } else { w };
    let footer = num(style, "footerSize", 0.0).max(0.0).min(size - start);
    if footer.is_nan() || footer <= 0.0 {
        return;
    }
    c.set_fill_color(None);
    c.begin();
    if horizontal {
        let rr = (w / 2.0).min(r);
        if h - footer < r {
            let yf = h - footer;
            let px = corner_inset(yf, r, rr);
            let by = (yf * r).sqrt();
            c.move_to(px, yf);
            c.quad_to(0.0, by, 0.0, r);
            c.line_to(0.0, h - r);
            c.quad_to(0.0, h, rr, h);
            c.line_to(w - rr, h);
            c.quad_to(w, h, w, h - r);
            c.line_to(w, r);
            c.quad_to(w, by, w - px, yf);
        } else if footer >= r {
            c.move_to(0.0, h - footer);
            c.line_to(0.0, h - r);
            c.quad_to(0.0, h, rr, h);
            c.line_to(w - rr, h);
            c.quad_to(w, h, w, h - r);
            c.line_to(w, h - footer);
        } else {
            let t = 1.0 - (footer / r).sqrt();
            let px = rr * t * t;
            let bx = rr * t;
            c.move_to(px, h - footer);
            c.quad_to(bx, h, rr, h);
            c.line_to(w - rr, h);
            c.quad_to(w - bx, h, w - px, h - footer);
        }
    } else {
        let rr = (h / 2.0).min(r);
        if w - footer < r {
            let xf = w - footer;
            let py = corner_inset(xf, r, rr);
            let bx = (xf * r).sqrt();
            c.move_to(xf, py);
            c.quad_to(bx, 0.0, r, 0.0);
            c.line_to(w - r, 0.0);
            c.quad_to(w, 0.0, w, rr);
            c.line_to(w, h - rr);
            c.quad_to(w, h, w - r, h);
            c.line_to(r, h);
            c.quad_to(bx, h, xf, h - py);
        } else if footer >= r {
            c.move_to(w - footer, 0.0);
            c.line_to(w - r, 0.0);
            c.quad_to(w, 0.0, w, rr);
            c.line_to(w, h - rr);
            c.quad_to(w, h, w - r, h);
            c.line_to(w - footer, h);
        } else {
            let t = 1.0 - (footer / r).sqrt();
            let py = rr * t * t;
            let by = rr * t;
            c.move_to(w - footer, py);
            c.quad_to(w, by, w, rr);
            c.line_to(w, h - rr);
            c.quad_to(w, h - by, w - footer, h - py);
        }
    }
    c.close();
    // Upstream strokes only when the cell has no fill; a fill part paints nothing
    // then, so both cases are one fill-and-stroke.
    c.fill_and_stroke();
}

fn paint_divider(c: &mut Canvas, w: f64, h: f64, start: f64, r: Option<f64>, style: &Style) {
    if start == 0.0 {
        return;
    }
    let horizontal = swimlane_horizontal(style);
    let ins = match r {
        Some(r) if start < r => {
            corner_inset(start, r, ((if horizontal { w } else { h }) / 2.0).min(r))
        }
        _ => 0.0,
    };
    c.begin();
    if horizontal {
        c.move_to(ins, start);
        c.line_to(w - ins, start);
    } else {
        c.move_to(start, ins);
        c.line_to(start, h - ins);
    }
    c.stroke();
}

fn paint_separator(c: &mut Canvas, w: f64, h: f64, start: f64, r: f64, style: &Style) {
    let Some(ColorValue::Color(color)) = style.color("separatorColor") else {
        return;
    };
    let horizontal = swimlane_horizontal(style);
    let split = start < r;
    let rr = if split {
        ((if horizontal { w } else { h }) / 2.0).min(r)
    } else {
        0.0
    };
    let ins = if split {
        corner_inset(start, r, rr)
    } else {
        0.0
    };
    let cb = if split { (start * r).sqrt() } else { 0.0 };
    c.set_stroke_color(Some(color));
    c.set_dashed(true);
    c.begin();
    if horizontal {
        if split {
            c.move_to(w - ins, start);
            c.quad_to(w, cb, w, r);
        } else {
            c.move_to(w, start);
        }
        c.line_to(w, h);
    } else {
        if split {
            c.move_to(start, ins);
            c.quad_to(cb, 0.0, r, 0.0);
        } else {
            c.move_to(start, 0.0);
        }
        c.line_to(w, 0.0);
    }
    c.stroke();
}

/// TableShape.paintVertexShape without the grid lines, also used for table rows.
/// The collapsed rendering (`tableRender=collapsed`) and the stripe colours are
/// not drawn.
pub(crate) fn table(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    if table_is_lane(style) {
        swimlane_with(c, x, y, w, h, style, false, false);
    } else if rounded(style) {
        c.roundrect(x, y, w, h, arc_size(style, w, h));
        c.fill_and_stroke();
    } else {
        partial_rectangle(c, x, y, w, h, style);
    }
}

/// Whether a table is painted by the swimlane's painter: it has a title, or its
/// header is fixed (TableShape.paintVertexShape).
pub(crate) fn table_is_lane(style: &Style) -> bool {
    let fixed_header = style
        .get("fixedHeader")
        .is_some_and(|v| !matches!(v.trim(), "0" | "false"));
    title_size(style) != 0.0 || (fixed_header && !rounded(style))
}

/// PartialRectangleShape: a filled rectangle whose sides are stroked one by one
/// (`top`, `right`, `bottom`, `left`, all on by default) with square line caps.
pub(crate) fn partial_rectangle(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    c.set_stroke_none();
    c.rect(x, y, w, h);
    c.fill();
    c.restore_stroke();

    let sides = [
        on(style, "top"),
        on(style, "right"),
        on(style, "bottom"),
        on(style, "left"),
    ];
    let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
    // The square caps reach half a stroke width past each end of a run of sides.
    // The sketch style draws the plain lines, with its own caps.
    let cap = if c.is_rough() {
        0.0
    } else {
        num(style, "strokeWidth", 1.0).max(0.0) / 2.0
    };
    let extend = |from: (f64, f64), to: (f64, f64)| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.0 {
            (to.0 + dx / len * cap, to.1 + dy / len * cap)
        } else {
            to
        }
    };
    c.begin();
    let mut drew = false;
    let mut i = 0;
    while i < 4 {
        if !sides[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < 4 && sides[j] {
            j += 1;
        }
        // Sides i..j form one run through corners[i..=j].
        let first = extend(corners[i + 1], corners[i]);
        c.move_to(first.0, first.1);
        for corner in &corners[(i + 1)..j] {
            c.line_to(corner.0, corner.1);
        }
        let last = extend(corners[j - 1], corners[j]);
        c.line_to(last.0, last.1);
        drew = true;
        i = j;
    }
    if drew {
        c.stroke();
    }
}

/// mxImageShape.paintVertexShape: the optional background and border around the
/// cell's image. Without an `image` the shape is a plain rectangle.
pub(crate) fn image(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    if style.get("image").is_none() {
        c.rect(x, y, w, h);
        c.fill_and_stroke();
        return;
    }
    let r = if rounded(style) {
        arc_size(style, w, h)
    } else {
        0.0
    };
    let outline = |c: &mut Canvas| {
        if r > 0.0 {
            c.roundrect(x, y, w, h, r);
        } else {
            c.rect(x, y, w, h);
        }
    };
    let color = |key: &str| match style.color(key) {
        Some(ColorValue::Color(color)) => Some(color),
        _ => None,
    };
    let border = color("imageBorder");
    if let Some(background) = color("imageBackground") {
        c.set_fill_color(Some(FillColor::Color(background)));
        match border {
            Some(b) => c.set_stroke_color(Some(b)),
            None => c.set_stroke_none(),
        }
        outline(c);
        c.fill_and_stroke();
    }
    let aspect = style.get("imageAspect").is_none_or(|v| v.trim() != "0");
    c.image(x, y, w, h, aspect);
    if let Some(b) = border {
        c.set_stroke_color(Some(b));
        outline(c);
        c.stroke();
    }
}

/// mxLabel.paintImage: the image of a `label` cell, placed by `imageAlign`,
/// `imageVerticalAlign`, `imageWidth`, `imageHeight` and `spacing`.
pub(crate) fn label_image(c: &mut Canvas, x: f64, y: f64, w: f64, h: f64, style: &Style) {
    let width = num(style, "imageWidth", 24.0);
    let height = num(style, "imageHeight", 24.0);
    let spacing = num(style, "spacing", 2.0) + 5.0;
    let ix = match style.get("imageAlign") {
        Some("center") => x + (w - width) / 2.0,
        Some("right") => x + w - width - spacing,
        _ => x + spacing,
    };
    let iy = match style.get("imageVerticalAlign") {
        Some("top") => y + spacing,
        Some("bottom") => y + h - height - spacing,
        _ => y + (h - height) / 2.0,
    };
    c.image(ix, iy, width, height, false);
}
