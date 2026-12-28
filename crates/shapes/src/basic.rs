// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxRectangleShape.js, mxRhombus.js, mxTriangle.js) and
// src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Rectangle, rhombus, triangle, hexagon and parallelogram outlines.

use diagrove_geom::{Path, Point, Rect};
use diagrove_style::Style;

use crate::{limit, solid, Part, Prim};

pub(crate) fn rectangle(r: Rect, style: &Style) -> Vec<Part> {
    if style.flag("rounded", false) {
        let radius = radius(r, style);
        vec![Part::of(
            Path::rounded_rect(r, radius),
            Prim::RoundRect(r, radius),
        )]
    } else {
        vec![Part::of(Path::rect(r), Prim::Rect(r))]
    }
}

/// The corner radius of a rounded rectangle (mxRectangleShape.paintBackground).
pub(crate) fn radius(r: Rect, style: &Style) -> f64 {
    if style.flag("absoluteArcSize", false) {
        (style.f64_or("arcSize", 20.0) / 2.0)
            .min(r.width / 2.0)
            .min(r.height / 2.0)
    } else {
        let f = style.f64_or("arcSize", 15.0) / 100.0;
        (r.width * f).min(r.height * f)
    }
}

pub(crate) fn rhombus(r: Rect, style: &Style) -> Vec<Part> {
    let (w, h) = (r.width, r.height);
    let at = |px: f64, py: f64| Point::new(r.x + px, r.y + py);
    solid(crate::rounding::polygon(
        &[
            at(w / 2.0, 0.0),
            at(w, h / 2.0),
            at(w / 2.0, h),
            at(0.0, h / 2.0),
        ],
        style,
    ))
}

pub(crate) fn triangle(r: Rect, style: &Style) -> Vec<Part> {
    let (w, h) = (r.width, r.height);
    let at = |px: f64, py: f64| Point::new(r.x + px, r.y + py);
    solid(crate::rounding::polygon(
        &[at(0.0, 0.0), at(w, h / 2.0), at(0.0, h)],
        style,
    ))
}

pub(crate) fn hexagon(r: Rect, style: &Style) -> Vec<Part> {
    let (w, h) = (r.width, r.height);
    let at = |px: f64, py: f64| Point::new(r.x + px, r.y + py);
    let s = if style.flag("fixedSize", false) {
        limit(style.f64_or("size", 20.0), w * 0.5)
    } else {
        w * style.f64_or("size", 0.25).clamp(0.0, 1.0)
    };
    solid(crate::rounding::polygon(
        &[
            at(s, 0.0),
            at(w - s, 0.0),
            at(w, h / 2.0),
            at(w - s, h),
            at(s, h),
            at(0.0, h / 2.0),
        ],
        style,
    ))
}

pub(crate) fn parallelogram(r: Rect, style: &Style) -> Vec<Part> {
    let (w, h) = (r.width, r.height);
    let at = |px: f64, py: f64| Point::new(r.x + px, r.y + py);
    let dx = if style.flag("fixedSize", false) {
        limit(style.f64_or("size", 20.0), w)
    } else {
        w * style.f64_or("size", 0.2).clamp(0.0, 1.0)
    };
    solid(crate::rounding::polygon(
        &[at(0.0, h), at(dx, 0.0), at(w, 0.0), at(w - dx, h)],
        style,
    ))
}
