// Label placement follows jgraph/drawio mxgraph/src/util/mxSvgCanvas2D.js,
// mxgraph/src/shape/mxText.js and mxgraph/src/view/mxCellRenderer.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: reimplemented in Rust for Diagrove.

//! Label preparation and placement.
//!
//! Plain labels (`html=0`) are laid out as lines of text. HTML labels (`html=1`) go
//! through the layout engine in `diagrove_text::rich`; this module works out the
//! boxes draw.io puts around the markup (label bounds, spacing, overflow mode,
//! rotation) and places the result.

use diagrove_geom::{Affine, Path, Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry};
use diagrove_style::{Color, ColorValue, Style};
use diagrove_text::rich::{self, HAlign, LabelBox, LabelFont, LabelFrame, Rgba, VAlign};
use diagrove_text::{Align, Fonts, TextStyle};

use crate::Builder;

struct Prepared {
    text: String,
    color: Color,
    style: TextStyle,
}

struct Plain {
    path: Path,
    /// The label's box as draw.io measures it (whole pixels), used for export bounds.
    bounds: Rect,
    background: Option<(Rect, Color)>,
}

/// A placed label: filled paths in paint order, in page coordinates.
pub(crate) struct Outcome {
    pub pieces: Vec<(Path, Color)>,
    /// The label's bounding box as draw.io computes it, used for export bounds.
    pub bounds: Rect,
}

/// The label of a vertex whose bounds are `rect`.
pub(crate) fn vertex(builder: &mut Builder, element: &Element, rect: Rect) -> Option<Outcome> {
    let style = &element.style;
    let fonts = builder.fonts?;
    if element.label.is_empty() || style.flag("noLabel", false) {
        return None;
    }
    if style.flag("html", false) {
        return rich_vertex(builder, element, rect);
    }
    let text = prepare(builder, element)?;
    let plain = plain_vertex(fonts, &text, rect, style);
    let rotation = style.f64_or("rotation", 0.0);
    let center = rect.center();
    let path = if rotation != 0.0 {
        plain
            .path
            .transformed(&Affine::rotate_around(rotation, center))
    } else {
        plain.path
    };
    Some(Outcome {
        pieces: vec![(path, text.color)],
        bounds: plain.bounds.rotated_bounds_around(rotation, center),
    })
}

/// The label of an edge drawn along `route`.
pub(crate) fn edge(
    builder: &mut Builder,
    element: &Element,
    route: &[Point],
    geometry: &Geometry,
) -> Option<Outcome> {
    let style = &element.style;
    let fonts = builder.fonts?;
    if element.label.is_empty() || style.flag("noLabel", false) {
        return None;
    }
    if style.flag("html", false) {
        return rich_edge(builder, element, route, geometry);
    }
    let text = prepare(builder, element)?;
    let plain = plain_edge(fonts, &text, route, geometry, style);
    let mut pieces = Vec::new();
    if let Some((rect, color)) = plain.background {
        pieces.push((Path::rect(rect), color));
    }
    pieces.push((plain.path, text.color));
    Some(Outcome {
        pieces,
        bounds: plain.bounds,
    })
}

fn prepare(builder: &mut Builder, element: &Element) -> Option<Prepared> {
    let style = &element.style;
    let text = element.label.clone();
    if text.trim().is_empty() {
        return None;
    }

    let default_size = if element.kind == ElementKind::Edge {
        11.0
    } else {
        12.0
    };
    let bits = style.f64_or("fontStyle", 0.0) as u32;
    if bits & !3 != 0 {
        builder.note(element, "underline and strike-through are not rendered yet");
    }
    if let Some(family) = style.get("fontFamily") {
        if !Fonts::has_family(family) {
            builder.note(
                element,
                format!("font {family:?} is not bundled; used the default sans"),
            );
        }
    }
    for key in ["labelPosition", "verticalLabelPosition"] {
        if style
            .get(key)
            .is_some_and(|v| v != "center" && v != "middle")
        {
            builder.note(
                element,
                "label positions outside the shape are not applied yet",
            );
        }
    }
    if style.get("horizontal") == Some("0") {
        builder.note(element, "vertical labels are not rendered yet");
    }

    let opacity = style.f64_or("textOpacity", 100.0) / 100.0;
    let color = style
        .color("fontColor")
        .map_or(Some(Color::BLACK), |c| c.resolve(Some(Color::BLACK)))
        .unwrap_or(Color::BLACK)
        .with_opacity(opacity);

    Some(Prepared {
        text,
        color,
        style: TextStyle {
            size: style.f64_or("fontSize", default_size).max(1.0),
            bold: bits & 1 != 0,
            italic: bits & 2 != 0,
        },
    })
}

fn plain_vertex(fonts: &Fonts, text: &Prepared, rect: Rect, style: &Style) -> Plain {
    let base = style.f64_or("spacing", 2.0);
    let left = style.f64_or("spacingLeft", 0.0) + base;
    let right = style.f64_or("spacingRight", 0.0) + base;
    let top = style.f64_or("spacingTop", 0.0) + base;
    let bottom = style.f64_or("spacingBottom", 0.0) + base;
    // Extra room draw.io adds above top-aligned and below bottom-aligned labels
    // (mxText.baseSpacingTop / baseSpacingBottom as set in Graph.js).
    const BASE_TOP: f64 = 5.0;
    const BASE_BOTTOM: f64 = 1.0;

    // draw.io lays the label out in a box of the cell width minus the spacing, plus
    // two pixels of slack (mxSvgCanvas2D.foreignObjectPadding).
    let wrap = (style.get("whiteSpace") == Some("wrap"))
        .then(|| (rect.width - left - right + 2.0).round().max(0.0));
    let layout = fonts.layout(&text.text, &text.style, wrap);

    // draw.io positions the label with a flex box whose origin is rounded to whole
    // pixels (mxSvgCanvas2D.createCss / updateTextNodes). The box is one pixel high,
    // so vertically centred text is centred on the middle of that pixel and
    // bottom-aligned text ends at its far edge. Horizontally the box is one pixel
    // wide for unwrapped labels and as wide as the wrap width for wrapped ones.
    let wrapped = wrap.is_some();
    let box_width = wrap.map_or(1.0, f64::round);
    let (align, anchor_x) = match style.get("align").unwrap_or("center") {
        "left" => (Align::Left, (rect.x + left).round()),
        "right" => {
            let start = (rect.right() - right - if wrapped { box_width } else { 0.0 }).round();
            (Align::Right, start + box_width)
        }
        _ => {
            let center = rect.center().x + (left - right) / 2.0;
            let start = (center - if wrapped { box_width / 2.0 } else { 0.0 }).round();
            (Align::Center, start + box_width / 2.0)
        }
    };
    let block_top = match style.get("verticalAlign").unwrap_or("middle") {
        "top" => (rect.y + top + BASE_TOP).round(),
        "bottom" => (rect.bottom() - bottom - BASE_BOTTOM).round() + 1.0 - layout.height,
        _ => (rect.center().y + (top - bottom) / 2.0).round() + 0.5 - layout.height / 2.0,
    };

    Plain {
        path: fonts.outline(&layout, anchor_x, block_top, align),
        bounds: measured_box(&layout, anchor_x, block_top, align),
        background: None,
    }
}

fn plain_edge(
    fonts: &Fonts,
    text: &Prepared,
    route: &[Point],
    geometry: &Geometry,
    style: &Style,
) -> Plain {
    let layout = fonts.layout(&text.text, &text.style, None);
    let look = Look { style, edge: true };
    let at = crate::edge::label_anchor(route, geometry, style);
    // The label box of an edge is a point; the alignment says which side of it
    // the text is on, moved by the spacing (mxText.getSpacing).
    let (dx, dy) = Spacing::of(&look).offset(look.halign(), look.valign(), false);
    let (x, y) = (at.x + dx, at.y + dy);
    let (align, left) = match look.halign() {
        HAlign::Left => (Align::Left, x),
        HAlign::Right => (Align::Right, x - layout.width),
        HAlign::Center => (Align::Center, x - layout.width / 2.0),
    };
    // mxSvgCanvas2D.plainText: the baseline of the first line sits one pixel above
    // the font size below the anchor, moved up by half or all of the text height.
    let size = text.style.size;
    let extra_lines = layout.lines.len().saturating_sub(1) as f64;
    let text_height = size + extra_lines * (size * 1.2).round();
    let baseline = y + size
        - 1.0
        - match look.valign() {
            VAlign::Top => 0.0,
            VAlign::Bottom => text_height + 1.0,
            VAlign::Middle => text_height / 2.0,
        };
    let top = baseline - layout.baseline;
    // The background covers the box of the text element, widened by a pixel on
    // each side and snapped to whole pixels (getTextBackgroundBounds).
    let background = look
        .color("labelBackgroundColor", Some(Color::WHITE))
        .map(|c| {
            let box_top = baseline - layout.ascent;
            let box_height = layout.ascent + layout.descent + extra_lines * layout.line_height;
            (
                Rect::new(
                    (left - 1.0).floor(),
                    box_top.floor(),
                    (layout.width + 2.0).ceil(),
                    box_height.ceil(),
                ),
                c,
            )
        });
    Plain {
        path: fonts.outline(&layout, x, top, align),
        bounds: measured_box(&layout, x, top, align),
        background,
    }
}

/// The box a browser reports for the laid-out text: sizes rounded to whole pixels.
fn measured_box(layout: &diagrove_text::Layout, anchor_x: f64, top: f64, align: Align) -> Rect {
    let width = layout.width.round();
    let height = layout.height.round();
    let x = match align {
        Align::Left => anchor_x,
        Align::Center => anchor_x - width / 2.0,
        Align::Right => anchor_x - width,
    };
    Rect::new(x, top, width, height)
}

/// Label-related defaults of draw.io's named styles (`styles/default.xml`). Tokens
/// apply in order, explicit keys win over all of them.
fn named_default(style: &Style, key: &str) -> Option<&'static str> {
    let mut found = None;
    for token in style.tokens() {
        let table: &[(&str, &str)] = match token {
            "text" => &[("align", "left"), ("verticalAlign", "top")],
            "edgeLabel" => &[
                ("align", "left"),
                ("verticalAlign", "top"),
                ("labelBackgroundColor", "default"),
                ("fontSize", "11"),
            ],
            "label" => &[
                ("fontStyle", "1"),
                ("align", "left"),
                ("verticalAlign", "middle"),
                ("spacing", "2"),
                ("spacingLeft", "52"),
            ],
            "icon" => &[
                ("fontStyle", "0"),
                ("align", "center"),
                ("verticalAlign", "top"),
                ("verticalLabelPosition", "bottom"),
                ("labelBackgroundColor", "default"),
                ("spacing", "0"),
                ("spacingLeft", "0"),
                ("spacingTop", "6"),
            ],
            "swimlane" => &[("fontSize", "12"), ("fontStyle", "1"), ("startSize", "23")],
            "group" => &[("verticalAlign", "top")],
            "line" => &[
                ("labelBackgroundColor", "default"),
                ("verticalAlign", "top"),
                ("spacingTop", "8"),
            ],
            "image" => &[
                ("labelBackgroundColor", "default"),
                ("verticalAlign", "top"),
                ("verticalLabelPosition", "bottom"),
            ],
            _ => &[],
        };
        if let Some((_, v)) = table.iter().find(|(k, _)| *k == key) {
            found = Some(*v);
        }
    }
    found
}

/// Style access with the named-style and vertex or edge defaults applied.
struct Look<'a> {
    style: &'a Style,
    edge: bool,
}

impl<'a> Look<'a> {
    fn get(&self, key: &str) -> Option<&'a str> {
        self.style
            .get(key)
            .or_else(|| named_default(self.style, key))
            .or(match (self.edge, key) {
                (true, "labelBackgroundColor") => Some("default"),
                _ => None,
            })
    }

    fn num(&self, key: &str, default: f64) -> f64 {
        self.get(key)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }

    fn halign(&self) -> HAlign {
        match self.get("align") {
            Some("left") => HAlign::Left,
            Some("right") => HAlign::Right,
            _ => HAlign::Center,
        }
    }

    fn valign(&self) -> VAlign {
        match self.get("verticalAlign") {
            Some("top") => VAlign::Top,
            Some("bottom") => VAlign::Bottom,
            _ => VAlign::Middle,
        }
    }

    fn color(&self, key: &str, default: Option<Color>) -> Option<Color> {
        match self.get(key).map(ColorValue::parse) {
            None | Some(ColorValue::None) => None,
            Some(ColorValue::Color(c)) => Some(c),
            Some(ColorValue::Default | ColorValue::Unknown) => default,
        }
    }
}

fn rgba(c: Color) -> Rgba {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// draw.io's alignment point: the fraction of the label's size by which it is
/// shifted from its anchor (mxUtils.getAlignmentAsPoint).
fn margin(align: HAlign, valign: VAlign) -> (f64, f64) {
    (
        match align {
            HAlign::Left => 0.0,
            HAlign::Center => -0.5,
            HAlign::Right => -1.0,
        },
        match valign {
            VAlign::Top => 0.0,
            VAlign::Middle => -0.5,
            VAlign::Bottom => -1.0,
        },
    )
}

struct Spacing {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl Spacing {
    fn of(look: &Look) -> Spacing {
        let base = look.num("spacing", 2.0);
        Spacing {
            left: look.num("spacingLeft", 0.0) + base,
            right: look.num("spacingRight", 0.0) + base,
            top: look.num("spacingTop", 0.0) + base,
            bottom: look.num("spacingBottom", 0.0) + base,
        }
    }

    /// mxText.getSpacing. The base spacing above and below is what Graph.js sets
    /// (mxText.baseSpacingTop = 5, baseSpacingBottom = 1).
    fn offset(&self, align: HAlign, valign: VAlign, no_base: bool) -> (f64, f64) {
        let (base_top, base_bottom) = if no_base { (0.0, 0.0) } else { (5.0, 1.0) };
        (
            match align {
                HAlign::Center => (self.left - self.right) / 2.0,
                HAlign::Right => -self.right,
                HAlign::Left => self.left,
            },
            match valign {
                VAlign::Middle => (self.top - self.bottom) / 2.0,
                VAlign::Bottom => -self.bottom - base_bottom,
                VAlign::Top => self.top + base_top,
            },
        )
    }
}

/// Where a label goes: draw.io's label bounds (`x`, `y` is the anchor the
/// alignment refers to) and the rotation about that anchor.
struct Placement {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    theta: f64,
    /// The bounding box is the label bounds, not the measured text.
    fixed_box: bool,
}

fn rich_vertex(builder: &mut Builder, element: &Element, rect: Rect) -> Option<Outcome> {
    let style = &element.style;
    let look = Look { style, edge: false };
    let (align, valign) = (look.halign(), look.valign());
    let (mx, my) = margin(align, valign);
    let spacing = Spacing::of(&look);
    let overflow = look.get("overflow").unwrap_or("visible");
    let hpos = look.get("labelPosition").unwrap_or("center");
    let vpos = look.get("verticalLabelPosition").unwrap_or("middle");
    let label_width = style.f64("labelWidth");
    let inverted = style.get("horizontal").is_some_and(|v| v.trim() != "1");

    // mxGraphView.updateVertexLabelOffset.
    let (mut ox, mut oy) = (0.0, 0.0);
    match hpos {
        "left" => ox -= label_width.unwrap_or(rect.width),
        "right" => ox += rect.width,
        "center" => {
            if let Some(lw) = label_width {
                ox -= (lw - rect.width) * -mx;
            }
        }
        _ => {}
    }
    match vpos {
        "top" => oy -= rect.height,
        "bottom" => oy += rect.height,
        _ => {}
    }

    // mxCellRenderer.getLabelBounds.
    if inverted {
        std::mem::swap(&mut ox, &mut oy);
    }
    let (mut x, mut y) = (ox + rect.x, oy + rect.y);
    let (mut w, mut h) = (rect.width.max(1.0), rect.height.max(1.0));
    if inverted {
        let t = (rect.width - rect.height) / 2.0;
        x += t;
        y -= t;
        std::mem::swap(&mut w, &mut h);
    }
    if hpos == "center" && vpos == "middle" {
        // mxSwimlane.getLabelBounds: the label sits in the title area.
        let swimlane = match style.get("shape") {
            Some(shape) => shape == "swimlane",
            None => style.has_token("swimlane"),
        };
        if swimlane {
            let start = look.num("startSize", 40.0).max(0.0);
            if start > 0.0 {
                h = h.min(start);
            }
        }
    }
    if let Some(lw) = label_width {
        w = lw;
    }

    // mxCellRenderer.rotateLabelBounds.
    y -= my * h;
    x -= mx * w;
    let block_spacing = style.get("blockSpacing") == Some("1");
    if !(overflow == "fill" || overflow == "width" || (overflow == "block" && !block_spacing)) {
        let (dx, dy) = spacing.offset(align, valign, block_spacing);
        x += dx;
        y += dy;
        if hpos == "center" && label_width.is_none() {
            w = (w - spacing.left - spacing.right).max(0.0);
        }
        if vpos == "middle" {
            h = (h - spacing.top - spacing.bottom).max(0.0);
        }
    }
    let theta = style.f64_or("rotation", 0.0) + if inverted { -90.0 } else { 0.0 };
    if theta != 0.0 {
        let p = Point::new(x, y).rotate_around(theta, rect.center());
        x = p.x;
        y = p.y;
    }
    let clipped = overflow == "hidden";
    let place = Placement {
        x,
        y,
        width: w,
        height: h,
        theta,
        fixed_box: overflow == "fill" || (clipped && hpos == "center" && vpos == "middle"),
    };
    rich_label(builder, element, &look, &place)
}

fn rich_edge(
    builder: &mut Builder,
    element: &Element,
    route: &[Point],
    geometry: &Geometry,
) -> Option<Outcome> {
    let look = Look {
        style: &element.style,
        edge: true,
    };
    let at = crate::edge::label_anchor(route, geometry, look.style);
    let (dx, dy) = Spacing::of(&look).offset(look.halign(), look.valign(), false);
    let place = Placement {
        x: at.x + dx,
        y: at.y + dy,
        width: geometry.width.max(0.0),
        height: geometry.height.max(0.0),
        theta: 0.0,
        fixed_box: false,
    };
    rich_label(builder, element, &look, &place)
}

/// Lays out an HTML label in the boxes mxSvgCanvas2D.createCss and
/// updateTextNodes generate for it, and places it.
fn rich_label(
    builder: &mut Builder,
    element: &Element,
    look: &Look,
    place: &Placement,
) -> Option<Outcome> {
    let (align, valign) = (look.halign(), look.valign());
    let (mx, my) = margin(align, valign);
    let overflow = look.get("overflow").unwrap_or("visible");
    let clip = overflow == "hidden";
    let wrap = look.get("whiteSpace") == Some("wrap");
    // The canvas adds two pixels of slack to the width (foreignObjectPadding).
    let w = place.width + 2.0;
    let h = place.height;

    let (mut flex_width, mut flex_height) = (1.0, 1.0);
    let (mut dx, mut dy) = (mx * w, my * h);
    let (mut item_width, mut item_height, mut item_max_height) = (None, None, None);
    let (mut fill_width, mut fill_height) = (false, false);
    // Whether the middle box has `overflow: hidden`.
    let mut hidden = true;
    if clip {
        flex_width = w.round();
        item_max_height = Some(h.round());
        dy = 0.0;
    } else if overflow == "fill" {
        flex_width = w.round();
        flex_height = h.round();
        fill_width = true;
        fill_height = true;
        item_width = Some((w - 2.0).round());
        item_height = Some(h.round());
    } else if overflow == "width" {
        flex_width = (w - 2.0).round();
        fill_width = true;
        item_width = Some(flex_width);
        dy = 0.0;
        if h > 0.0 {
            item_max_height = Some(h.round());
        }
    } else if overflow == "block" {
        flex_width = (w - 2.0).round();
        fill_width = true;
        hidden = false;
        dy = 0.0;
        item_width = Some(flex_width);
        if valign == VAlign::Middle && look.get("blockOverflow") != Some("both") {
            item_max_height = Some(h.round());
        }
    } else {
        hidden = false;
        dy = 0.0;
    }

    let opacity = (look.num("textOpacity", 100.0) / 100.0).clamp(0.0, 1.0);
    let background = look.color("labelBackgroundColor", Some(Color::WHITE));
    let border_width = Some(look.num("labelBorderWidth", 1.0))
        .filter(|v| *v >= 0.0)
        .unwrap_or(1.0);
    let border = look
        .color("labelBorderColor", Some(Color::BLACK))
        .filter(|_| border_width > 0.0);
    let padding = (background.is_some() || border.is_some())
        .then(|| look.get("labelPadding"))
        .flatten()
        .and_then(css_spacing);
    let on_block = !hidden || clip;
    let frame = LabelFrame {
        background: background.map(rgba),
        border: border.map(|c| (rgba(c), border_width)),
        padding,
        on_item: !on_block,
        grow_around_text: on_block,
    };

    let wraps = wrap && w > 0.0;
    if wraps {
        flex_width = w.round();
        if hidden && overflow != "fill" {
            dy = 0.0;
        }
    } else if !hidden && overflow != "block" {
        dx = 0.0;
    }

    let bits = look.num("fontStyle", 0.0) as u32;
    let color = look
        .color("fontColor", Some(Color::BLACK))
        .unwrap_or(Color::BLACK);
    let family = look.get("fontFamily").unwrap_or("Helvetica");
    let font = LabelFont {
        family,
        size: look
            .num("fontSize", if look.edge { 11.0 } else { 12.0 })
            .max(1.0),
        bold: bits & 1 != 0,
        italic: bits & 2 != 0,
        underline: bits & 4 != 0,
        strike: bits & 8 != 0,
        color: rgba(color),
    };
    let label_box = LabelBox {
        flex_width,
        flex_height,
        justify: align,
        align_items: valign,
        item_width,
        item_height,
        item_max_height,
        clip: hidden,
        text_align: align,
        fill_width,
        fill_height,
        wrap: wraps,
        upright: place.theta.rem_euclid(90.0) == 0.0,
        frame,
    };
    let label = rich::layout_label(builder.fonts?, &element.label, &font, &label_box);
    for note in &label.notes {
        builder.note(element, note.clone());
    }

    // The flex container starts on a whole pixel; the rotation is about the
    // unrounded anchor.
    let origin = Point::new((place.x + dx).round(), (place.y + dy).round());
    let anchor = Point::new(place.x, place.y);
    let mut transform = Affine::translate(origin.x, origin.y);
    if place.theta != 0.0 {
        transform = transform.then(&Affine::rotate_around(place.theta, anchor));
    }
    let pieces = label
        .ops
        .into_iter()
        .map(|op| {
            let c = Color {
                r: op.color.r,
                g: op.color.g,
                b: op.color.b,
                a: op.color.a,
            };
            let c = if opacity < 1.0 {
                c.with_opacity(f64::from(c.a) / 255.0 * opacity)
            } else {
                c
            };
            (op.path.transformed(&transform), c)
        })
        .collect();

    // mxText.updateBoundingBox: the middle box's offset size (whole pixels) at the
    // anchor, shifted by the alignment.
    let (bw, bh) = if place.fixed_box {
        (place.width, place.height)
    } else {
        let measured = label.item.width.round();
        (
            if overflow == "width" {
                place.width
            } else {
                measured
            },
            label.item.height.round(),
        )
    };
    let bounds = Rect::new(place.x + mx * bw, place.y + my * bh, bw, bh)
        .rotated_bounds_around(place.theta, anchor);
    Some(Outcome { pieces, bounds })
}

/// mxUtils.parseCssSpacing: one to four numbers as top, right, bottom, left.
fn css_spacing(value: &str) -> Option<[f64; 4]> {
    let values: Vec<f64> = value
        .split_whitespace()
        .take(4)
        .map(|t| {
            t.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map_or(0.0, |v| v.max(0.0))
        })
        .collect();
    let top = *values.first()?;
    let right = values.get(1).copied().unwrap_or(top);
    let bottom = values.get(2).copied().unwrap_or(top);
    let left = values.get(3).copied().unwrap_or(right);
    [top, right, bottom, left]
        .iter()
        .any(|v| *v > 0.0)
        .then_some([top, right, bottom, left])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_label_anchor_follows_the_route() {
        let route = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
        ];
        let at = |x: f64, y: f64| {
            let g = Geometry {
                x,
                y,
                relative: true,
                ..Geometry::default()
            };
            crate::edge::label_anchor(&route, &g, &Style::parse(""))
        };
        assert_eq!(at(0.0, 0.0), Point::new(10.0, 0.0));
        assert_eq!(at(-0.5, 0.0), Point::new(5.0, 0.0));
        assert_eq!(at(1.0, 0.0), Point::new(10.0, 10.0));
        assert_eq!(at(-0.5, 4.0), Point::new(5.0, -4.0));
    }
}
