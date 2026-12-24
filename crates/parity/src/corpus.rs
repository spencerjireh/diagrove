//! Generator for the unit tier of the parity corpus: small `.drawio` files, each
//! exercising one feature. The files are authored here, not taken from upstream
//! (docs/specs/01-licensing.md, R4).

use std::fmt::Write as _;

#[path = "corpus_edges.rs"]
mod edges;

mod shapes;

/// The default style draw.io gives a new rectangle.
const BOX: &str = "rounded=0;whiteSpace=wrap;html=1;";

struct File {
    cells: String,
    next_id: u32,
}

impl File {
    fn new() -> Self {
        Self {
            cells: String::new(),
            next_id: 2,
        }
    }

    fn id(&mut self) -> String {
        let id = format!("c{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn shape(&mut self, label: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> String {
        self.shape_in("1", label, style, x, y, w, h)
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_in(
        &mut self,
        parent: &str,
        label: &str,
        style: &str,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    ) -> String {
        let id = self.id();
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>",
            escape(label),
            escape(style)
        );
        id
    }

    /// An edge between two cells, with optional waypoints.
    fn edge(
        &mut self,
        label: &str,
        style: &str,
        source: &str,
        target: &str,
        points: &[(f64, f64)],
    ) {
        let id = self.id();
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" edge=\"1\" parent=\"1\" source=\"{source}\" target=\"{target}\"><mxGeometry relative=\"1\" as=\"geometry\">{}</mxGeometry></mxCell>",
            escape(label),
            escape(style),
            waypoints(points)
        );
    }

    /// An edge between two free points.
    fn free_edge(&mut self, style: &str, from: (f64, f64), to: (f64, f64), points: &[(f64, f64)]) {
        let id = self.id();
        let _ = write!(
            self.cells,
            "<mxCell id=\"{id}\" style=\"{}\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/><mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/>{}</mxGeometry></mxCell>",
            escape(style),
            from.0,
            from.1,
            to.0,
            to.1,
            waypoints(points)
        );
    }

    fn finish(self) -> String {
        format!(
            "<mxfile host=\"diagrove-corpus\"><diagram id=\"page1\" name=\"Page-1\"><mxGraphModel dx=\"800\" dy=\"600\" grid=\"1\" gridSize=\"10\" guides=\"1\" tooltips=\"1\" connect=\"1\" arrows=\"1\" fold=\"1\" page=\"1\" pageScale=\"1\" pageWidth=\"850\" pageHeight=\"1100\" math=\"0\" shadow=\"0\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{}</root></mxGraphModel></diagram></mxfile>\n",
            self.cells
        )
    }
}

fn waypoints(points: &[(f64, f64)]) -> String {
    if points.is_empty() {
        return String::new();
    }
    let mut s = String::from("<Array as=\"points\">");
    for (x, y) in points {
        let _ = write!(s, "<mxPoint x=\"{x}\" y=\"{y}\"/>");
    }
    s.push_str("</Array>");
    s
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn single(style: &str) -> String {
    let mut f = File::new();
    f.shape("", style, 40.0, 40.0, 120.0, 60.0);
    f.finish()
}

fn row(styles: &[&str]) -> String {
    let mut f = File::new();
    for (i, style) in styles.iter().enumerate() {
        f.shape("", style, 40.0 + 160.0 * i as f64, 40.0, 120.0, 60.0);
    }
    f.finish()
}

fn labelled(label: &str, style: &str, w: f64, h: f64) -> String {
    let mut f = File::new();
    f.shape(label, style, 40.0, 40.0, w, h);
    f.finish()
}

/// Two boxes with one edge between them, the target below and to the right.
fn connected(source_style: &str, target_style: &str, edge_style: &str) -> String {
    let mut f = File::new();
    let a = f.shape("", source_style, 40.0, 40.0, 120.0, 60.0);
    let b = f.shape("", target_style, 280.0, 160.0, 120.0, 80.0);
    f.edge("", edge_style, &a, &b, &[]);
    f.finish()
}

fn arrow(edge_style: &str) -> String {
    let mut f = File::new();
    f.free_edge(edge_style, (40.0, 40.0), (200.0, 40.0), &[]);
    f.free_edge(edge_style, (40.0, 70.0), (180.0, 130.0), &[]);
    f.free_edge(edge_style, (240.0, 130.0), (240.0, 40.0), &[]);
    f.finish()
}

/// The style draw.io gives a new edge drawn in the editor.
const ORTH: &str =
    "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;";
const SEGMENT: &str = "edgeStyle=segmentEdgeStyle;rounded=0;html=1;";
const ELBOW: &str = "edgeStyle=elbowEdgeStyle;elbow=horizontal;rounded=0;html=1;";
const ELBOW_VERTICAL: &str = "edgeStyle=elbowEdgeStyle;elbow=vertical;rounded=0;html=1;";
const ENTITY: &str = "edgeStyle=entityRelationEdgeStyle;rounded=0;html=1;";
const SIDE_TO_SIDE: &str = "edgeStyle=sideToSideEdgeStyle;rounded=0;html=1;";
const TOP_TO_BOTTOM: &str = "edgeStyle=topToBottomEdgeStyle;rounded=0;html=1;";
const ISOMETRIC: &str = "edgeStyle=isometricEdgeStyle;rounded=0;html=1;";

/// Where the routing files put the source box, and the target relative to it.
const SOURCE: (f64, f64) = (240.0, 200.0);
const RIGHT: (f64, f64) = (480.0, 200.0);
const LEFT: (f64, f64) = (0.0, 200.0);
const BELOW: (f64, f64) = (240.0, 380.0);
const ABOVE: (f64, f64) = (240.0, 20.0);
const BELOW_RIGHT: (f64, f64) = (480.0, 360.0);
const ABOVE_LEFT: (f64, f64) = (20.0, 60.0);
const BELOW_LEFT: (f64, f64) = (20.0, 360.0);
/// Shifted sideways by less than a width: the boxes share a column.
const BELOW_SHIFTED: (f64, f64) = (300.0, 360.0);
/// Closer than the two jetties of the orthogonal router together.
const NEAR_RIGHT: (f64, f64) = (390.0, 240.0);
const OVERLAPPING: (f64, f64) = (300.0, 230.0);

/// Two 120x60 boxes and one edge from the box at [`SOURCE`] to the one at `target`.
fn routed(edge_style: &str, target: (f64, f64), points: &[(f64, f64)]) -> String {
    routed_shapes(BOX, BOX, edge_style, target, points)
}

fn routed_shapes(
    source_style: &str,
    target_style: &str,
    edge_style: &str,
    target: (f64, f64),
    points: &[(f64, f64)],
) -> String {
    let mut f = File::new();
    let a = f.shape("", source_style, SOURCE.0, SOURCE.1, 120.0, 60.0);
    let b = f.shape("", target_style, target.0, target.1, 120.0, 60.0);
    f.edge("", edge_style, &a, &b, points);
    f.finish()
}

/// One box with an edge from it to itself.
fn self_loop(edge_style: &str, points: &[(f64, f64)]) -> String {
    let mut f = File::new();
    let a = f.shape("", BOX, SOURCE.0, SOURCE.1, 120.0, 60.0);
    f.edge("", edge_style, &a, &a, points);
    f.finish()
}

fn with(base: &str, extra: &str) -> String {
    format!("{base}{extra}")
}

/// Unit files for the edge routers: each style against the main placements of the
/// target, with waypoints, fixed exit and entry points, self-loops and rounding.
fn routing_files() -> Vec<(&'static str, String)> {
    let ellipse = "ellipse;whiteSpace=wrap;html=1;";
    let rhombus = "rhombus;whiteSpace=wrap;html=1;";
    let exit_right_entry_top =
        "exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0.5;entryY=0;entryDx=0;entryDy=0;";
    let exit_bottom_entry_left =
        "exitX=0.5;exitY=1;exitDx=0;exitDy=0;entryX=0;entryY=0.5;entryDx=0;entryDy=0;";
    let exit_top_entry_top =
        "exitX=0.25;exitY=0;exitDx=0;exitDy=0;entryX=0.75;entryY=0;entryDx=0;entryDy=0;";
    vec![
        // Orthogonal (draw.io's default)
        ("route-orth-right", routed(ORTH, RIGHT, &[])),
        ("route-orth-left", routed(ORTH, LEFT, &[])),
        ("route-orth-below", routed(ORTH, BELOW, &[])),
        ("route-orth-above", routed(ORTH, ABOVE, &[])),
        ("route-orth-below-right", routed(ORTH, BELOW_RIGHT, &[])),
        ("route-orth-above-left", routed(ORTH, ABOVE_LEFT, &[])),
        ("route-orth-below-left", routed(ORTH, BELOW_LEFT, &[])),
        ("route-orth-below-shifted", routed(ORTH, BELOW_SHIFTED, &[])),
        ("route-orth-near", routed(ORTH, NEAR_RIGHT, &[])),
        ("route-orth-overlapping", routed(ORTH, OVERLAPPING, &[])),
        ("route-orth-waypoint", routed(ORTH, BELOW_RIGHT, &[(420.0, 320.0)])),
        ("route-orth-waypoints", routed(ORTH, BELOW_RIGHT, &[(300.0, 320.0), (420.0, 480.0)])),
        ("route-orth-fixed", routed(&with(ORTH, exit_right_entry_top), BELOW_RIGHT, &[])),
        ("route-orth-fixed-back", routed(&with(ORTH, exit_bottom_entry_left), ABOVE_LEFT, &[])),
        ("route-orth-fixed-same-side", routed(&with(ORTH, exit_top_entry_top), RIGHT, &[])),
        ("route-orth-fixed-exit-only", routed(&with(ORTH, "exitX=0.5;exitY=1;exitDx=0;exitDy=0;"), RIGHT, &[])),
        ("route-orth-fixed-offset", routed(&with(ORTH, "exitX=1;exitY=0.25;exitDx=10;exitDy=5;exitPerimeter=0;entryX=0;entryY=0.75;entryDx=-10;entryDy=0;entryPerimeter=0;"), BELOW_RIGHT, &[])),
        ("route-orth-port-constraints", routed(&with(ORTH, "sourcePortConstraint=south;targetPortConstraint=south;"), RIGHT, &[])),
        ("route-orth-port-constraint-shape", routed_shapes("rounded=0;whiteSpace=wrap;html=1;portConstraint=north;", "rounded=0;whiteSpace=wrap;html=1;portConstraint=eastwest;", ORTH, BELOW, &[])),
        ("route-orth-jetty-size", routed("edgeStyle=orthogonalEdgeStyle;rounded=0;html=1;sourceJettySize=40;targetJettySize=30;sourcePortConstraint=north;targetPortConstraint=north;", RIGHT, &[])),
        ("route-orth-jetty-default", routed("edgeStyle=orthogonalEdgeStyle;rounded=0;html=1;sourcePortConstraint=west;targetPortConstraint=east;", RIGHT, &[])),
        ("route-orth-ellipse-rhombus", routed_shapes(ellipse, rhombus, ORTH, BELOW_RIGHT, &[])),
        ("route-orth-rhombus-ellipse", routed_shapes(rhombus, ellipse, ORTH, BELOW_SHIFTED, &[])),
        ("route-orth-rotated-target", routed_shapes(BOX, "rounded=0;whiteSpace=wrap;html=1;rotation=90;", ORTH, BELOW_RIGHT, &[])),
        ("route-orth-perimeter-spacing", routed(&with(ORTH, "sourcePerimeterSpacing=6;targetPerimeterSpacing=10;"), BELOW_RIGHT, &[])),
        ("route-orth-free-points", {
            let mut f = File::new();
            f.free_edge(ORTH, (40.0, 40.0), (240.0, 160.0), &[]);
            f.free_edge(ORTH, (40.0, 200.0), (240.0, 200.0), &[(140.0, 260.0)]);
            f.finish()
        }),
        ("route-orth-rounded", routed("edgeStyle=orthogonalEdgeStyle;rounded=1;orthogonalLoop=1;jettySize=auto;html=1;", BELOW_LEFT, &[])),
        ("route-orth-rounded-waypoints", routed("edgeStyle=orthogonalEdgeStyle;rounded=1;orthogonalLoop=1;jettySize=auto;html=1;", BELOW_RIGHT, &[(300.0, 320.0), (420.0, 480.0)])),
        ("route-orth-loop", self_loop(ORTH, &[])),
        ("route-orth-loop-fixed", self_loop(&with(ORTH, "exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0.5;entryY=0;entryDx=0;entryDy=0;"), &[])),
        ("route-orth-loop-waypoints", self_loop(ORTH, &[(420.0, 230.0), (420.0, 140.0), (300.0, 140.0)])),
        // Segment
        ("route-segment-plain", routed(SEGMENT, BELOW_RIGHT, &[])),
        ("route-segment-aligned", routed(SEGMENT, RIGHT, &[])),
        ("route-segment-waypoint", routed(SEGMENT, BELOW_RIGHT, &[(420.0, 320.0)])),
        ("route-segment-waypoint-in-channel", routed(SEGMENT, BELOW_RIGHT, &[(420.0, 220.0)])),
        ("route-segment-waypoints", routed(SEGMENT, BELOW_RIGHT, &[(300.0, 320.0), (420.0, 480.0)])),
        ("route-segment-three-waypoints", routed(SEGMENT, BELOW_RIGHT, &[(180.0, 300.0), (400.0, 340.0), (640.0, 480.0)])),
        ("route-segment-fixed", routed(&with(SEGMENT, exit_right_entry_top), BELOW_RIGHT, &[(430.0, 300.0)])),
        ("route-segment-rounded", routed("edgeStyle=segmentEdgeStyle;rounded=1;html=1;", BELOW_RIGHT, &[(300.0, 320.0), (420.0, 480.0)])),
        // Elbow
        ("route-elbow-right", routed(ELBOW, RIGHT, &[])),
        ("route-elbow-below", routed(ELBOW, BELOW, &[])),
        ("route-elbow-below-right", routed(ELBOW, BELOW_RIGHT, &[])),
        ("route-elbow-above-left", routed(ELBOW, ABOVE_LEFT, &[])),
        ("route-elbow-below-shifted", routed(ELBOW, BELOW_SHIFTED, &[])),
        ("route-elbow-overlapping", routed(ELBOW, OVERLAPPING, &[])),
        ("route-elbow-vertical", routed(ELBOW_VERTICAL, BELOW_RIGHT, &[])),
        ("route-elbow-vertical-right", routed(ELBOW_VERTICAL, RIGHT, &[])),
        ("route-elbow-waypoint", routed(ELBOW, BELOW_RIGHT, &[(400.0, 300.0)])),
        ("route-elbow-vertical-waypoint", routed(ELBOW_VERTICAL, BELOW_RIGHT, &[(400.0, 300.0)])),
        ("route-elbow-fixed", routed(&with(ELBOW, "exitX=1;exitY=0.25;exitDx=0;exitDy=0;entryX=0;entryY=0.75;entryDx=0;entryDy=0;"), BELOW_RIGHT, &[])),
        ("route-elbow-rounded", routed("edgeStyle=elbowEdgeStyle;elbow=horizontal;rounded=1;html=1;", BELOW_RIGHT, &[])),
        // Side to side and top to bottom
        ("route-side-to-side-below-right", routed(SIDE_TO_SIDE, BELOW_RIGHT, &[])),
        ("route-side-to-side-above-left", routed(SIDE_TO_SIDE, ABOVE_LEFT, &[])),
        ("route-side-to-side-waypoint", routed(SIDE_TO_SIDE, BELOW_RIGHT, &[(440.0, 300.0)])),
        ("route-top-to-bottom-below-right", routed(TOP_TO_BOTTOM, BELOW_RIGHT, &[])),
        ("route-top-to-bottom-above-left", routed(TOP_TO_BOTTOM, ABOVE_LEFT, &[])),
        ("route-top-to-bottom-waypoint", routed(TOP_TO_BOTTOM, BELOW_RIGHT, &[(400.0, 300.0)])),
        // Entity relation
        ("route-entity-right", routed(ENTITY, RIGHT, &[])),
        ("route-entity-left", routed(ENTITY, LEFT, &[])),
        ("route-entity-below-right", routed(ENTITY, BELOW_RIGHT, &[])),
        ("route-entity-above-left", routed(ENTITY, ABOVE_LEFT, &[])),
        ("route-entity-below", routed(ENTITY, BELOW, &[])),
        ("route-entity-below-shifted", routed(ENTITY, BELOW_SHIFTED, &[])),
        ("route-entity-near", routed(ENTITY, NEAR_RIGHT, &[])),
        ("route-entity-segment", routed(&with(ENTITY, "segment=10;"), BELOW_RIGHT, &[])),
        ("route-entity-fixed", routed(&with(ENTITY, "exitX=1;exitY=0.25;exitDx=0;exitDy=0;entryX=0;entryY=0.75;entryDx=0;entryDy=0;"), BELOW_RIGHT, &[])),
        ("route-entity-port-constraints", routed(&with(ENTITY, "sourcePortConstraint=west;targetPortConstraint=east;"), BELOW_RIGHT, &[])),
        ("route-entity-rounded", routed("edgeStyle=entityRelationEdgeStyle;rounded=1;html=1;", BELOW, &[])),
        // Loop
        ("route-loop-default", self_loop("html=1;", &[])),
        ("route-loop-north", self_loop("html=1;direction=north;", &[])),
        ("route-loop-south", self_loop("html=1;direction=south;", &[])),
        ("route-loop-east", self_loop("html=1;direction=east;", &[])),
        ("route-loop-segment", self_loop("html=1;segment=30;", &[])),
        ("route-loop-waypoint-side", self_loop("html=1;", &[(420.0, 250.0)])),
        ("route-loop-waypoint-above", self_loop("html=1;", &[(280.0, 140.0)])),
        ("route-loop-rounded", self_loop("html=1;rounded=1;", &[])),
        ("route-loop-style", routed("edgeStyle=loopEdgeStyle;html=1;", RIGHT, &[])),
        // Isometric
        ("route-isometric-right", routed(ISOMETRIC, RIGHT, &[])),
        ("route-isometric-below-right", routed(ISOMETRIC, BELOW_RIGHT, &[])),
        ("route-isometric-above-left", routed(ISOMETRIC, ABOVE_LEFT, &[])),
        ("route-isometric-vertical", routed("edgeStyle=isometricEdgeStyle;elbow=vertical;rounded=0;html=1;", BELOW_RIGHT, &[])),
        ("route-isometric-waypoint", routed(ISOMETRIC, BELOW_RIGHT, &[(460.0, 280.0)])),
        // Rounded corners without an edge style
        ("edge-rounded-waypoints", routed("rounded=1;html=1;", BELOW_RIGHT, &[(420.0, 180.0), (460.0, 320.0)])),
        ("edge-rounded-arc-size", routed("rounded=1;arcSize=60;html=1;", BELOW_RIGHT, &[(420.0, 180.0), (460.0, 320.0)])),
        ("edge-rounded-short-segments", routed("rounded=1;html=1;", BELOW_RIGHT, &[(400.0, 190.0), (410.0, 200.0), (420.0, 330.0)])),
        ("edge-rounded-dashed", routed("edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;dashed=1;strokeWidth=2;", ABOVE_LEFT, &[])),
        ("edge-no-edge-style", routed(&with(ORTH, "noEdgeStyle=1;"), BELOW_RIGHT, &[(420.0, 180.0)])),
    ]
}

/// All unit-tier corpus files as `(file stem, contents)`, in a stable order.
pub fn unit_files() -> Vec<(&'static str, String)> {
    let ellipse = "ellipse;whiteSpace=wrap;html=1;";
    let rhombus = "rhombus;whiteSpace=wrap;html=1;";
    let mut out: Vec<(&'static str, String)> = vec![
        // Shapes
        ("shape-rectangle", single(BOX)),
        ("shape-rounded", single("rounded=1;whiteSpace=wrap;html=1;")),
        ("shape-ellipse", single(ellipse)),
        ("shape-rhombus", single(rhombus)),
        ("shape-triangle", single("triangle;whiteSpace=wrap;html=1;")),
        ("shape-hexagon", single("shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;fixedSize=1;")),
        ("shape-hexagon-relative", single("shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;")),
        ("shape-cylinder", {
            let mut f = File::new();
            f.shape("", "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;", 40.0, 40.0, 60.0, 80.0);
            f.finish()
        }),
        ("shape-parallelogram", single("shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;fixedSize=1;")),
        ("shape-square-and-circle", {
            let mut f = File::new();
            f.shape("", "whiteSpace=wrap;html=1;aspect=fixed;", 40.0, 40.0, 80.0, 80.0);
            f.shape("", "ellipse;whiteSpace=wrap;html=1;aspect=fixed;", 160.0, 40.0, 80.0, 80.0);
            f.finish()
        }),
        // Paint
        ("paint-fill-colors", row(&[
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;",
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#d5e8d4;strokeColor=#82b366;",
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#f8cecc;strokeColor=#b85450;",
        ])),
        ("paint-stroke-widths", row(&[
            "rounded=0;whiteSpace=wrap;html=1;strokeWidth=2;",
            "rounded=0;whiteSpace=wrap;html=1;strokeWidth=4;",
            "ellipse;whiteSpace=wrap;html=1;strokeWidth=3;",
        ])),
        ("paint-no-fill-no-stroke", row(&[
            "rounded=0;whiteSpace=wrap;html=1;fillColor=none;",
            "rounded=0;whiteSpace=wrap;html=1;strokeColor=none;fillColor=#fff2cc;",
        ])),
        ("paint-dashed", row(&[
            "rounded=0;whiteSpace=wrap;html=1;dashed=1;",
            "ellipse;whiteSpace=wrap;html=1;dashed=1;strokeWidth=2;",
        ])),
        ("paint-dash-pattern", row(&[
            "rounded=0;whiteSpace=wrap;html=1;dashed=1;dashPattern=8 8;",
            "rounded=0;whiteSpace=wrap;html=1;dashed=1;dashPattern=1 4;",
        ])),
        ("paint-opacity", row(&[
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#1ba1e2;strokeColor=#006eaf;opacity=50;",
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#1ba1e2;strokeColor=#006eaf;fillOpacity=30;",
        ])),
        ("paint-arc-size", row(&[
            "rounded=1;whiteSpace=wrap;html=1;arcSize=50;",
            "rounded=1;whiteSpace=wrap;html=1;arcSize=5;",
            "rounded=1;whiteSpace=wrap;html=1;absoluteArcSize=1;arcSize=30;",
        ])),
        // Transforms
        ("transform-rotation-30", single("rounded=0;whiteSpace=wrap;html=1;rotation=30;")),
        ("transform-rotation-90", row(&[
            "rounded=0;whiteSpace=wrap;html=1;rotation=90;",
            "rhombus;whiteSpace=wrap;html=1;rotation=45;",
        ])),
        ("transform-flip", row(&[
            "triangle;whiteSpace=wrap;html=1;flipH=1;",
            "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;fixedSize=1;flipV=1;",
        ])),
        // Edges
        ("edge-rect-to-rect", connected(BOX, BOX, "html=1;")),
        ("edge-ellipse-to-rhombus", connected(ellipse, rhombus, "html=1;")),
        ("edge-rhombus-to-ellipse", connected(rhombus, ellipse, "html=1;")),
        ("edge-horizontal", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 280.0, 40.0, 120.0, 60.0);
            f.edge("", "html=1;", &a, &b, &[]);
            f.finish()
        }),
        ("edge-waypoints", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 280.0, 200.0, 120.0, 60.0);
            f.edge("", "html=1;", &a, &b, &[(100.0, 230.0)]);
            f.edge("", "html=1;", &a, &b, &[(240.0, 70.0), (340.0, 120.0)]);
            f.finish()
        }),
        ("edge-free-points", {
            let mut f = File::new();
            f.free_edge("html=1;", (40.0, 40.0), (240.0, 120.0), &[]);
            f.free_edge("html=1;", (40.0, 160.0), (240.0, 160.0), &[(140.0, 220.0)]);
            f.finish()
        }),
        ("edge-fixed-points", connected(BOX, BOX, "html=1;exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0.5;entryY=0;entryDx=0;entryDy=0;")),
        ("edge-rotated-target", connected(BOX, "rounded=0;whiteSpace=wrap;html=1;rotation=30;", "html=1;")),
        ("edge-perimeter-spacing", connected(BOX, ellipse, "html=1;sourcePerimeterSpacing=6;targetPerimeterSpacing=10;")),
        ("edge-dashed", connected(BOX, BOX, "html=1;dashed=1;")),
        ("edge-stroke", connected(BOX, BOX, "html=1;strokeWidth=3;strokeColor=#b85450;")),
        ("edge-no-arrow", connected(BOX, BOX, "html=1;endArrow=none;")),
        // Arrowheads
        ("arrow-classic", arrow("html=1;endArrow=classic;")),
        ("arrow-block", arrow("html=1;endArrow=block;")),
        ("arrow-open", arrow("html=1;endArrow=open;")),
        ("arrow-oval", arrow("html=1;endArrow=oval;")),
        ("arrow-diamond", arrow("html=1;endArrow=diamond;")),
        ("arrow-thin", arrow("html=1;endArrow=classicThin;startArrow=diamondThin;")),
        ("arrow-both-ends", arrow("html=1;endArrow=block;startArrow=classic;")),
        ("arrow-unfilled", arrow("html=1;endArrow=block;endFill=0;startArrow=oval;startFill=0;")),
        ("arrow-large", arrow("html=1;endArrow=block;endSize=12;strokeWidth=2;")),
        // Text
        ("text-center", labelled("Label", BOX, 120.0, 60.0)),
        ("text-two-words", labelled("Hello world", BOX, 120.0, 60.0)),
        ("text-align-left-top", labelled("Top left", "rounded=0;whiteSpace=wrap;html=1;align=left;verticalAlign=top;", 160.0, 80.0)),
        ("text-align-right-bottom", labelled("Bottom right", "rounded=0;whiteSpace=wrap;html=1;align=right;verticalAlign=bottom;", 160.0, 80.0)),
        ("text-wrap", labelled("The quick brown fox jumps over the lazy dog", BOX, 120.0, 80.0)),
        ("text-wrap-left", labelled("The quick brown fox jumps over the lazy dog", "rounded=0;whiteSpace=wrap;html=1;align=left;", 120.0, 80.0)),
        ("text-no-wrap", labelled("Wider than the box it is in", "rounded=0;html=1;", 80.0, 40.0)),
        ("text-line-break", labelled("First line<br>Second line", BOX, 140.0, 60.0)),
        ("text-bold", labelled("Bold label", "rounded=0;whiteSpace=wrap;html=1;fontStyle=1;", 120.0, 60.0)),
        ("text-italic", labelled("Italic label", "rounded=0;whiteSpace=wrap;html=1;fontStyle=2;", 120.0, 60.0)),
        ("text-size", labelled("Big", "rounded=0;whiteSpace=wrap;html=1;fontSize=24;", 120.0, 60.0)),
        ("text-small", labelled("Small print here", "rounded=0;whiteSpace=wrap;html=1;fontSize=9;", 120.0, 60.0)),
        ("text-color", labelled("Coloured", "rounded=0;whiteSpace=wrap;html=1;fontColor=#b85450;fillColor=#f8cecc;strokeColor=#b85450;", 120.0, 60.0)),
        ("text-spacing", labelled("Spaced", "rounded=0;whiteSpace=wrap;html=1;align=left;verticalAlign=top;spacingLeft=12;spacingTop=8;", 140.0, 70.0)),
        ("text-in-ellipse", labelled("Round", ellipse, 120.0, 80.0)),
        ("text-rotated", labelled("Tilted", "rounded=0;whiteSpace=wrap;html=1;rotation=30;", 120.0, 60.0)),
        ("text-only", labelled("Just text", "text;html=1;align=center;verticalAlign=middle;whiteSpace=wrap;rounded=0;", 80.0, 30.0)),
    ];
    // Structure
    out.push(("structure-group", {
        let mut f = File::new();
        let g = f.shape("", "group", 40.0, 40.0, 240.0, 140.0);
        f.shape_in(&g, "", BOX, 0.0, 0.0, 100.0, 50.0);
        f.shape_in(&g, "", ellipse, 140.0, 80.0, 100.0, 60.0);
        f.finish()
    }));
    out.push(("structure-z-order", {
        let mut f = File::new();
        f.shape(
            "",
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;",
            40.0,
            40.0,
            120.0,
            80.0,
        );
        f.shape(
            "",
            "ellipse;whiteSpace=wrap;html=1;fillColor=#f8cecc;strokeColor=#b85450;",
            100.0,
            80.0,
            120.0,
            80.0,
        );
        f.shape(
            "",
            "rhombus;whiteSpace=wrap;html=1;fillColor=#d5e8d4;strokeColor=#82b366;",
            60.0,
            100.0,
            80.0,
            80.0,
        );
        f.finish()
    }));
    out.push(("structure-flowchart", {
        let mut f = File::new();
        let a = f.shape(
            "Start",
            "ellipse;whiteSpace=wrap;html=1;",
            140.0,
            20.0,
            100.0,
            50.0,
        );
        let b = f.shape("Ready?", rhombus, 140.0, 120.0, 100.0, 80.0);
        let c = f.shape("Do the work", BOX, 320.0, 130.0, 120.0, 60.0);
        let d = f.shape(
            "Done",
            "rounded=1;whiteSpace=wrap;html=1;",
            130.0,
            260.0,
            120.0,
            50.0,
        );
        f.edge("", "html=1;", &a, &b, &[]);
        f.edge("", "html=1;", &b, &c, &[]);
        f.edge("", "html=1;", &b, &d, &[]);
        f.edge("", "html=1;dashed=1;", &c, &d, &[]);
        f.finish()
    }));
    out.extend(routing_files());
    out.extend(edges::files());
    out.extend(shapes::files());
    out
}

/// Feature-tier files: small diagrams that use things real draw.io files rely on.
/// Several of these are expected to fail until the corresponding work is done; they
/// keep the reported parity honest.
pub fn feature_files() -> Vec<(&'static str, String)> {
    let default_edge = ORTH;
    vec![
        ("orthogonal-edge", {
            let mut f = File::new();
            let a = f.shape("A", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("B", BOX, 280.0, 180.0, 120.0, 60.0);
            f.edge("", default_edge, &a, &b, &[]);
            f.finish()
        }),
        ("orthogonal-edge-aligned", {
            let mut f = File::new();
            let a = f.shape("A", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("B", BOX, 280.0, 40.0, 120.0, 60.0);
            f.edge("", default_edge, &a, &b, &[]);
            f.finish()
        }),
        ("html-label", labelled("<b>Bold</b> and <i>italic</i><br><font color=\"#b85450\">red</font>", BOX, 160.0, 60.0)),
        ("edge-label", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 320.0, 40.0, 120.0, 60.0);
            f.edge("yes", "html=1;", &a, &b, &[]);
            f.finish()
        }),
        ("swimlane", {
            let mut f = File::new();
            let lane = f.shape("Lane", "swimlane;whiteSpace=wrap;html=1;startSize=23;", 40.0, 40.0, 200.0, 140.0);
            f.shape_in(&lane, "Step", BOX, 40.0, 50.0, 120.0, 60.0);
            f.finish()
        }),
        ("shadow-and-gradient", row(&[
            "rounded=1;whiteSpace=wrap;html=1;shadow=1;",
            "rounded=0;whiteSpace=wrap;html=1;fillColor=#dae8fc;gradientColor=#7ea6e0;strokeColor=#6c8ebf;",
        ])),
        ("curved-edge", {
            let mut f = File::new();
            let a = f.shape("", BOX, 40.0, 40.0, 120.0, 60.0);
            let b = f.shape("", BOX, 280.0, 200.0, 120.0, 60.0);
            f.edge("", "curved=1;html=1;", &a, &b, &[(260.0, 60.0)]);
            f.finish()
        }),
        ("rounded-polygons", row(&[
            "triangle;whiteSpace=wrap;html=1;rounded=1;",
            "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;fixedSize=1;rounded=1;",
        ])),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_files_are_well_formed() {
        let mut files = unit_files();
        files.extend(feature_files());
        let mut names: Vec<_> = files.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before);
        for (name, xml) in &files {
            assert!(xml.starts_with("<mxfile"), "{name}");
            assert!(xml.contains("<mxCell id=\"1\" parent=\"0\"/>"), "{name}");
            assert_eq!(
                xml.matches("<mxCell").count(),
                xml.matches("</mxCell>").count() + 2,
                "{name}"
            );
        }
    }

    #[test]
    fn labels_and_styles_are_escaped() {
        let xml = labelled("a<br>b & \"c\"", BOX, 10.0, 10.0);
        assert!(xml.contains("value=\"a&lt;br&gt;b &amp; &quot;c&quot;\""));
    }
}
