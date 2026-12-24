// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxRectangleShape.js, mxRhombus.js, mxTriangle.js) and
// src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Built-in shape geometry (docs/specs/05-rendering-and-text.md).
//!
//! Geometry follows draw.io's shape code (mxgraph/src/shape/*.js and
//! js/grapheditor/Shapes.js at the pinned commit) so outlines land on the same
//! coordinates. Stencils and the larger shape libraries are not implemented yet.

use diagrove_geom::{Path, Point, Rect, KAPPA};
use diagrove_style::Style;

pub mod rounding;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Rhombus,
    Triangle,
    Hexagon,
    Cylinder,
    Parallelogram,
    /// A shape with no outline of its own: `text` and `group` cells.
    None,
    /// A shape name this version does not know. Rendered as a placeholder.
    Unknown(String),
}

/// One paint operation of a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub path: Path,
    pub fill: bool,
    pub stroke: bool,
}

impl ShapeKind {
    /// Resolves the shape of a vertex from its style: an explicit `shape=` wins,
    /// otherwise the named-style tokens decide, otherwise it is a rectangle.
    pub fn from_style(style: &Style) -> ShapeKind {
        if let Some(name) = style.get("shape") {
            return match name {
                "rectangle" | "label" => ShapeKind::Rectangle,
                "ellipse" => ShapeKind::Ellipse,
                "rhombus" => ShapeKind::Rhombus,
                "triangle" => ShapeKind::Triangle,
                "hexagon" => ShapeKind::Hexagon,
                "cylinder3" => ShapeKind::Cylinder,
                "parallelogram" => ShapeKind::Parallelogram,
                other => ShapeKind::Unknown(other.to_owned()),
            };
        }
        for token in style.tokens() {
            match token {
                "ellipse" => return ShapeKind::Ellipse,
                "rhombus" => return ShapeKind::Rhombus,
                "triangle" => return ShapeKind::Triangle,
                "text" | "group" | "edgeLabel" => return ShapeKind::None,
                "swimlane" | "image" | "line" | "icon" | "label" => {
                    return ShapeKind::Unknown(token.to_owned())
                }
                _ => {}
            }
        }
        ShapeKind::Rectangle
    }

    /// The draw.io perimeter this shape uses when the style does not name one.
    pub fn default_perimeter(&self) -> &'static str {
        match self {
            ShapeKind::Ellipse => "ellipsePerimeter",
            ShapeKind::Rhombus => "rhombusPerimeter",
            ShapeKind::Triangle => "trianglePerimeter",
            _ => "rectanglePerimeter",
        }
    }

    /// True when `rounded=1` is honoured for this shape in this version.
    pub fn supports_rounding(&self) -> bool {
        matches!(
            self,
            ShapeKind::Rectangle
                | ShapeKind::Rhombus
                | ShapeKind::Triangle
                | ShapeKind::Hexagon
                | ShapeKind::Parallelogram
        )
    }
}

/// Builds the paint parts for `kind` inside `r`, in unrotated coordinates.
pub fn build(kind: &ShapeKind, r: Rect, style: &Style) -> Vec<Part> {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let at = |px: f64, py: f64| Point::new(x + px, y + py);
    let solid = |path: Path| {
        vec![Part {
            path,
            fill: true,
            stroke: true,
        }]
    };

    match kind {
        ShapeKind::Rectangle => {
            if style.flag("rounded", false) {
                let radius = if style.flag("absoluteArcSize", false) {
                    (style.f64_or("arcSize", 20.0) / 2.0)
                        .min(w / 2.0)
                        .min(h / 2.0)
                } else {
                    let f = style.f64_or("arcSize", 15.0) / 100.0;
                    (w * f).min(h * f)
                };
                solid(Path::rounded_rect(r, radius))
            } else {
                solid(Path::rect(r))
            }
        }
        ShapeKind::Ellipse => solid(Path::ellipse(r)),
        ShapeKind::Rhombus => solid(rounding::polygon(
            &[
                at(w / 2.0, 0.0),
                at(w, h / 2.0),
                at(w / 2.0, h),
                at(0.0, h / 2.0),
            ],
            style,
        )),
        ShapeKind::Triangle => solid(rounding::polygon(
            &[at(0.0, 0.0), at(w, h / 2.0), at(0.0, h)],
            style,
        )),
        ShapeKind::Hexagon => {
            let s = if style.flag("fixedSize", false) {
                limit(style.f64_or("size", 20.0), w * 0.5)
            } else {
                w * style.f64_or("size", 0.25).clamp(0.0, 1.0)
            };
            solid(rounding::polygon(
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
        ShapeKind::Parallelogram => {
            let dx = if style.flag("fixedSize", false) {
                limit(style.f64_or("size", 20.0), w)
            } else {
                w * style.f64_or("size", 0.2).clamp(0.0, 1.0)
            };
            solid(rounding::polygon(
                &[at(0.0, h), at(dx, 0.0), at(w, 0.0), at(w - dx, h)],
                style,
            ))
        }
        ShapeKind::Cylinder => cylinder(r, style),
        ShapeKind::None => Vec::new(),
        ShapeKind::Unknown(_) => solid(Path::rect(r)),
    }
}

/// `value` limited to `0.0..=max`. Unlike `f64::clamp` this does not panic when
/// `max` is negative or NaN, which a cell with a negative or overflowing size gives;
/// the result is then zero.
fn limit(value: f64, max: f64) -> f64 {
    value.max(0.0).min(max.max(0.0))
}

fn cylinder(r: Rect, style: &Style) -> Vec<Part> {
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

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(10.0, 20.0, 120.0, 60.0);

    fn kind(s: &str) -> ShapeKind {
        ShapeKind::from_style(&Style::parse(s))
    }

    #[test]
    fn resolves_kinds() {
        assert_eq!(kind("rounded=0;html=1;"), ShapeKind::Rectangle);
        assert_eq!(kind("ellipse;html=1;"), ShapeKind::Ellipse);
        assert_eq!(kind("shape=cylinder3;boundedLbl=1;"), ShapeKind::Cylinder);
        assert_eq!(kind("text;html=1;"), ShapeKind::None);
        assert_eq!(
            kind("shape=mxgraph.aws4.lambda;"),
            ShapeKind::Unknown("mxgraph.aws4.lambda".into())
        );
        // An explicit shape wins over a token.
        assert_eq!(kind("ellipse;shape=rhombus;"), ShapeKind::Rhombus);
    }

    #[test]
    fn every_shape_stays_inside_its_bounds() {
        for s in [
            "",
            "rounded=1;",
            "ellipse;",
            "rhombus;",
            "triangle;",
            "shape=hexagon;",
            "shape=parallelogram;",
            "shape=cylinder3;",
        ] {
            let style = Style::parse(s);
            let parts = build(&ShapeKind::from_style(&style), R, &style);
            assert!(!parts.is_empty(), "{s}");
            for part in parts {
                let b = part.path.bounds().unwrap();
                assert!(b.x >= R.x - 1e-9 && b.right() <= R.right() + 1e-9, "{s}");
                assert!(b.y >= R.y - 1e-9 && b.bottom() <= R.bottom() + 1e-9, "{s}");
            }
        }
    }

    /// Found by the hostile-document property test in `diagrove-robust`: a fixed
    /// `size` was clamped to a negative or NaN upper bound, which panics.
    #[test]
    fn negative_and_non_finite_sizes_do_not_panic() {
        let rects = [
            Rect::new(0.0, 0.0, -1e308, 40.0),
            Rect::new(0.0, 0.0, 40.0, -10.0),
            Rect::new(0.0, 0.0, f64::NAN, f64::NAN),
            Rect::new(f64::INFINITY, 0.0, f64::INFINITY, f64::NEG_INFINITY),
            Rect::new(0.0, 0.0, 0.0, 0.0),
        ];
        for s in [
            "shape=hexagon;fixedSize=1;",
            "shape=hexagon;size=1e308;",
            "shape=parallelogram;fixedSize=1;size=-5;",
            "shape=parallelogram;",
            "shape=cylinder3;",
            "shape=cylinder3;size=1e308;",
            "rounded=1;arcSize=1e308;",
            "rounded=1;absoluteArcSize=1;arcSize=-1e308;",
            "ellipse;",
            "rhombus;",
            "triangle;",
        ] {
            let style = Style::parse(s);
            for r in rects {
                let _ = build(&ShapeKind::from_style(&style), r, &style);
            }
        }
        assert_eq!(limit(20.0, -5.0), 0.0);
        assert_eq!(limit(20.0, f64::NAN), 0.0);
        assert_eq!(limit(-1.0, 10.0), 0.0);
        assert_eq!(limit(20.0, 10.0), 10.0);
        assert_eq!(limit(5.0, 10.0), 5.0);
    }

    #[test]
    fn rounded_radius_follows_arc_size() {
        let style = Style::parse("rounded=1;arcSize=50;");
        let parts = build(&ShapeKind::Rectangle, R, &style);
        // Radius is min(w, h) * 0.5 = 30: the path starts 30 in from the left.
        assert_eq!(
            parts[0].path.els[0],
            diagrove_geom::PathEl::MoveTo(Point::new(40.0, 20.0))
        );
    }
}
