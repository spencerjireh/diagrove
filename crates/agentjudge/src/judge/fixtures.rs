//! The documents the cases start from, written here as `.drawio` text (no
//! file is taken from anywhere: licensing rule R4), and the operations they
//! send, written as JSON in the form of 03 "JSON form".

use serde_json::{json, Value};

/// Text as an XML attribute value.
pub fn xml(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            c => out.push(c),
        }
    }
    out
}

/// A layer under the root `0`.
pub fn layer(id: &str, name: Option<&str>, visible: bool) -> String {
    let mut out = format!("<mxCell id=\"{}\"", xml(id));
    if let Some(n) = name {
        out.push_str(&format!(" value=\"{}\"", xml(n)));
    }
    if !visible {
        out.push_str(" visible=\"0\"");
    }
    out.push_str(" parent=\"0\"/>");
    out
}

/// A shape; `more` is extra attributes of the cell (` visible="0"`).
pub fn shape_with(
    id: &str,
    label: &str,
    style: &str,
    parent: &str,
    at: (f64, f64, f64, f64),
    more: &str,
) -> String {
    format!(
        "<mxCell id=\"{}\" value=\"{}\" style=\"{}\" vertex=\"1\"{more} parent=\"{}\">\
<mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/></mxCell>",
        xml(id),
        xml(label),
        xml(style),
        xml(parent),
        at.0,
        at.1,
        at.2,
        at.3
    )
}

pub fn shape(id: &str, label: &str, style: &str, parent: &str, at: (f64, f64, f64, f64)) -> String {
    shape_with(id, label, style, parent, at, "")
}

/// An edge; `inner` is what goes inside its geometry (points).
pub fn edge(
    id: &str,
    label: &str,
    style: &str,
    parent: &str,
    source: Option<&str>,
    target: Option<&str>,
    inner: &str,
) -> String {
    let mut out = format!(
        "<mxCell id=\"{}\" value=\"{}\" style=\"{}\" edge=\"1\" parent=\"{}\"",
        xml(id),
        xml(label),
        xml(style),
        xml(parent)
    );
    if let Some(s) = source {
        out.push_str(&format!(" source=\"{}\"", xml(s)));
    }
    if let Some(t) = target {
        out.push_str(&format!(" target=\"{}\"", xml(t)));
    }
    out.push_str(&format!(
        "><mxGeometry relative=\"1\" as=\"geometry\">{inner}</mxGeometry></mxCell>"
    ));
    out
}

pub fn source_point(x: f64, y: f64) -> String {
    format!("<mxPoint x=\"{x}\" y=\"{y}\" as=\"sourcePoint\"/>")
}

pub fn target_point(x: f64, y: f64) -> String {
    format!("<mxPoint x=\"{x}\" y=\"{y}\" as=\"targetPoint\"/>")
}

pub fn waypoints(points: &[(f64, f64)]) -> String {
    let inner: String = points
        .iter()
        .map(|(x, y)| format!("<mxPoint x=\"{x}\" y=\"{y}\"/>"))
        .collect();
    format!("<Array as=\"points\">{inner}</Array>")
}

/// A label cell on an edge.
pub fn edge_label(id: &str, label: &str, edge: &str) -> String {
    format!(
        "<mxCell id=\"{}\" value=\"{}\" style=\"edgeLabel;html=1;align=center;verticalAlign=middle;resizable=0;points=[];\" vertex=\"1\" connectable=\"0\" parent=\"{}\">\
<mxGeometry relative=\"1\" as=\"geometry\"><mxPoint as=\"offset\"/></mxGeometry></mxCell>",
        xml(id),
        xml(label),
        xml(edge)
    )
}

/// A page with the root `0`; `cells` holds its layers and elements.
pub fn page(key: &str, name: &str, cells: &str) -> String {
    format!(
        "<diagram id=\"{}\" name=\"{}\"><mxGraphModel><root><mxCell id=\"0\"/>{cells}</root></mxGraphModel></diagram>",
        xml(key),
        xml(name)
    )
}

pub fn file(pages: &[String]) -> Vec<u8> {
    format!("<mxfile>{}</mxfile>", pages.concat()).into_bytes()
}

pub const BOX_STYLE: &str = "rounded=1;whiteSpace=wrap;html=1;";
pub const EDGE_STYLE: &str = "endArrow=classic;html=1;";

/// Three pages. `p1`: shapes `a` and `b` and the edge `e` between them;
/// `p2`: the shape `c`; `p3`: empty.
pub fn basic() -> Vec<u8> {
    file(&[
        page(
            "p1",
            "Page-1",
            &[
                layer("1", None, true),
                shape("a", "A", BOX_STYLE, "1", (40.0, 40.0, 120.0, 60.0)),
                shape("b", "B", BOX_STYLE, "1", (300.0, 40.0, 120.0, 60.0)),
                edge("e", "", EDGE_STYLE, "1", Some("a"), Some("b"), ""),
            ]
            .concat(),
        ),
        page(
            "p2",
            "Second",
            &[
                layer("1", None, true),
                shape("c", "C", BOX_STYLE, "1", (40.0, 40.0, 200.0, 100.0)),
            ]
            .concat(),
        ),
        page("p3", "Empty", &layer("1", None, true)),
    ])
}

/// The document the batch cases edit. `p1`: `a`, `b`, `c`, the edge `e1`
/// from `a` to `b` with the label cell `label1`, and the group `group1`
/// holding `d`; `p2`: the shape `z`.
pub fn work() -> Vec<u8> {
    file(&[
        page(
            "p1",
            "Page-1",
            &[
                layer("1", None, true),
                shape("a", "Start", BOX_STYLE, "1", (40.0, 40.0, 120.0, 60.0)),
                shape(
                    "b",
                    "B",
                    "whiteSpace=wrap;html=1;",
                    "1",
                    (300.0, 40.0, 120.0, 60.0),
                ),
                shape(
                    "c",
                    "C",
                    "whiteSpace=wrap;html=1;",
                    "1",
                    (40.0, 200.0, 120.0, 60.0),
                ),
                edge("e1", "", EDGE_STYLE, "1", Some("a"), Some("b"), ""),
                edge_label("label1", "yes", "e1"),
                shape("group1", "", "group", "1", (300.0, 200.0, 200.0, 150.0)),
                shape(
                    "d",
                    "D",
                    "whiteSpace=wrap;html=1;",
                    "group1",
                    (20.0, 20.0, 80.0, 40.0),
                ),
            ]
            .concat(),
        ),
        page(
            "p2",
            "Second",
            &[
                layer("1", None, true),
                shape("z", "Z", BOX_STYLE, "1", (40.0, 40.0, 120.0, 60.0)),
            ]
            .concat(),
        ),
    ])
}

/// A page `p1` with one layer `1` holding these shapes `(id, width, height)`
/// scattered about, and these edges `(id, source, target)`, each with a
/// waypoint.
pub fn graph(nodes: &[(&str, f64, f64)], edges: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut cells = layer("1", None, true);
    for (i, (id, w, h)) in nodes.iter().enumerate() {
        let x = 120.0 + ((i * 137) % 400) as f64;
        let y = 90.0 + ((i * 89) % 300) as f64;
        cells.push_str(&shape(
            id,
            &format!("Node {id}"),
            BOX_STYLE,
            "1",
            (x, y, *w, *h),
        ));
    }
    for (id, s, t) in edges {
        cells.push_str(&edge(
            id,
            "",
            EDGE_STYLE,
            "1",
            Some(s),
            Some(t),
            &waypoints(&[(15.0, 25.0)]),
        ));
    }
    file(&[page("p1", "Graph", &cells)])
}

// Operations, as JSON (03 "JSON form").

pub fn op_shape(
    page: &str,
    id: &str,
    parent: &str,
    label: &str,
    style: &str,
    at: (f64, f64, f64, f64),
) -> Value {
    json!({"CreateElement": {"page": page, "id": id, "parent": parent, "init": {
        "kind": "Shape", "label": label, "style": style,
        "geometry": {"x": at.0, "y": at.1, "width": at.2, "height": at.3},
    }}})
}

pub fn op_edge(page: &str, id: Option<&str>, parent: &str, source: &str, target: &str) -> Value {
    json!({"CreateElement": {"page": page, "id": id, "parent": parent, "init": {
        "kind": "Edge", "style": EDGE_STYLE, "geometry": {"relative": true},
        "source": source, "target": target,
    }}})
}

pub fn op_move(page: &str, id: &str, x: f64, y: f64) -> Value {
    json!({"Move": {"page": page, "id": id, "to": {"x": x, "y": y}}})
}

pub fn op_label(page: &str, id: &str, text: &str) -> Value {
    json!({"SetLabel": {"page": page, "id": id, "text": text}})
}
