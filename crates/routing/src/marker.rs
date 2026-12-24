// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxMarker.js,
// src/main/webapp/js/grapheditor/Shapes.js (dash, box, cross, circle, circlePlus,
// halfCircle, async, openAsync and the mermaid markers),
// src/main/webapp/shapes/er/mxER.js (ER markers) and
// src/main/webapp/shapes/mxSysML.js (sysML markers)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Arrowheads. Building a marker also moves the edge's end point back so the line
//! stops at the base of the arrowhead, as upstream does.

use diagrove_geom::{Path, Point, Rect};

/// What a part of a marker is filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerFill {
    /// Stroked only.
    None,
    /// The marker fill colour: `startFillColor` / `endFillColor`, by default the
    /// edge's stroke colour.
    Marker,
    /// The edge's stroke colour, whatever the marker fill colour is.
    Stroke,
    White,
    /// The edge's own `fillColor` (none unless set).
    Shape,
}

/// One painted part of a marker; every part is stroked with the undashed edge stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub path: Path,
    pub fill: MarkerFill,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// Parts in painting order.
    pub parts: Vec<Part>,
}

impl Marker {
    fn one(path: Path, fill: MarkerFill) -> Option<Marker> {
        Some(Marker {
            parts: vec![Part { path, fill }],
        })
    }
}

fn fill_if(filled: bool) -> MarkerFill {
    if filled {
        MarkerFill::Marker
    } else {
        MarkerFill::None
    }
}

fn circle(cx: f64, cy: f64, r: f64) -> Path {
    Path::ellipse(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r))
}

/// Arrow types with a painter.
pub fn is_supported(kind: &str) -> bool {
    let mut pe = Point::ZERO;
    create(kind, &mut pe, 1.0, 0.0, 6.0, 1.0, true, false).is_some()
}

/// Creates the marker of type `kind` whose tip is at `pe`, pointing along the unit
/// vector `(unit_x, unit_y)`. `pe` is updated to the point where the line should end.
/// `source` says which end of the edge the marker is on (the one-sided markers
/// mirror with it).
#[allow(clippy::too_many_arguments)]
pub fn create(
    kind: &str,
    pe: &mut Point,
    unit_x: f64,
    unit_y: f64,
    size: f64,
    stroke_width: f64,
    filled: bool,
    source: bool,
) -> Option<Marker> {
    let sw = stroke_width;
    // The vector most of the Shapes.js, ER and sysML markers are built from.
    let nx = unit_x * (size + sw + 1.0);
    let ny = unit_y * (size + sw + 1.0);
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
            Marker::one(path, fill_if(filled))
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
            Marker::one(path, MarkerFill::None)
        }
        "oval" => {
            let a = size / 2.0;
            let pt = *pe;
            pe.x -= unit_x * a;
            pe.y -= unit_y * a;
            Marker::one(circle(pt.x, pt.y, a), fill_if(filled))
        }
        "baseDash" => {
            let mut path = Path::new();
            path.move_to(pe.x - ny / 2.0, pe.y + nx / 2.0);
            path.line_to(pe.x + ny / 2.0, pe.y - nx / 2.0);
            Marker::one(path, MarkerFill::None)
        }
        "doubleBlock" => {
            let end_x = unit_x * sw * 1.118;
            let end_y = unit_y * sw * 1.118;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = Point::new(pe.x - end_x, pe.y - end_y);
            pe.x += -ux * 2.0 - end_x;
            pe.y += -uy * 2.0 - end_y;

            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            path.line_to(pt.x - ux - uy / 2.0, pt.y - uy + ux / 2.0);
            path.line_to(pt.x + uy / 2.0 - ux, pt.y - uy - ux / 2.0);
            path.close();
            path.move_to(pt.x - ux, pt.y - uy);
            path.line_to(pt.x - 2.0 * ux - 0.5 * uy, pt.y + 0.5 * ux - 2.0 * uy);
            path.line_to(pt.x - 2.0 * ux + 0.5 * uy, pt.y - 0.5 * ux - 2.0 * uy);
            path.close();
            Marker::one(path, fill_if(filled))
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
            Marker::one(path, fill_if(filled))
        }
        "manyOptional" => {
            let a = size / 2.0;
            let (px, py) = (pe.x, pe.y);
            pe.x -= 2.0 * nx - unit_x * sw / 2.0;
            pe.y -= 2.0 * ny - unit_y * sw / 2.0;

            let mut lines = Path::new();
            lines.move_to(px, py);
            lines.line_to(px - nx, py - ny);
            lines.move_to(px + ny / 2.0, py - nx / 2.0);
            lines.line_to(px - nx, py - ny);
            lines.line_to(px - ny / 2.0, py + nx / 2.0);
            Some(Marker {
                parts: vec![
                    Part {
                        path: circle(px - 1.5 * nx, py - 1.5 * ny, a),
                        fill: fill_if(filled),
                    },
                    Part {
                        path: lines,
                        fill: MarkerFill::None,
                    },
                ],
            })
        }
        "dash" => {
            let mut path = Path::new();
            path.move_to(pe.x - nx / 2.0 - ny / 2.0, pe.y - ny / 2.0 + nx / 2.0);
            path.line_to(
                pe.x + ny / 2.0 - 3.0 * nx / 2.0,
                pe.y - 3.0 * ny / 2.0 - nx / 2.0,
            );
            Marker::one(path, MarkerFill::None)
        }
        "box" => {
            let px = pe.x + nx / 2.0;
            let py = pe.y + ny / 2.0;
            pe.x -= nx;
            pe.y -= ny;

            let mut path = Path::new();
            path.move_to(px - nx / 2.0 - ny / 2.0, py - ny / 2.0 + nx / 2.0);
            path.line_to(px - nx / 2.0 + ny / 2.0, py - ny / 2.0 - nx / 2.0);
            path.line_to(
                px + ny / 2.0 - 3.0 * nx / 2.0,
                py - 3.0 * ny / 2.0 - nx / 2.0,
            );
            path.line_to(
                px - ny / 2.0 - 3.0 * nx / 2.0,
                py - 3.0 * ny / 2.0 + nx / 2.0,
            );
            path.close();
            Marker::one(path, fill_if(filled))
        }
        "cross" => {
            let mut path = Path::new();
            path.move_to(pe.x - nx / 2.0 - ny / 2.0, pe.y - ny / 2.0 + nx / 2.0);
            path.line_to(
                pe.x + ny / 2.0 - 3.0 * nx / 2.0,
                pe.y - 3.0 * ny / 2.0 - nx / 2.0,
            );
            path.move_to(pe.x - nx / 2.0 + ny / 2.0, pe.y - ny / 2.0 - nx / 2.0);
            path.line_to(
                pe.x - ny / 2.0 - 3.0 * nx / 2.0,
                pe.y - 3.0 * ny / 2.0 + nx / 2.0,
            );
            Marker::one(path, MarkerFill::None)
        }
        "circle" | "circlePlus" => {
            let r = size + sw;
            let pt = *pe;
            pe.x -= unit_x * (2.0 * r + sw);
            pe.y -= unit_y * (2.0 * r + sw);
            let ux = unit_x * (r + sw);
            let uy = unit_y * (r + sw);
            let mut parts = vec![Part {
                path: circle(pt.x - ux, pt.y - uy, r),
                fill: fill_if(filled),
            }];
            if kind == "circlePlus" {
                let nx = unit_x * (size + 2.0 * sw);
                let ny = unit_y * (size + 2.0 * sw);
                let mut plus = Path::new();
                plus.move_to(pt.x - unit_x * sw, pt.y - unit_y * sw);
                plus.line_to(pt.x - 2.0 * nx + unit_x * sw, pt.y - 2.0 * ny + unit_y * sw);
                plus.move_to(pt.x - nx - ny + unit_y * sw, pt.y - ny + nx - unit_x * sw);
                plus.line_to(pt.x + ny - nx - unit_y * sw, pt.y - ny - nx + unit_x * sw);
                parts.push(Part {
                    path: plus,
                    fill: MarkerFill::None,
                });
            }
            Some(Marker { parts })
        }
        "halfCircle" => {
            let pt = *pe;
            pe.x -= nx;
            pe.y -= ny;
            let mut path = Path::new();
            path.move_to(pt.x - ny, pt.y + nx);
            path.quad_to(pe.x - ny, pe.y + nx, pe.x, pe.y);
            path.quad_to(pe.x + ny, pe.y - nx, pt.x + ny, pt.y - nx);
            Marker::one(path, MarkerFill::None)
        }
        "async" => {
            let end_x = unit_x * sw * 1.118;
            let end_y = unit_y * sw * 1.118;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = Point::new(pe.x - end_x, pe.y - end_y);
            pe.x += -ux - end_x;
            pe.y += -uy - end_y;

            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            if source {
                path.line_to(pt.x - ux - uy / 2.0, pt.y - uy + ux / 2.0);
            } else {
                path.line_to(pt.x + uy / 2.0 - ux, pt.y - uy - ux / 2.0);
            }
            path.line_to(pt.x - ux, pt.y - uy);
            path.close();
            Marker::one(path, fill_if(filled))
        }
        "openAsync" => {
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = *pe;
            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            if source {
                path.line_to(pt.x - ux - uy / 2.0, pt.y - uy + ux / 2.0);
            } else {
                path.line_to(pt.x + uy / 2.0 - ux, pt.y - uy - ux / 2.0);
            }
            Marker::one(path, MarkerFill::None)
        }
        "mermaidExtension" | "mermaidDiamond" => {
            let wf = 17.0 / 6.0;
            let ux = unit_x * (size + sw);
            let uy = unit_y * (size + sw);
            let pt = *pe;
            pe.x -= ux;
            pe.y -= uy;
            let mut path = Path::new();
            path.move_to(pt.x, pt.y);
            if kind == "mermaidExtension" {
                path.line_to(pt.x - ux - uy / wf, pt.y - uy + ux / wf);
                path.line_to(pt.x - ux + uy / wf, pt.y - uy - ux / wf);
            } else {
                path.line_to(pt.x - ux / 2.0 - uy / wf, pt.y - uy / 2.0 + ux / wf);
                path.line_to(pt.x - ux, pt.y - uy);
                path.line_to(pt.x - ux / 2.0 + uy / wf, pt.y - uy / 2.0 - ux / wf);
            }
            path.close();
            Marker::one(path, fill_if(filled))
        }
        "ERone" | "ERmandOne" => {
            let mut path = Path::new();
            path.move_to(pe.x - nx / 2.0 - ny / 2.0, pe.y - ny / 2.0 + nx / 2.0);
            path.line_to(pe.x - nx / 2.0 + ny / 2.0, pe.y - ny / 2.0 - nx / 2.0);
            if kind == "ERmandOne" {
                path.move_to(pe.x - nx - ny / 2.0, pe.y - ny + nx / 2.0);
                path.line_to(pe.x - nx + ny / 2.0, pe.y - ny - nx / 2.0);
            }
            Marker::one(path, MarkerFill::None)
        }
        "ERmany" | "ERoneToMany" => {
            let mut path = Path::new();
            if kind == "ERoneToMany" {
                path.move_to(pe.x - nx - ny / 2.0, pe.y - ny + nx / 2.0);
                path.line_to(pe.x - nx + ny / 2.0, pe.y - ny - nx / 2.0);
            }
            path.move_to(pe.x + ny / 2.0, pe.y - nx / 2.0);
            path.line_to(pe.x - nx, pe.y - ny);
            path.line_to(pe.x - ny / 2.0, pe.y + nx / 2.0);
            Marker::one(path, MarkerFill::None)
        }
        "ERzeroToMany" | "ERzeroToOne" => {
            let a = size / 2.0;
            let (px, py) = (pe.x, pe.y);
            if !filled {
                pe.x -= 2.0 * nx - unit_x * sw / 2.0;
                pe.y -= 2.0 * ny - unit_y * sw / 2.0;
            }
            let mut lines = Path::new();
            if kind == "ERzeroToMany" {
                lines.move_to(px + ny / 2.0, py - nx / 2.0);
                lines.line_to(px - nx, py - ny);
                lines.line_to(px - ny / 2.0, py + nx / 2.0);
                if !filled {
                    lines.move_to(px - nx, py - ny);
                    lines.line_to(px, py);
                }
            } else {
                lines.move_to(px - nx / 2.0 - ny / 2.0, py - ny / 2.0 + nx / 2.0);
                lines.line_to(px - nx / 2.0 + ny / 2.0, py - ny / 2.0 - nx / 2.0);
                if !filled {
                    lines.move_to(px - nx - unit_x * sw / 2.0, py - ny - unit_y * sw / 2.0);
                    lines.line_to(px, py);
                }
            }
            Some(Marker {
                parts: vec![
                    Part {
                        path: circle(px - 1.5 * nx, py - 1.5 * ny, a),
                        fill: if filled {
                            MarkerFill::White
                        } else {
                            MarkerFill::None
                        },
                    },
                    Part {
                        path: lines,
                        fill: MarkerFill::None,
                    },
                ],
            })
        }
        "sysMLPackCont" => {
            let a = size / 2.0;
            let mut line = Path::new();
            line.move_to(pe.x - nx / 2.0 - ny / 2.0, pe.y - ny / 2.0 + nx / 2.0);
            line.line_to(pe.x - nx / 2.0 + ny / 2.0, pe.y - ny / 2.0 - nx / 2.0);
            Some(Marker {
                parts: vec![
                    Part {
                        path: line,
                        fill: MarkerFill::None,
                    },
                    Part {
                        path: circle(pe.x - 0.5 * nx, pe.y - 0.5 * ny, a),
                        fill: MarkerFill::None,
                    },
                ],
            })
        }
        "sysMLReqInt" => Marker::one(
            circle(pe.x - 0.5 * nx, pe.y - 0.5 * ny, size / 2.0),
            MarkerFill::Shape,
        ),
        "sysMLProvInt" => {
            // Upstream asks for an arc of radius size / 2 over a longer chord, which
            // SVG widens to a half circle on the chord.
            const K: f64 = 0.552_284_749_830_793_4;
            let c = *pe;
            let s = Point::new(pe.x - ny / 2.0, pe.y + nx / 2.0);
            let m = Point::new(pe.x - nx / 2.0, pe.y - ny / 2.0);
            let e = Point::new(pe.x + ny / 2.0, pe.y - nx / 2.0);
            let mut path = Path::new();
            path.move_to(s.x, s.y);
            path.cubic_to(s + (m - c) * K, m + (s - c) * K, m);
            path.cubic_to(m + (e - c) * K, e + (m - c) * K, e);
            Marker::one(path, MarkerFill::Shape)
        }
        "sysMLx" => {
            let mut path = Path::new();
            path.move_to(pe.x - nx / 2.0 - ny / 2.0, pe.y - ny / 2.0 + nx / 2.0);
            path.line_to(pe.x + nx / 2.0 + ny / 2.0, pe.y + ny / 2.0 - nx / 2.0);
            path.move_to(pe.x + nx / 2.0 - ny / 2.0, pe.y + ny / 2.0 + nx / 2.0);
            path.line_to(pe.x - nx / 2.0 + ny / 2.0, pe.y - ny / 2.0 - nx / 2.0);
            Marker::one(path, MarkerFill::None)
        }
        "sysMLLost" | "sysMLFound" => {
            let a = size / 2.0;
            let mut parts = Vec::new();
            if kind == "sysMLLost" {
                let mut path = Path::new();
                path.move_to(pe.x - 1.5 * nx - ny / 2.0, pe.y - 1.5 * ny + nx / 2.0);
                path.line_to(pe.x - nx / 2.0, pe.y - ny / 2.0);
                path.line_to(pe.x - 1.5 * nx + ny / 2.0, pe.y - 1.5 * ny - nx / 2.0);
                parts.push(Part {
                    path,
                    fill: MarkerFill::None,
                });
            }
            parts.push(Part {
                path: circle(pe.x - 0.5 * nx, pe.y - 0.5 * ny, a),
                fill: MarkerFill::Stroke,
            });
            Some(Marker { parts })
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
        let m = create("classic", &mut pe, 1.0, 0.0, 6.0, 1.0, true, false).unwrap();
        // Tip sits 1.118 stroke widths before the end point.
        assert_eq!(
            m.parts[0].path.els[0],
            diagrove_geom::PathEl::MoveTo(Point::new(100.0 - 1.118, 0.0))
        );
        assert!((pe.x - (100.0 - 7.0 * 0.75 - 1.118)).abs() < 1e-9);
        assert_eq!(m.parts[0].fill, MarkerFill::Marker);
    }

    #[test]
    fn open_is_never_filled() {
        let mut pe = Point::new(0.0, 0.0);
        let m = create("open", &mut pe, 0.0, 1.0, 6.0, 1.0, true, false).unwrap();
        assert_eq!(m.parts[0].fill, MarkerFill::None);
    }

    #[test]
    fn unknown_marker_is_none_and_leaves_end_point() {
        let mut pe = Point::new(5.0, 5.0);
        assert!(create("noSuchArrow", &mut pe, 1.0, 0.0, 6.0, 1.0, true, false).is_none());
        assert_eq!(pe, Point::new(5.0, 5.0));
    }

    #[test]
    fn er_markers_leave_the_line_at_the_tip_and_async_mirrors() {
        let mut pe = Point::new(100.0, 0.0);
        assert!(create("ERmany", &mut pe, 1.0, 0.0, 6.0, 1.0, true, false).is_some());
        assert_eq!(pe, Point::new(100.0, 0.0));
        let side = |source| {
            let mut pe = Point::new(100.0, 0.0);
            let m = create("async", &mut pe, 1.0, 0.0, 6.0, 1.0, true, source).unwrap();
            match m.parts[0].path.els[1] {
                diagrove_geom::PathEl::LineTo(p) => p.y,
                _ => unreachable!(),
            }
        };
        assert!(side(true) > 0.0 && side(false) < 0.0);
    }

    #[test]
    fn every_listed_marker_is_supported() {
        for kind in [
            "classic",
            "classicThin",
            "block",
            "blockThin",
            "open",
            "openThin",
            "oval",
            "diamond",
            "diamondThin",
            "baseDash",
            "doubleBlock",
            "manyOptional",
            "dash",
            "box",
            "cross",
            "circle",
            "circlePlus",
            "halfCircle",
            "async",
            "openAsync",
            "ERone",
            "ERmandOne",
            "ERmany",
            "ERoneToMany",
            "ERzeroToOne",
            "ERzeroToMany",
            "mermaidExtension",
            "mermaidDiamond",
            "sysMLPackCont",
            "sysMLReqInt",
            "sysMLProvInt",
            "sysMLx",
            "sysMLLost",
            "sysMLFound",
        ] {
            assert!(is_supported(kind), "{kind}");
        }
    }
}
