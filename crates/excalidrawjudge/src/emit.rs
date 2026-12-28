//! The stand-in's `.drawio` file: one page, inline XML, cells wrapped in `object`.

use crate::fault::Faulty;
use crate::model::{Cell, Page};
use std::fmt::Write as _;

/// A text as an XML attribute value.
pub fn attr(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c if (c as u32) < 0x20 || matches!(c, '\u{fffe}' | '\u{ffff}') => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

fn style(cell: &Cell) -> String {
    let mut out = String::new();
    for (k, v) in &cell.style {
        match v {
            Some(v) => {
                let _ = write!(out, "{k}={v};");
            }
            None => {
                let _ = write!(out, "{k};");
            }
        }
    }
    if out == "group;" {
        out.pop();
    }
    out
}

fn cell_xml(cell: &Cell, fault: Faulty, out: &mut String) {
    let mut inner = String::new();
    let _ = write!(inner, " style=\"{}\"", attr(&style(cell)));
    let _ = write!(
        inner,
        " {}=\"1\"",
        if cell.edge { "edge" } else { "vertex" }
    );
    if cell.of.is_none() && !fault.on("group-connectable") {
        inner.push_str(" connectable=\"0\"");
    }
    let _ = write!(inner, " parent=\"{}\"", attr(&cell.parent));
    if let Some(s) = &cell.source {
        let _ = write!(inner, " source=\"{}\"", attr(s));
    }
    if let Some(t) = &cell.target {
        let _ = write!(inner, " target=\"{}\"", attr(t));
    }
    let geometry = if cell.edge {
        let n = cell.points.len();
        let point = |p: &(String, String), role: &str| {
            format!("<mxPoint x=\"{}\" y=\"{}\"{role}/>", p.0, p.1)
        };
        let mut g = String::from("<mxGeometry relative=\"1\" as=\"geometry\">");
        if n >= 2 {
            g.push_str(&point(&cell.points[0], " as=\"sourcePoint\""));
            g.push_str(&point(&cell.points[n - 1], " as=\"targetPoint\""));
            if n > 2 {
                g.push_str("<Array as=\"points\">");
                for p in &cell.points[1..n - 1] {
                    g.push_str(&point(p, ""));
                }
                g.push_str("</Array>");
            }
        }
        g.push_str("</mxGeometry>");
        g
    } else {
        format!(
            "<mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/>",
            cell.bbox[0], cell.bbox[1], cell.bbox[2], cell.bbox[3]
        )
    };
    let label = if fault.on("holds-xml-raw") {
        cell.label.replace('"', "&quot;")
    } else {
        attr(&cell.label)
    };
    match &cell.of {
        Some(of) if !fault.on("plain-cells") => {
            let id_name = if fault.on("id-attribute-name") {
                "excalidrawid"
            } else {
                "excalidrawId"
            };
            let mut attrs = format!(" label=\"{label}\" {id_name}=\"{}\"", attr(&of.id));
            let seed = of
                .seed
                .as_ref()
                .map_or_else(String::new, |s| format!(" excalidrawSeed=\"{}\"", attr(s)));
            let link = of
                .link
                .as_ref()
                .map_or_else(String::new, |l| format!(" link=\"{}\"", attr(l)));
            if fault.on("seed-after-link") {
                attrs.push_str(&link);
                attrs.push_str(&seed);
            } else {
                attrs.push_str(&seed);
                attrs.push_str(&link);
            }
            let _ = writeln!(
                out,
                "        <object{attrs} id=\"{}\"><mxCell{inner}>{geometry}</mxCell></object>",
                attr(&cell.id)
            );
        }
        _ => {
            let _ = writeln!(
                out,
                "        <mxCell id=\"{}\" value=\"{label}\"{inner}>{geometry}</mxCell>",
                attr(&cell.id)
            );
        }
    }
}

/// The file. `stamp`: text that differs from run to run, under a fault.
pub fn file(page: &Page, fault: Faulty, host: &str, stamp: Option<&str>) -> String {
    let mut root = String::from("        <mxCell id=\"0\"/>\n");
    if !fault.on("layer-missing") {
        root.push_str("        <mxCell id=\"1\" parent=\"0\"/>\n");
    }
    for c in &page.cells {
        cell_xml(c, fault, &mut root);
    }
    let background = page
        .background
        .as_ref()
        .map_or_else(String::new, |b| format!(" background=\"{}\"", attr(b)));
    let name = if fault.on("page-name") {
        "Page 1"
    } else {
        "Page-1"
    };
    let stamp = stamp.map_or_else(String::new, |s| format!(" modified=\"{s}\""));
    let mut out =
        format!("<mxfile host=\"{host}\"{stamp}>\n  <diagram name=\"{name}\" id=\"page-1\">\n");
    if fault.on("compressed-page") {
        let packed = crate::forms::base64(&crate::forms::zlib(root.as_bytes()));
        let _ = writeln!(out, "{packed}");
    } else {
        let _ = write!(
            out,
            "    <mxGraphModel grid=\"1\" gridSize=\"10\" page=\"0\"{background}>\n      <root>\n{root}      </root>\n    </mxGraphModel>\n"
        );
    }
    out.push_str("  </diagram>\n");
    if fault.on("two-pages") {
        out.push_str("  <diagram name=\"Page-2\" id=\"page-2\">\n    <mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel>\n  </diagram>\n");
    }
    out.push_str("</mxfile>\n");
    out
}
