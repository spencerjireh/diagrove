//! Unit files for edge painting: the arrowhead set, curved edges, edge labels and
//! label cells, the edge shapes other than the connector, and line jumps. Authored
//! here like the rest of the unit tier (docs/specs/01-licensing.md, R4).

use std::fmt::Write as _;

use super::{escape, waypoints, with, File, BOX, ORTH};

const PLAIN: &str = "html=1;rounded=0;";

impl File {
    /// An edge between two free points with a label and the label's geometry:
    /// position along the edge, distance from it, and an offset.
    #[allow(clippy::too_many_arguments)]
    fn labelled_edge(
        &mut self,
        label: &str,
        style: &str,
        from: (f64, f64),
        to: (f64, f64),
        points: &[(f64, f64)],
        at: (f64, f64),
        offset: Option<(f64, f64)>,
    ) -> String {
        let id = self.id();
        let offset = offset.map_or(String::new(), |(x, y)| {
            format!("<mxPoint x=\"{x}\" y=\"{y}\" as=\"offset\"/>")
        });
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" edge=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/><mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/>{}{offset}</mxGeometry></mxCell>",
            escape(label),
            escape(style),
            at.0,
            at.1,
            from.0,
            from.1,
            to.0,
            to.1,
            waypoints(points),
        );
        id
    }

    /// A label cell attached to the edge `edge`.
    fn label_cell(
        &mut self,
        edge: &str,
        label: &str,
        style: &str,
        at: (f64, f64),
        offset: Option<(f64, f64)>,
        size: (f64, f64),
    ) {
        let id = self.id();
        let offset = offset.map_or(String::new(), |(x, y)| {
            format!("<mxPoint x=\"{x}\" y=\"{y}\" as=\"offset\"/>")
        });
        let size = if size == (0.0, 0.0) {
            String::new()
        } else {
            format!(" width=\"{}\" height=\"{}\"", size.0, size.1)
        };
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" vertex=\"1\" connectable=\"0\" parent=\"{edge}\"><mxGeometry x=\"{}\" y=\"{}\"{size} relative=\"1\" as=\"geometry\">{offset}</mxGeometry></mxCell>",
            escape(label),
            escape(style),
            at.0,
            at.1,
        );
    }
}

impl File {
    /// An edge between two cells that returns its id, so that other cells can be
    /// attached or connected to it.
    fn connect(
        &mut self,
        label: &str,
        style: &str,
        source: &str,
        target: &str,
        points: &[(f64, f64)],
    ) -> String {
        let id = self.id();
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" edge=\"1\" parent=\"1\" source=\"{source}\" target=\"{target}\"><mxGeometry relative=\"1\" as=\"geometry\">{}</mxGeometry></mxCell>",
            escape(label),
            escape(style),
            waypoints(points)
        );
        id
    }
}

/// Two boxes joined by an edge with the given label and style, plus label cells
/// `(text, x, y)` attached to the edge.
fn labelled_between(
    label: &str,
    style: &str,
    target: (f64, f64),
    cells: &[(&str, f64, f64)],
) -> String {
    let mut f = File::new();
    let a = f.shape("A", BOX, 40.0, 40.0, 120.0, 60.0);
    let b = f.shape("B", BOX, target.0, target.1, 120.0, 60.0);
    let e = f.connect(label, style, &a, &b, &[]);
    for (text, x, y) in cells {
        f.label_cell(&e, text, EDGE_LABEL, (*x, *y), None, (0.0, 0.0));
    }
    f.finish()
}

/// Horizontal edges one below the other, each with the given style.
fn stack(styles: &[String]) -> String {
    let mut f = File::new();
    for (i, style) in styles.iter().enumerate() {
        let y = 40.0 + 40.0 * i as f64;
        f.free_edge(style, (40.0, y), (200.0, y), &[]);
    }
    f.finish()
}

/// Each arrow at both ends of a horizontal edge, plus one slanted edge and one
/// upward edge with the first arrow.
fn arrows(kinds: &[&str], extra: &str) -> String {
    let mut f = File::new();
    for (i, kind) in kinds.iter().enumerate() {
        let y = 40.0 + 40.0 * i as f64;
        let style = format!("{PLAIN}startArrow={kind};endArrow={kind};{extra}");
        f.free_edge(&style, (40.0, y), (200.0, y), &[]);
    }
    let style = format!("{PLAIN}startArrow={0};endArrow={0};{extra}", kinds[0]);
    f.free_edge(&style, (240.0, 40.0), (360.0, 110.0), &[]);
    f.free_edge(&style, (400.0, 120.0), (400.0, 40.0), &[]);
    f.finish()
}

fn curved(style: &str, from: (f64, f64), to: (f64, f64), points: &[(f64, f64)]) -> String {
    let mut f = File::new();
    f.free_edge(style, from, to, points);
    f.finish()
}

fn between_boxes(style: &str, target: (f64, f64), points: &[(f64, f64)]) -> String {
    let mut f = File::new();
    let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
    let b = f.shape("", BOX, target.0, target.1, 120.0, 60.0);
    f.edge("", style, &a, &b, points);
    f.finish()
}

/// A horizontal and a vertical edge crossed by a later edge with the given style,
/// straight and with a bend.
fn crossing(style: &str) -> String {
    let mut f = File::new();
    f.free_edge(PLAIN, (40.0, 100.0), (320.0, 100.0), &[]);
    f.free_edge(PLAIN, (120.0, 40.0), (120.0, 240.0), &[]);
    f.free_edge(PLAIN, (40.0, 60.0), (300.0, 220.0), &[]);
    f.free_edge(style, (200.0, 40.0), (200.0, 240.0), &[]);
    f.free_edge(style, (40.0, 180.0), (320.0, 180.0), &[]);
    f.free_edge(style, (60.0, 230.0), (280.0, 60.0), &[(260.0, 230.0)]);
    f.finish()
}

fn label_at(style: &str, at: (f64, f64), offset: Option<(f64, f64)>) -> String {
    let mut f = File::new();
    f.labelled_edge("Label", style, (40.0, 60.0), (280.0, 60.0), &[], at, offset);
    f.labelled_edge(
        "Label",
        style,
        (40.0, 120.0),
        (280.0, 220.0),
        &[(160.0, 120.0), (160.0, 220.0)],
        at,
        offset,
    );
    f.finish()
}

const EDGE_LABEL: &str =
    "edgeLabel;html=1;align=center;verticalAlign=middle;resizable=0;points=[];";

pub(super) fn files() -> Vec<(&'static str, String)> {
    let flex = "shape=flexArrow;html=1;rounded=0;";
    let link = "shape=link;html=1;rounded=0;";
    let jump = |s: &str| format!("{PLAIN}{s}");
    vec![
        // Arrowheads
        ("arrow-er", arrows(&["ERone", "ERmandOne", "ERmany", "ERoneToMany"], "")),
        ("arrow-er-zero", arrows(&["ERzeroToOne", "ERzeroToMany"], "")),
        ("arrow-er-zero-unfilled", arrows(&["ERzeroToOne", "ERzeroToMany", "manyOptional"], "startFill=0;endFill=0;")),
        ("arrow-many-optional", arrows(&["manyOptional"], "")),
        ("arrow-async", arrows(&["async", "openAsync"], "")),
        ("arrow-async-unfilled", arrows(&["async"], "startFill=0;endFill=0;")),
        ("arrow-circle", arrows(&["circle", "circlePlus", "halfCircle"], "")),
        ("arrow-circle-unfilled", arrows(&["circle", "circlePlus"], "startFill=0;endFill=0;")),
        ("arrow-box", arrows(&["box", "doubleBlock"], "")),
        ("arrow-box-unfilled", arrows(&["box", "doubleBlock"], "startFill=0;endFill=0;")),
        ("arrow-dash-cross", arrows(&["dash", "cross", "baseDash"], "")),
        ("arrow-thin-set", arrows(&["diamondThin", "blockThin", "classicThin", "openThin"], "")),
        ("arrow-thin-unfilled", arrows(&["diamondThin", "blockThin", "classicThin"], "startFill=0;endFill=0;")),
        ("arrow-sysml", arrows(&["sysMLPackCont", "sysMLx", "sysMLLost", "sysMLFound"], "")),
        ("arrow-sizes", stack(&[
            format!("{PLAIN}startArrow=ERmany;endArrow=ERzeroToOne;startSize=12;endSize=12;"),
            format!("{PLAIN}startArrow=circle;endArrow=box;startSize=3;endSize=10;"),
            format!("{PLAIN}startArrow=async;endArrow=doubleBlock;startSize=10;endSize=4;"),
            format!("{PLAIN}startArrow=oval;endArrow=diamondThin;startSize=14;endSize=14;"),
        ])),
        ("arrow-thick-stroke", stack(&[
            format!("{PLAIN}strokeWidth=3;startArrow=ERmandOne;endArrow=ERmany;"),
            format!("{PLAIN}strokeWidth=3;startArrow=circle;endArrow=box;"),
            format!("{PLAIN}strokeWidth=4;startArrow=async;endArrow=openAsync;"),
            format!("{PLAIN}strokeWidth=2;startArrow=cross;endArrow=halfCircle;"),
            format!("{PLAIN}strokeWidth=3;startArrow=doubleBlock;endArrow=dash;"),
        ])),
        ("arrow-colors", stack(&[
            format!("{PLAIN}strokeColor=#1a5fb4;startArrow=block;endArrow=block;startFillColor=#f6d32d;endFillColor=#e01b24;"),
            format!("{PLAIN}strokeWidth=2;startArrow=oval;endArrow=diamond;startStrokeColor=#e01b24;endStrokeColor=#26a269;startFill=0;"),
        ])),
        ("arrow-unknown", stack(&[
            format!("{PLAIN}startArrow=noSuchArrow;endArrow=noSuchArrow;"),
            format!("{PLAIN}endArrow=classic;"),
        ])),
        // Curved edges
        ("curved-straight", curved("curved=1;html=1;", (40.0, 40.0), (240.0, 120.0), &[])),
        ("curved-one-waypoint", curved("curved=1;html=1;", (40.0, 40.0), (240.0, 120.0), &[(200.0, 40.0)])),
        ("curved-waypoints", curved("curved=1;html=1;", (40.0, 60.0), (360.0, 60.0), &[(120.0, 160.0), (200.0, 20.0), (280.0, 160.0)])),
        ("curved-both-arrows", curved("curved=1;html=1;startArrow=block;endArrow=open;", (40.0, 160.0), (300.0, 160.0), &[(100.0, 40.0), (240.0, 40.0)])),
        ("curved-dashed-thick", curved("curved=1;html=1;dashed=1;strokeWidth=2;", (40.0, 40.0), (280.0, 200.0), &[(280.0, 40.0), (40.0, 200.0)])),
        ("curved-orthogonal", between_boxes(&with(ORTH, "curved=1;"), (280.0, 200.0), &[])),
        ("curved-orthogonal-waypoint", between_boxes("edgeStyle=orthogonalEdgeStyle;curved=1;html=1;", (320.0, 200.0), &[(240.0, 160.0)])),
        ("curved-entity-relation", between_boxes("edgeStyle=entityRelationEdgeStyle;curved=1;html=1;endArrow=ERmany;startArrow=ERone;", (320.0, 180.0), &[])),
        ("curved-elbow", between_boxes("edgeStyle=elbowEdgeStyle;curved=1;html=1;", (320.0, 180.0), &[])),
        ("curved-no-router", between_boxes("curved=1;html=1;", (320.0, 200.0), &[(280.0, 60.0)])),
        ("curved-bezier", curved("bezier=1;html=1;", (40.0, 160.0), (340.0, 160.0), &[(100.0, 20.0), (280.0, 20.0)])),
        ("curved-self-loop", {
            let mut f = File::new();
            let a = f.shape("", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("", "curved=1;html=1;", &a, &a, &[]);
            f.finish()
        }),
        // Edge labels
        ("edge-label-middle", label_at(PLAIN, (0.0, 0.0), None)),
        ("edge-label-along", label_at(PLAIN, (-0.6, 0.0), None)),
        ("edge-label-near-target", label_at(PLAIN, (0.8, 0.0), None)),
        ("edge-label-perpendicular", label_at(PLAIN, (0.0, 20.0), None)),
        ("edge-label-perpendicular-negative", label_at(PLAIN, (-0.4, -16.0), None)),
        ("edge-label-offset", label_at(PLAIN, (0.0, 0.0), Some((30.0, -14.0)))),
        ("edge-label-align-left", label_at("html=1;rounded=0;align=left;", (0.0, 0.0), None)),
        ("edge-label-align-right", label_at("html=1;rounded=0;align=right;", (0.0, 0.0), None)),
        ("edge-label-vertical-top", label_at("html=1;rounded=0;verticalAlign=top;", (0.0, 0.0), None)),
        ("edge-label-vertical-bottom", label_at("html=1;rounded=0;verticalAlign=bottom;", (0.0, 0.0), None)),
        ("edge-label-no-background", label_at("html=1;rounded=0;labelBackgroundColor=none;", (0.0, 0.0), None)),
        ("edge-label-background-color", label_at("html=1;rounded=0;labelBackgroundColor=#ffe599;", (0.0, 0.0), None)),
        ("edge-label-plain-text", label_at("html=0;rounded=0;", (0.0, 0.0), None)),
        ("edge-label-cell", {
            let mut f = File::new();
            let e = f.labelled_edge("", PLAIN, (40.0, 60.0), (320.0, 60.0), &[], (0.0, 0.0), None);
            f.label_cell(&e, "Label", EDGE_LABEL, (0.0, 0.0), None, (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-cells-at-ends", {
            let mut f = File::new();
            let e = f.labelled_edge(
                "",
                PLAIN,
                (40.0, 60.0),
                (320.0, 200.0),
                &[(180.0, 60.0), (180.0, 200.0)],
                (0.0, 0.0),
                None,
            );
            f.label_cell(&e, "1", EDGE_LABEL, (-0.8, 0.0), None, (0.0, 0.0));
            f.label_cell(&e, "0..*", EDGE_LABEL, (0.8, 0.0), None, (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-cell-perpendicular", {
            let mut f = File::new();
            let e = f.labelled_edge("", PLAIN, (40.0, 80.0), (320.0, 80.0), &[], (0.0, 0.0), None);
            f.label_cell(&e, "above", EDGE_LABEL, (-0.5, 14.0), None, (0.0, 0.0));
            f.label_cell(&e, "below", EDGE_LABEL, (0.5, -14.0), None, (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-cell-offset", {
            let mut f = File::new();
            let e = f.labelled_edge("", PLAIN, (40.0, 80.0), (320.0, 80.0), &[], (0.0, 0.0), None);
            f.label_cell(&e, "moved", EDGE_LABEL, (0.0, 0.0), Some((20.0, 18.0)), (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-cell-with-edge-label", {
            let mut f = File::new();
            let e = f.labelled_edge("own", PLAIN, (40.0, 80.0), (360.0, 80.0), &[], (0.0, 0.0), None);
            f.label_cell(&e, "start", EDGE_LABEL, (-0.7, 0.0), None, (0.0, 0.0));
            f.label_cell(&e, "end", EDGE_LABEL, (0.7, 0.0), None, (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-cell-sized", {
            let mut f = File::new();
            let e = f.labelled_edge("", PLAIN, (40.0, 80.0), (320.0, 80.0), &[], (0.0, 0.0), None);
            f.label_cell(&e, "", "rounded=0;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;", (0.0, 0.0), Some((-15.0, -10.0)), (30.0, 20.0));
            f.finish()
        }),
        ("edge-label-on-curve", {
            let mut f = File::new();
            f.labelled_edge("Label", "curved=1;html=1;", (40.0, 160.0), (320.0, 160.0), &[(180.0, 20.0)], (0.0, 0.0), None);
            f.finish()
        }),
        ("edge-label-curve-geometry", {
            let mut f = File::new();
            f.labelled_edge("Label", "curved=1;curveGeometry=1;html=1;", (40.0, 160.0), (320.0, 160.0), &[(180.0, 20.0)], (0.0, 0.0), None);
            f.finish()
        }),
        // Edge shapes
        ("flex-arrow", curved(flex, (40.0, 60.0), (240.0, 60.0), &[])),
        ("flex-arrow-both-ends", curved(&with(flex, "startArrow=block;"), (40.0, 60.0), (240.0, 140.0), &[])),
        ("flex-arrow-filled", curved(&with(flex, "fillColor=#d5e8d4;strokeColor=#82b366;"), (40.0, 140.0), (200.0, 40.0), &[])),
        ("flex-arrow-widths", curved(&with(flex, "width=16;endWidth=10;endSize=8;startArrow=block;startWidth=30;startSize=4;"), (40.0, 80.0), (300.0, 80.0), &[])),
        ("flex-arrow-waypoint", curved(&with(flex, "fillColor=#ffffff;"), (40.0, 60.0), (240.0, 200.0), &[(240.0, 60.0)])),
        ("flex-arrow-rounded", curved("shape=flexArrow;html=1;rounded=1;fillColor=#ffffff;", (40.0, 60.0), (280.0, 220.0), &[(160.0, 60.0), (160.0, 220.0)])),
        ("flex-arrow-no-heads", curved(&with(flex, "endArrow=none;fillColor=#fff2cc;"), (40.0, 60.0), (240.0, 60.0), &[])),
        ("flex-arrow-thick-stroke", curved(&with(flex, "strokeWidth=3;fillColor=#ffffff;"), (40.0, 80.0), (260.0, 80.0), &[])),
        ("flex-arrow-between-boxes", between_boxes(&with(flex, "fillColor=#ffffff;"), (320.0, 40.0), &[])),
        ("flex-arrow-curved", curved(&with(flex, "curved=1;fillColor=#ffffff;"), (40.0, 200.0), (320.0, 200.0), &[(180.0, 20.0)])),
        ("link-straight", curved(link, (40.0, 60.0), (240.0, 60.0), &[])),
        ("link-waypoint", curved(link, (40.0, 60.0), (240.0, 200.0), &[(240.0, 60.0)])),
        ("link-rounded", curved("shape=link;html=1;rounded=1;", (40.0, 60.0), (280.0, 220.0), &[(160.0, 60.0), (160.0, 220.0)])),
        ("link-width", curved(&with(link, "width=10;strokeWidth=2;"), (40.0, 60.0), (240.0, 140.0), &[(240.0, 60.0)])),
        ("edge-shape-arrow", curved("shape=arrow;html=1;fillColor=#dae8fc;", (40.0, 80.0), (260.0, 80.0), &[])),
        ("edge-shape-arrow-slanted", curved("shape=arrow;html=1;", (40.0, 60.0), (220.0, 180.0), &[])),
        ("edge-shape-filled", curved("shape=filledEdge;html=1;rounded=0;strokeWidth=6;fillColor=#fff2cc;strokeColor=#d6b656;", (40.0, 60.0), (260.0, 160.0), &[(260.0, 60.0)])),
        ("edge-shape-pipe", curved("shape=pipe;html=1;rounded=0;width=8;fillColor=#dae8fc;endArrow=none;", (40.0, 60.0), (260.0, 160.0), &[(260.0, 60.0)])),
        ("edge-shape-wire", curved("shape=wire;html=1;rounded=0;strokeWidth=4;dashed=1;fillColor=#ffffff;endArrow=none;", (40.0, 60.0), (260.0, 160.0), &[(260.0, 60.0)])),
        ("edge-shape-unknown", curved("shape=noSuchEdgeShape;html=1;rounded=0;", (40.0, 60.0), (260.0, 160.0), &[(260.0, 60.0)])),
        // Line jumps
        ("jump-arc", crossing(&jump("jumpStyle=arc;"))),
        ("jump-gap", crossing(&jump("jumpStyle=gap;"))),
        ("jump-sharp", crossing(&jump("jumpStyle=sharp;"))),
        ("jump-line", crossing(&jump("jumpStyle=line;"))),
        ("jump-size", crossing(&jump("jumpStyle=arc;jumpSize=14;"))),
        ("jump-thick-stroke", crossing(&jump("jumpStyle=arc;strokeWidth=3;"))),
        ("jump-rounded", crossing("html=1;rounded=1;jumpStyle=arc;")),
        ("jump-no-jump", {
            let mut f = File::new();
            f.free_edge(&jump("noJump=1;"), (40.0, 100.0), (320.0, 100.0), &[]);
            f.free_edge(PLAIN, (40.0, 160.0), (320.0, 160.0), &[]);
            f.free_edge(&jump("jumpStyle=arc;"), (180.0, 40.0), (180.0, 220.0), &[]);
            f.finish()
        }),
        ("jump-orthogonal", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 100.0, 50.0);
            let b = f.shape("", BOX, 300.0, 200.0, 100.0, 50.0);
            let c = f.shape("", BOX, 300.0, 40.0, 100.0, 50.0);
            let d = f.shape("", BOX, 40.0, 200.0, 100.0, 50.0);
            f.edge("", ORTH, &a, &b, &[]);
            f.edge("", &with(ORTH, "jumpStyle=arc;"), &c, &d, &[]);
            f.finish()
        }),
        // Labels on connected edges
        ("edge-label-between-boxes", labelled_between("uses", "html=1;rounded=0;", (360.0, 40.0), &[])),
        ("edge-label-orthogonal", labelled_between("calls", ORTH, (360.0, 200.0), &[])),
        ("edge-label-orthogonal-cells", labelled_between("", ORTH, (360.0, 200.0), &[("1", -0.8, 10.0), ("n", 0.8, 10.0), ("owns", 0.0, 0.0)])),
        ("edge-label-two-lines", labelled_between("first line<br>second", "html=1;rounded=0;", (360.0, 40.0), &[])),
        ("edge-label-bold-colored", labelled_between("<b>bold</b>", "html=1;rounded=0;fontColor=#b85450;fontSize=14;", (360.0, 40.0), &[])),
        ("edge-label-border", labelled_between("framed", "html=1;rounded=0;labelBorderColor=#6c8ebf;", (360.0, 40.0), &[])),
        ("edge-label-entity-relation", labelled_between("", "edgeStyle=entityRelationEdgeStyle;html=1;rounded=0;startArrow=ERmandOne;endArrow=ERzeroToMany;endFill=1;", (360.0, 160.0), &[("has", 0.0, 0.0)])),
        ("edge-label-in-container", {
            let mut f = File::new();
            let c = f.shape("", "rounded=0;whiteSpace=wrap;html=1;fillColor=none;dashed=1;", 20.0, 20.0, 460.0, 200.0);
            let a = f.shape_in(&c, "A", BOX, 20.0, 20.0, 100.0, 50.0);
            let b = f.shape_in(&c, "B", BOX, 320.0, 120.0, 100.0, 50.0);
            let id = f.id();
            let _ = write!(
                f.cells,
                "<mxCell id=\"{id}\" value=\"inside\" style=\"{}\" edge=\"1\" parent=\"{c}\" source=\"{a}\" target=\"{b}\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>",
                escape(ORTH)
            );
            f.label_cell(&id, "end", EDGE_LABEL, (0.7, 0.0), None, (0.0, 0.0));
            f.finish()
        }),
        ("edge-label-self-loop", {
            let mut f = File::new();
            let a = f.shape("A", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("retry", "html=1;rounded=0;", &a, &a, &[]);
            f.finish()
        }),
        // Edges that end on edges
        ("edge-on-edge", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 100.0, 50.0);
            let b = f.shape("", BOX, 340.0, 40.0, 100.0, 50.0);
            let c = f.shape("", BOX, 190.0, 180.0, 100.0, 50.0);
            let e = f.connect("", "html=1;rounded=0;endArrow=none;", &a, &b, &[]);
            f.edge("", "html=1;rounded=0;dashed=1;endArrow=none;", &c, &e, &[]);
            f.finish()
        }),
        ("edge-on-edge-bent", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 100.0, 50.0);
            let b = f.shape("", BOX, 340.0, 200.0, 100.0, 50.0);
            let c = f.shape("", BOX, 40.0, 200.0, 100.0, 50.0);
            let e = f.connect("", ORTH, &a, &b, &[]);
            f.edge("", "html=1;rounded=0;", &e, &c, &[]);
            f.finish()
        }),
        // Rounded corners and markers on routed edges
        ("edge-rounded-markers-both", between_boxes("edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;startArrow=oval;startFill=0;endArrow=block;", (320.0, 200.0), &[])),
        ("edge-rounded-large-arc", between_boxes("edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;arcSize=60;", (320.0, 200.0), &[])),
        ("edge-rounded-diagonal-waypoints", curved("html=1;rounded=1;", (40.0, 40.0), (360.0, 60.0), &[(120.0, 160.0), (200.0, 40.0), (280.0, 180.0)])),
        ("edge-rounded-thick-dashed", between_boxes("edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;strokeWidth=3;dashed=1;", (320.0, 200.0), &[(260.0, 70.0)])),
        ("edge-rounded-loop", {
            let mut f = File::new();
            let a = f.shape("", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("", "edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;", &a, &a, &[(300.0, 130.0), (300.0, 40.0), (180.0, 40.0)]);
            f.finish()
        }),
        ("edge-short-with-arrows", {
            let mut f = File::new();
            f.free_edge("html=1;rounded=0;startArrow=classic;", (40.0, 40.0), (52.0, 40.0), &[]);
            f.free_edge("html=1;rounded=0;endArrow=block;", (40.0, 70.0), (46.0, 70.0), &[]);
            f.free_edge("html=1;rounded=0;endArrow=open;endSize=12;", (40.0, 100.0), (60.0, 110.0), &[]);
            f.finish()
        }),
        ("edge-opacity", {
            let mut f = File::new();
            f.shape("", "rounded=0;whiteSpace=wrap;html=1;fillColor=#dae8fc;", 100.0, 20.0, 80.0, 100.0);
            f.free_edge("html=1;rounded=0;strokeWidth=4;opacity=40;endArrow=block;", (40.0, 50.0), (260.0, 50.0), &[]);
            f.free_edge("html=1;rounded=0;strokeWidth=4;strokeOpacity=50;strokeColor=#b85450;", (40.0, 90.0), (260.0, 90.0), &[]);
            f.finish()
        }),
        // Loops and parallel edges
        ("edge-parallel-pair", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 320.0, 160.0, 120.0, 60.0);
            f.edge("", ORTH, &a, &b, &[]);
            f.edge("", ORTH, &b, &a, &[]);
            f.edge("", "html=1;rounded=0;", &a, &b, &[]);
            f.edge("", "html=1;rounded=0;dashed=1;", &a, &b, &[]);
            f.finish()
        }),
        ("edge-parallel-fixed-points", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 320.0, 40.0, 120.0, 60.0);
            f.edge("", "html=1;rounded=0;exitX=1;exitY=0.25;exitDx=0;exitDy=0;entryX=0;entryY=0.25;entryDx=0;entryDy=0;", &a, &b, &[]);
            f.edge("", "html=1;rounded=0;exitX=0;exitY=0.75;exitDx=0;exitDy=0;entryX=1;entryY=0.75;entryDx=0;entryDy=0;", &b, &a, &[]);
            f.finish()
        }),
        ("edge-loop-orthogonal", {
            let mut f = File::new();
            let a = f.shape("", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("", "edgeStyle=orthogonalEdgeStyle;orthogonalLoop=1;jettySize=auto;html=1;rounded=0;", &a, &a, &[]);
            f.finish()
        }),
        ("edge-loop-rounded-arrows", {
            let mut f = File::new();
            let a = f.shape("", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("", "html=1;rounded=1;startArrow=oval;endArrow=block;", &a, &a, &[]);
            f.finish()
        }),
        ("edge-loop-fixed-points", {
            let mut f = File::new();
            let a = f.shape("", BOX, 120.0, 100.0, 120.0, 60.0);
            f.edge("", "edgeStyle=orthogonalEdgeStyle;html=1;rounded=1;exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0.5;entryY=0;entryDx=0;entryDy=0;", &a, &a, &[]);
            f.finish()
        }),
        // Fallbacks
        ("edge-unknown-router", between_boxes("edgeStyle=noSuchEdgeStyle;html=1;rounded=0;", (300.0, 200.0), &[(280.0, 70.0)])),
    ]
}
