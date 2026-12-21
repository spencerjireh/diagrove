// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxMarker.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Arrowheads. Building a marker also moves the edge's end point back so the line
//! stops at the base of the arrowhead, as upstream does.

use diagrove_geom::{Path, Point, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub path: Path,
    /// Whether the outline is filled (with the stroke colour unless overridden).
    pub fill: bool,
}

/// Arrow types implemented so far.
pub fn is_supported(kind: &str) -> bool {
    matches!(
        kind,
        "classic"
            | "classicThin"
            | "block"
            | "blockThin"
            | "open"
            | "openThin"
            | "oval"
            | "diamond"
            | "diamondThin"
    )
}

/// Creates the marker of type `kind` whose tip is at `pe`, pointing along the unit
/// vector `(unit_x, unit_y)`. `pe` is updated to the point where the line should end.
pub fn create(
    kind: &str,
    pe: &mut Point,
    unit_x: f64,
    unit_y: f64,
    size: f64,
    stroke_width: f64,
    filled: bool,
) -> Option<Marker> {
    let sw = stroke_width;
    match kind {
        "classic" | "classicThin" | "block" | "blockThin" => {
            let width_factor = if kind.ends_with("Thin") { 3.0 } else { 2.0 };
            let classic = kind.starts_with("classic");
            let end_x = unit_x * sw * 1.118;
            let end_y = unit_y * sw * 1.118;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = Point::new(pe.x - end_x, pe.y - end_y);
            let f = if classic { 3.0 / 4.0 } else { 1.0 };
            pe.x += -ux * f - end_x;
            pe.y += -uy * f - end_y;

            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            path.line_to(pt.x - ux - uy / width_factor, pt.y - uy + ux / width_factor);
            if classic {
                path.line_to(pt.x - ux * 3.0 / 4.0, pt.y - uy * 3.0 / 4.0);
            }
            path.line_to(pt.x + uy / width_factor - ux, pt.y - uy - ux / width_factor);
            path.close();
            Some(Marker { path, fill: filled })
        }
        "open" | "openThin" => {
            let width_factor = if kind.ends_with("Thin") { 3.0 } else { 2.0 };
            let end_x = unit_x * sw * 1.118;
            let end_y = unit_y * sw * 1.118;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = Point::new(pe.x - end_x, pe.y - end_y);
            pe.x += -end_x * 2.0;
            pe.y += -end_y * 2.0;

            let mut path = Path::new();
            path.move_to(pt.x - ux - uy / width_factor, pt.y - uy + ux / width_factor);
            path.line_to(pt.x, pt.y);
            path.line_to(pt.x + uy / width_factor - ux, pt.y - uy - ux / width_factor);
            Some(Marker { path, fill: false })
        }
        "oval" => {
            let a = size / 2.0;
            let pt = *pe;
            pe.x -= unit_x * a;
            pe.y -= unit_y * a;
            let path = Path::ellipse(Rect::new(pt.x - a, pt.y - a, size, size));
            Some(Marker { path, fill: filled })
        }
        "diamond" | "diamondThin" => {
            let thin = kind == "diamondThin";
            // The literal 0.7071 is upstream's value; using the exact constant would
            // move the tip by a different amount than draw.io does.
            #[allow(clippy::approx_constant)]
            let sw_factor = if thin { 0.9862 } else { 0.7071 };
            let end_x = unit_x * sw * sw_factor;
            let end_y = unit_y * sw * sw_factor;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = Point::new(pe.x - end_x, pe.y - end_y);
            pe.x += -ux - end_x;
            pe.y += -uy - end_y;
            let tk = if thin { 3.4 } else { 2.0 };

            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            path.line_to(pt.x - ux / 2.0 - uy / tk, pt.y + ux / tk - uy / 2.0);
            path.line_to(pt.x - ux, pt.y - uy);
            path.line_to(pt.x - ux / 2.0 + uy / tk, pt.y - uy / 2.0 - ux / tk);
            path.close();
            Some(Marker { path, fill: filled })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_shortens_line_and_points_at_tip() {
        let mut pe = Point::new(100.0, 0.0);
        let m = create("classic", &mut pe, 1.0, 0.0, 6.0, 1.0, true).unwrap();
        // Tip sits 1.118 stroke widths before the end point.
        assert_eq!(
            m.path.els[0],
            diagrove_geom::PathEl::MoveTo(Point::new(100.0 - 1.118, 0.0))
        );
        assert!((pe.x - (100.0 - 7.0 * 0.75 - 1.118)).abs() < 1e-9);
        assert!(m.fill);
    }

    #[test]
    fn open_is_never_filled() {
        let mut pe = Point::new(0.0, 0.0);
        assert!(
            !create("open", &mut pe, 0.0, 1.0, 6.0, 1.0, true)
                .unwrap()
                .fill
        );
    }

    #[test]
    fn unknown_marker_is_none_and_leaves_end_point() {
        let mut pe = Point::new(5.0, 5.0);
        assert!(create("ERmany", &mut pe, 1.0, 0.0, 6.0, 1.0, true).is_none());
        assert_eq!(pe, Point::new(5.0, 5.0));
    }
}
