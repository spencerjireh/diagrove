// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxRectangleShape.js, mxRhombus.js, mxTriangle.js) and
// src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The cylinder (`shape=cylinder3`).

use diagrove_geom::{Path, Point, Rect, KAPPA};
use diagrove_style::Style;

use crate::{limit, Part};

pub(crate) fn cylinder3(r: Rect, style: &Style) -> Vec<Part> {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let size = limit(style.f64_or("size", 15.0), h * 0.5);
    if size == 0.0 {
        return vec![Part {
            path: Path::rect(r),
            fill: true,
            stroke: true,
        }];
    }
    let at = |px: f64, py: f64| Point::new(x + px, y + py);
    let (hw, kx, ky) = (w / 2.0, w / 2.0 * KAPPA, size * KAPPA);

    let mut body = Path::new();
    body.move_to(x, y + size);
    body.cubic_to(at(0.0, size - ky), at(hw - kx, 0.0), at(hw, 0.0));
    body.cubic_to(at(hw + kx, 0.0), at(w, size - ky), at(w, size));
    body.line_to(x + w, y + h - size);
    body.cubic_to(at(w, h - size + ky), at(hw + kx, h), at(hw, h));
    body.cubic_to(at(hw - kx, h), at(0.0, h - size + ky), at(0.0, h - size));
    body.close();

    let mut lid = Path::new();
    lid.move_to(x + w, y + size);
    lid.cubic_to(
        at(w, size + ky),
        at(hw + kx, 2.0 * size),
        at(hw, 2.0 * size),
    );
    lid.cubic_to(at(hw - kx, 2.0 * size), at(0.0, size + ky), at(0.0, size));

    vec![
        Part {
            path: body,
            fill: true,
            stroke: true,
        },
        Part {
            path: lid,
            fill: false,
            stroke: true,
        },
    ]
}
