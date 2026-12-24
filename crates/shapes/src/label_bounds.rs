// Label bounds and margins ported from jgraph/drawio
// src/main/webapp/mxgraph/src/shape/mxShape.js (getLabelBounds),
// mxDoubleEllipse.js, mxgraph/src/util/mxUtils.js (getDirectedBounds) and
// src/main/webapp/js/grapheditor/Shapes.js (getLabelMargins and getLabelBounds of
// the shapes) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The area of a shape its label is laid out in, for shapes that reserve part of
//! their bounds (a callout's pointer, a cube's faces, a lifeline's head).

use diagrove_geom::Rect;
use diagrove_style::Style;

use crate::{flowchart, limit, num, uml, ShapeKind};

/// Margins as upstream's `mxRectangle(left, top, right, bottom)`.
type Margins = (f64, f64, f64, f64);

/// The bounds a horizontal label of the shape is laid out in. Swimlanes, tables
/// and table rows are not handled here: their title area is the label's.
pub fn label_bounds(kind: &ShapeKind, rect: Rect, style: &Style) -> Rect {
    let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
    let (w, h) = (rect.width, rect.height);
    let bounded = style
        .get("boundedLbl")
        .is_some_and(|v| !matches!(v.trim(), "0" | "false" | ""));
    let inset = |margin: f64| {
        Rect::new(
            rect.x + margin,
            rect.y + margin,
            w - 2.0 * margin,
            h - 2.0 * margin,
        )
    };
    let horizontal_shape = !matches!(style.get("direction"), Some("north" | "south"));

    let margins: Option<Margins> = match kind {
        ShapeKind::Cube if bounded => {
            let s = num(style, "size", 20.0);
            Some((s, s, 0.0, 0.0))
        }
        ShapeKind::Callout => Some((0.0, 0.0, 0.0, num(style, "size", 30.0))),
        ShapeKind::Document if bounded => Some((0.0, 0.0, 0.0, num(style, "size", 0.3) * h)),
        ShapeKind::ManualInput if bounded => Some((0.0, num(style, "size", 30.0), 0.0, 0.0)),
        ShapeKind::DataStore => Some((
            0.0,
            2.5 * (h / 2.0).min((h / 8.0).round() + sw - 1.0),
            0.0,
            0.0,
        )),
        ShapeKind::Note if bounded && style.get("shape") == Some("note2") => {
            let size = num(style, "size", 15.0);
            Some((0.0, h.min(size), 0.0, size.max(0.0)))
        }
        ShapeKind::Cylinder if bounded => {
            let mut size = num(style, "size", 15.0);
            if !style.flag("lid", true) {
                size /= 2.0;
            }
            Some((0.0, h.min(size * 2.0), 0.0, (size * 0.3).max(0.0)))
        }
        ShapeKind::Folder if bounded => {
            let size_y = num(style, "tabHeight", 15.0);
            if style.flag("labelInHeader", false) {
                let size_x = num(style, "tabWidth", 15.0);
                let mut arc = num(style, "arcSize", 0.1);
                if !style.flag("absoluteArcSize", false) {
                    arc *= w.min(h);
                }
                arc = arc.min(w * 0.5).min((h - size_y) * 0.5);
                if !style.flag("rounded", false) {
                    arc = 0.0;
                }
                if style.get("tabPosition") == Some("left") {
                    Some((arc, 0.0, w.min(w - size_x), h.min(h - size_y)))
                } else {
                    Some((w.min(w - size_x), 0.0, arc, h.min(h - size_y)))
                }
            } else {
                Some((0.0, h.min(size_y), 0.0, 0.0))
            }
        }
        ShapeKind::UmlFrame => Some((
            0.0,
            0.0,
            w - num(style, "width", 60.0),
            h - num(style, "height", 30.0),
        )),
        ShapeKind::UmlBoundary => Some((w / 6.0, 0.0, 0.0, 0.0)),

        ShapeKind::Tape if bounded => {
            let size = num(style, "size", 0.4);
            return if horizontal_shape {
                let dy = h * size;
                Rect::new(rect.x, rect.y + dy, w, h - 2.0 * dy)
            } else {
                let dx = w * size;
                Rect::new(rect.x + dx, rect.y, w - 2.0 * dx, h)
            };
        }
        ShapeKind::Process if horizontal_shape => {
            // Upstream leaves the rounding to the inner lines here: the inset of a
            // fixed size is not raised to the corner radius.
            let fixed = style
                .get("fixedSize")
                .is_some_and(|v| !matches!(v.trim(), "0" | "false" | ""));
            let inset = if fixed {
                limit(num(style, "size", 0.1), w)
            } else {
                flowchart::process_inset(style, w, h)
            };
            return Rect::new(rect.x + inset.round(), rect.y, w - (2.0 * inset).round(), h);
        }
        ShapeKind::DoubleEllipse => {
            return inset(flowchart::double_ellipse_margin(style, w, h, sw));
        }
        ShapeKind::Ext if style.flag("double", false) => {
            return inset((sw + 1.0).max(2.0) + num(style, "margin", 0.0));
        }
        ShapeKind::UmlControl => {
            return Rect::new(rect.x, rect.y + h / 8.0, w, h * 7.0 / 8.0);
        }
        ShapeKind::UmlLifeline => {
            return Rect::new(rect.x, rect.y, w, uml::lifeline_head(style, h));
        }
        _ => None,
    };
    match margins {
        Some(m) => directed_bounds(rect, m, style),
        None => rect,
    }
}

/// mxUtils.getDirectedBounds: `rect` reduced by the margins, which are turned and
/// mirrored with the shape's `direction`, `flipH` and `flipV`.
fn directed_bounds(rect: Rect, m: Margins, style: &Style) -> Rect {
    let flip_h = style.flag("flipH", false);
    let flip_v = style.flag("flipV", false);
    let d = style.get("direction").unwrap_or("east");
    let vertical = d == "south" || d == "north";
    let fit = |v: f64, max: f64| limit(v, max).round();
    let (mut x, mut y, mut width, mut height) = (
        fit(m.0, rect.width),
        fit(m.1, rect.height),
        fit(m.2, rect.width),
        fit(m.3, rect.height),
    );
    if (flip_v && vertical) || (flip_h && !vertical) {
        std::mem::swap(&mut x, &mut width);
    }
    if (flip_h && vertical) || (flip_v && !vertical) {
        std::mem::swap(&mut y, &mut height);
    }
    let (x2, y2, w2, h2) = match d {
        "south" => (height, x, y, width),
        "west" => (width, height, x, y),
        "north" => (y, width, height, x),
        _ => (x, y, width, height),
    };
    Rect::new(
        rect.x + x2,
        rect.y + y2,
        rect.width - w2 - x2,
        rect.height - h2 - y2,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(10.0, 20.0, 120.0, 80.0);

    fn bounds(s: &str) -> Rect {
        let style = Style::parse(s);
        label_bounds(&ShapeKind::from_style(&style), R, &style)
    }

    #[test]
    fn margins_follow_the_shape() {
        assert_eq!(bounds("rounded=0;"), R);
        // A callout keeps its label out of the pointer (size 30).
        assert_eq!(bounds("shape=callout;"), Rect::new(10.0, 20.0, 120.0, 50.0));
        assert_eq!(
            bounds("shape=cube;boundedLbl=1;size=10;"),
            Rect::new(20.0, 30.0, 110.0, 70.0)
        );
        assert_eq!(bounds("shape=cube;size=10;"), R);
        // The lifeline's label is in its head.
        assert_eq!(
            bounds("shape=umlLifeline;"),
            Rect::new(10.0, 20.0, 120.0, 40.0)
        );
        // Process: 10% of the width on both sides.
        assert_eq!(bounds("shape=process;"), Rect::new(22.0, 20.0, 96.0, 80.0));
    }

    #[test]
    fn margins_turn_with_the_direction() {
        // The pointer of a callout pointing west is on the left.
        assert_eq!(
            bounds("shape=callout;direction=south;"),
            Rect::new(40.0, 20.0, 90.0, 80.0)
        );
        assert_eq!(
            bounds("shape=callout;flipV=1;"),
            Rect::new(10.0, 50.0, 120.0, 50.0)
        );
    }

    #[test]
    fn hostile_values_do_not_panic() {
        for s in [
            "shape=callout;size=1e308;",
            "shape=cube;boundedLbl=1;size=-5;",
            "shape=process;size=NaN;",
            "shape=umlFrame;width=-1e308;",
        ] {
            let style = Style::parse(s);
            for r in [
                Rect::new(0.0, 0.0, -1.0, f64::NAN),
                Rect::new(0.0, 0.0, f64::INFINITY, 0.0),
            ] {
                let _ = label_bounds(&ShapeKind::from_style(&style), r, &style);
            }
        }
    }
}
