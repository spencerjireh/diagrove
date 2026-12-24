// The keyword colours and the direction transform follow jgraph/drawio
// src/main/webapp/mxgraph/src/view/mxCellRenderer.js (resolveColor),
// mxgraph/src/shape/mxShape.js (paint, getShapeRotation, isPaintBoundsInverted),
// mxImageShape.js and mxgraph/src/util/mxSvgCanvas2D.js (image) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: reimplemented in Rust for Diagrove.

//! How a vertex is painted beyond its outline: the style it effectively has, the
//! turn its `direction` gives it, the colours of its parts, its image and the
//! perimeter edges meet it at.

use std::borrow::Cow;
use std::sync::Arc;

use diagrove_geom::{Affine, Path, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_routing::{perimeter, Perimeter};
use diagrove_shapes::{FillColor, ImageBox, Part, ShapeKind};
use diagrove_style::{Color, ColorValue, Style};

use crate::{Builder, ImageItem, Item, Paint, Stroke};

/// The style a vertex effectively has: the defaults of its named styles written
/// out, and `inherit` colours replaced by the parent's.
pub(crate) fn resolved_style<'e>(page: &Page, element: &'e Element) -> Cow<'e, Style> {
    let mut style = diagrove_shapes::resolve_named(&element.style);
    for key in ["fillColor", "strokeColor"] {
        if style.get(key).map(str::trim) == Some("inherit") {
            let value = inherited(page, element, key, 0);
            style.to_mut().set(key, &value);
        }
    }
    style
}

/// The colour `key` of the parent of `element`, following `inherit` upwards. A
/// parent that does not set the key has the default colour.
fn inherited(page: &Page, element: &Element, key: &str, depth: usize) -> String {
    let parent = element
        .parent
        .as_deref()
        .and_then(|id| page.get(id))
        .filter(|p| p.kind == ElementKind::Shape);
    let Some(parent) = parent else {
        return "none".to_owned();
    };
    let style = diagrove_shapes::resolve_named(&parent.style);
    match style.get(key).map(str::trim) {
        Some("inherit") if depth < 64 => inherited(page, parent, key, depth + 1),
        Some("inherit") => "none".to_owned(),
        Some(value) => value.to_owned(),
        None => "default".to_owned(),
    }
}

/// `element` with [`resolved_style`]; borrowed when the style needs no change.
pub(crate) fn resolved<'e>(page: &Page, element: &'e Element) -> Cow<'e, Element> {
    match resolved_style(page, element) {
        Cow::Borrowed(_) => Cow::Borrowed(element),
        Cow::Owned(style) => {
            let mut copy = element.clone();
            copy.style = style;
            Cow::Owned(copy)
        }
    }
}

/// The bounds a shape is painted in and the turn added to its rotation, for its
/// `direction`: a shape facing north or south is painted in bounds with the width
/// and height exchanged around the same centre, then turned.
pub(crate) fn directed(style: &Style, rect: Rect) -> (Rect, f64) {
    let turn = match style.get("direction") {
        Some("north") => 270.0,
        Some("west") => 180.0,
        Some("south") => 90.0,
        _ => 0.0,
    };
    if turn == 90.0 || turn == 270.0 {
        let t = (rect.width - rect.height) / 2.0;
        (
            Rect::new(rect.x + t, rect.y - t, rect.height, rect.width),
            turn,
        )
    } else {
        (rect, turn)
    }
}

/// The dash lengths of a part that is dashed whatever the cell's `dashed` says.
fn dash_pattern(style: &Style, width: f64) -> Vec<f64> {
    let factor = if style.flag("fixDash", false) {
        1.0
    } else {
        width.max(1.0)
    };
    let pattern: Vec<f64> = style
        .get("dashPattern")
        .unwrap_or("3 3")
        .split_whitespace()
        .filter_map(|v| v.parse::<f64>().ok())
        .map(|v| v * factor)
        .collect();
    if pattern.is_empty() || pattern.iter().all(|v| *v <= 0.0) {
        Vec::new()
    } else {
        pattern
    }
}

/// The fill and stroke one part of a shape is painted with.
pub(crate) fn part_paint(
    part: &Part,
    paint: &Paint,
    style: &Style,
) -> (Option<Color>, Option<Stroke>) {
    let opacity = style.f64_or("opacity", 100.0) / 100.0;
    let fill = if !part.fill {
        None
    } else {
        match part.fill_color {
            None => paint.fill,
            Some(FillColor::None) => None,
            Some(FillColor::Stroke) => paint.stroke.as_ref().map(|s| s.color),
            Some(FillColor::Color(c)) => Some(Color {
                a: (f64::from(c.a) * opacity * style.f64_or("fillOpacity", 100.0) / 100.0)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                ..c
            }),
        }
    };
    let stroke = if !part.stroke {
        None
    } else {
        let width = style.f64_or("strokeWidth", 1.0).max(0.0);
        let base = match part.stroke_color {
            None => paint.stroke.clone(),
            Some(c) => Some(Stroke {
                color: c.with_opacity(opacity * style.f64_or("strokeOpacity", 100.0) / 100.0),
                width,
                dash: paint
                    .stroke
                    .as_ref()
                    .map(|s| s.dash.clone())
                    .unwrap_or_default(),
            }),
        };
        base.map(|mut s| {
            match part.dashed {
                Some(true) if s.dash.is_empty() => s.dash = dash_pattern(style, s.width),
                Some(false) => s.dash = Vec::new(),
                _ => {}
            }
            s
        })
    };
    (fill, stroke)
}

/// Adds the cell's image in `slot`, or a placeholder and a note when the image
/// cannot be shown.
pub(crate) fn push_image(
    builder: &mut Builder,
    element: &Element,
    slot: ImageBox,
    transform: &Affine,
) {
    let style = &element.style;
    let Some(uri) = style.get("image") else {
        return;
    };
    if style.get("clipPath").is_some() {
        builder.note(element, "image clip paths are not applied yet");
    }
    let image = match builder.images.get(uri) {
        Some(cached) => cached.clone(),
        None => {
            let decoded = diagrove_image::decode(uri);
            builder.images.insert(uri.to_owned(), decoded.clone());
            decoded
        }
    };
    match image {
        Ok(image) => {
            let opacity = (style.f64_or("opacity", 100.0) / 100.0
                * style.f64_or("fillOpacity", 100.0)
                / 100.0)
                .clamp(0.0, 1.0);
            let before = builder.scene.items.len();
            builder.scene.images.push(ImageItem {
                image,
                rect: slot.rect,
                aspect: slot.aspect,
                opacity,
                transform: *transform,
                before,
                element: element.id.clone(),
                uri: Arc::from(uri),
            });
        }
        Err(error) => {
            let message = match &error {
                diagrove_image::Error::NotEmbedded => {
                    "image is a remote address, which is not fetched; drew a placeholder".to_owned()
                }
                other => format!("{other}; drew a placeholder"),
            };
            builder.note(element, message);
            let mut path = Path::rect(slot.rect);
            path.move_to(slot.rect.x, slot.rect.y);
            path.line_to(slot.rect.right(), slot.rect.bottom());
            path.move_to(slot.rect.right(), slot.rect.y);
            path.line_to(slot.rect.x, slot.rect.bottom());
            builder.scene.items.push(Item {
                path: path.transformed(transform),
                fill: None,
                stroke: Some(Stroke {
                    color: Color::rgb(0x99, 0x99, 0x99),
                    width: 1.0,
                    dash: vec![4.0, 4.0],
                }),
                element: element.id.clone(),
            });
        }
    }
}

/// The bounds the label of a vertex is laid out in: the cell's bounds, reduced
/// for shapes that keep part of them free of text. Applies to labels inside an
/// unrotated shape; the swimlane family is handled where the label is placed.
pub(crate) fn label_rect(kind: &ShapeKind, rect: Rect, style: &Style) -> Rect {
    let inside = style.get("labelPosition").is_none_or(|v| v == "center")
        && style
            .get("verticalLabelPosition")
            .is_none_or(|v| v == "middle");
    let horizontal = style.get("horizontal").is_none_or(|v| v.trim() == "1");
    if !inside || !horizontal || style.f64_or("rotation", 0.0) != 0.0 || kind.is_swimlane() {
        return rect;
    }
    let bounds = diagrove_shapes::label_bounds(kind, rect, style);
    if bounds.width.is_finite() && bounds.height.is_finite() {
        bounds
    } else {
        rect
    }
}

/// The perimeter of a vertex with the (resolved) `style`, or `None` for
/// `perimeter=none`. Notes perimeters that are not implemented.
pub(crate) fn perimeter_of(
    builder: &mut Builder,
    edge: &Element,
    style: &Style,
) -> Option<Perimeter> {
    let name = style.get("perimeter").unwrap_or("rectanglePerimeter");
    if name == "none" {
        return None;
    }
    let params = perimeter::Params::from_lookup(|key| style.get(key));
    Some(Perimeter::from_style_with(name, params).unwrap_or_else(|| {
        builder.note(
            edge,
            format!("perimeter {name:?} is not implemented; used the rectangle perimeter"),
        );
        Perimeter::Rectangle
    }))
}

/// True when `value` is a colour that paints something.
pub(crate) fn paints_color(value: Option<ColorValue>) -> bool {
    matches!(value, Some(ColorValue::Color(_)))
}

/// The extra room draw.io's bounding box has around a vertex with the block
/// arrow edge shape, which paints nothing on a vertex
/// (mxArrowConnector.augmentBoundingBox).
pub(crate) fn edge_shape_reach(style: &Style, stroke_width: f64) -> f64 {
    if style.get("shape") != Some("flexArrow") {
        return 0.0;
    }
    let marker = |key: &str| style.get(key).is_some_and(|v| v != "none");
    let mut width = style.f64_or("width", 10.0);
    if marker("startArrow") {
        width = width.max(style.f64_or("width", 10.0) + style.f64_or("startWidth", 20.0));
    }
    if marker("endArrow") {
        width = width.max(style.f64_or("width", 10.0) + style.f64_or("endWidth", 20.0));
    }
    if width.is_finite() {
        (width / 2.0 + stroke_width).max(0.0)
    } else {
        0.0
    }
}

/// mxUtils.getBoundingBox with the operations in draw.io's order: the bounding
/// box of `rect` turned by `degrees` about its centre. A quarter turn leaves
/// rounding errors of a few units in the last place, and draw.io rounds its
/// export size up from them, so the order matters.
pub(crate) fn turned_bounds(rect: Rect, degrees: f64) -> Rect {
    if degrees == 0.0 {
        return rect;
    }
    let rad = std::f64::consts::PI * degrees / 180.0;
    let (cos, sin) = (rad.cos(), rad.sin());
    let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let turn = |px: f64, py: f64| {
        let (x, y) = (px - cx, py - cy);
        let x1 = x * cos - y * sin;
        let y1 = y * cos + x * sin;
        (x1 + cx, y1 + cy)
    };
    let p1 = turn(rect.x, rect.y);
    let p2 = turn(rect.x + rect.width, rect.y);
    let p3 = turn(rect.x + rect.width, rect.y + rect.height);
    let p4 = turn(rect.x, rect.y + rect.height);
    // mxRectangle.add, starting from the empty rectangle at the first point.
    let (mut x, mut y, mut w, mut h) = (p1.0, p1.1, 0.0_f64, 0.0_f64);
    for (px, py) in [p2, p3, p4] {
        let min_x = x.min(px);
        let min_y = y.min(py);
        let max_x = (x + w).max(px);
        let max_y = (y + h).max(py);
        x = min_x;
        y = min_y;
        w = max_x - min_x;
        h = max_y - min_y;
    }
    Rect::new(x, y, w, h)
}
