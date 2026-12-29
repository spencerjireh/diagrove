//! `.drawio` pages as the export's input: the judge's own description of a page, its
//! writer (what the cases feed to `diagrove to-excalidraw`) and its reader (what the
//! stand-in reads with). Nothing of the product is used.

use base64::Engine as _;
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geom {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub relative: bool,
    pub source_point: Option<(f64, f64)>,
    pub target_point: Option<(f64, f64)>,
    pub points: Vec<(f64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct XCell {
    pub id: String,
    pub parent: Option<String>,
    /// The label as the file holds it (`value`, or `label` on a wrapper).
    pub label: String,
    /// Written inside `<object>` (or `<UserObject>`).
    pub wrapper: Option<&'static str>,
    /// The wrapper's attributes other than `id` and `label`.
    pub attrs: Vec<(String, String)>,
    pub style: String,
    pub vertex: bool,
    pub edge: bool,
    pub visible: bool,
    pub collapsed: bool,
    pub source: Option<String>,
    pub target: Option<String>,
    pub geom: Option<Geom>,
}

impl XCell {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct XPage {
    pub name: String,
    pub background: Option<String>,
    pub cells: Vec<XCell>,
}

impl XPage {
    /// A page with the root `0` and one layer `1`.
    pub fn new(name: &str) -> XPage {
        XPage {
            name: name.to_owned(),
            background: None,
            cells: vec![
                XCell {
                    id: "0".into(),
                    visible: true,
                    ..XCell::default()
                },
                XCell {
                    id: "1".into(),
                    parent: Some("0".into()),
                    visible: true,
                    ..XCell::default()
                },
            ],
        }
    }
}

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
            c if (c as u32) < 0x20 || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn n(v: f64) -> String {
    format!("{v}")
}

fn cell_xml(c: &XCell, out: &mut String) {
    let mut inner = String::new();
    if !c.style.is_empty() || c.vertex || c.edge {
        let _ = write!(inner, " style=\"{}\"", attr(&c.style));
    }
    if c.vertex {
        inner.push_str(" vertex=\"1\"");
    }
    if c.edge {
        inner.push_str(" edge=\"1\"");
    }
    if !c.visible {
        inner.push_str(" visible=\"0\"");
    }
    if c.collapsed {
        inner.push_str(" collapsed=\"1\"");
    }
    if let Some(p) = &c.parent {
        let _ = write!(inner, " parent=\"{}\"", attr(p));
    }
    if let Some(s) = &c.source {
        let _ = write!(inner, " source=\"{}\"", attr(s));
    }
    if let Some(t) = &c.target {
        let _ = write!(inner, " target=\"{}\"", attr(t));
    }
    let geometry = match &c.geom {
        None => String::new(),
        Some(g) => {
            let mut head = String::from("<mxGeometry");
            if !c.edge || g.x != 0.0 || g.y != 0.0 {
                let _ = write!(head, " x=\"{}\" y=\"{}\"", n(g.x), n(g.y));
            }
            if !c.edge {
                let _ = write!(head, " width=\"{}\" height=\"{}\"", n(g.w), n(g.h));
            }
            if g.relative {
                head.push_str(" relative=\"1\"");
            }
            head.push_str(" as=\"geometry\"");
            let mut body = String::new();
            if let Some(p) = g.source_point {
                let _ = write!(
                    body,
                    "<mxPoint x=\"{}\" y=\"{}\" as=\"sourcePoint\"/>",
                    n(p.0),
                    n(p.1)
                );
            }
            if let Some(p) = g.target_point {
                let _ = write!(
                    body,
                    "<mxPoint x=\"{}\" y=\"{}\" as=\"targetPoint\"/>",
                    n(p.0),
                    n(p.1)
                );
            }
            if !g.points.is_empty() {
                body.push_str("<Array as=\"points\">");
                for p in &g.points {
                    let _ = write!(body, "<mxPoint x=\"{}\" y=\"{}\"/>", n(p.0), n(p.1));
                }
                body.push_str("</Array>");
            }
            if body.is_empty() {
                format!("{head}/>")
            } else {
                format!("{head}>{body}</mxGeometry>")
            }
        }
    };
    let close = |inner: &str| {
        if geometry.is_empty() {
            format!("<mxCell{inner}/>")
        } else {
            format!("<mxCell{inner}>{geometry}</mxCell>")
        }
    };
    match c.wrapper {
        Some(tag) => {
            let mut attrs = format!(" label=\"{}\"", attr(&c.label));
            for (k, v) in &c.attrs {
                let _ = write!(attrs, " {k}=\"{}\"", attr(v));
            }
            let _ = writeln!(
                out,
                "<{tag}{attrs} id=\"{}\">{}</{tag}>",
                attr(&c.id),
                close(&inner)
            );
        }
        None => {
            let value = if c.label.is_empty() && !c.vertex && !c.edge {
                String::new()
            } else {
                format!(" value=\"{}\"", attr(&c.label))
            };
            let _ = writeln!(
                out,
                "{}",
                close(&format!(" id=\"{}\"{value}{inner}", attr(&c.id)))
            );
        }
    }
}

/// The `<mxGraphModel>` of one page.
pub fn model_xml(page: &XPage) -> String {
    let mut root = String::new();
    for c in &page.cells {
        cell_xml(c, &mut root);
    }
    let background = page
        .background
        .as_ref()
        .map_or_else(String::new, |b| format!(" background=\"{}\"", attr(b)));
    format!("<mxGraphModel dx=\"800\" dy=\"600\" grid=\"1\" gridSize=\"10\"{background}><root>\n{root}</root></mxGraphModel>")
}

/// `encodeURIComponent`.
fn percent(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// A page's content as draw.io compresses it: URI-encoded, deflated, base64.
pub fn compress(xml: &str) -> String {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(percent(xml).as_bytes());
    base64::engine::general_purpose::STANDARD.encode(e.finish().unwrap_or_default())
}

/// A `.drawio` file of these pages; `compressed`: page content as draw.io compresses it.
pub fn file_with(pages: &[XPage], compressed: bool) -> String {
    let mut out = String::from("<mxfile host=\"judge\">\n");
    for (i, p) in pages.iter().enumerate() {
        let body = model_xml(p);
        let body = if compressed { compress(&body) } else { body };
        let _ = writeln!(
            out,
            "<diagram id=\"page-{}\" name=\"{}\">{body}</diagram>",
            i + 1,
            attr(&p.name)
        );
    }
    out.push_str("</mxfile>\n");
    out
}

pub fn file(pages: &[XPage]) -> String {
    file_with(pages, false)
}

fn unpercent(text: &str) -> Result<String, String> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or("a broken % escape in a compressed page")?;
            out.push(hex);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "a compressed page is not UTF-8".to_owned())
}

fn decompress(text: &str) -> Result<String, String> {
    let packed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(packed)
        .map_err(|_| "a page is neither inline XML nor base64".to_owned())?;
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(bytes.as_slice())
        .take(64 * 1024 * 1024)
        .read_to_end(&mut out)
        .map_err(|_| "a compressed page does not inflate".to_owned())?;
    unpercent(std::str::from_utf8(&out).map_err(|_| "a compressed page is not text".to_owned())?)
}

fn number(n: roxmltree::Node, key: &str) -> f64 {
    n.attribute(key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

fn point(n: roxmltree::Node) -> (f64, f64) {
    (number(n, "x"), number(n, "y"))
}

fn page_of(name: &str, model: roxmltree::Node) -> Result<XPage, String> {
    if model.tag_name().name() != "mxGraphModel" {
        return Err("a page without mxGraphModel".to_owned());
    }
    let root = model
        .children()
        .find(|n| n.tag_name().name() == "root")
        .ok_or("mxGraphModel has no root")?;
    let mut cells = Vec::new();
    for n in root.children().filter(roxmltree::Node::is_element) {
        let (wrapper, cell) = match n.tag_name().name() {
            "mxCell" => (None, n),
            tag @ ("object" | "UserObject") => {
                let Some(cell) = n.children().find(|c| c.tag_name().name() == "mxCell") else {
                    continue;
                };
                (Some((tag, n)), cell)
            }
            _ => continue,
        };
        let Some(id) = wrapper
            .and_then(|(_, w)| w.attribute("id"))
            .or_else(|| cell.attribute("id"))
        else {
            continue;
        };
        let mut out = XCell {
            id: id.to_owned(),
            parent: cell.attribute("parent").map(str::to_owned),
            style: cell.attribute("style").unwrap_or_default().to_owned(),
            vertex: cell.attribute("vertex") == Some("1"),
            edge: cell.attribute("edge") == Some("1"),
            visible: cell.attribute("visible") != Some("0"),
            collapsed: cell.attribute("collapsed") == Some("1"),
            source: cell.attribute("source").map(str::to_owned),
            target: cell.attribute("target").map(str::to_owned),
            ..XCell::default()
        };
        match wrapper {
            Some((tag, w)) => {
                out.wrapper = Some(if tag == "object" {
                    "object"
                } else {
                    "UserObject"
                });
                out.label = w.attribute("label").unwrap_or_default().to_owned();
                for a in w.attributes() {
                    if !matches!(a.name(), "id" | "label") {
                        out.attrs.push((a.name().to_owned(), a.value().to_owned()));
                    }
                }
            }
            None => out.label = cell.attribute("value").unwrap_or_default().to_owned(),
        }
        if let Some(g) = cell
            .children()
            .find(|c| c.tag_name().name() == "mxGeometry")
        {
            let mut geom = Geom {
                x: number(g, "x"),
                y: number(g, "y"),
                w: number(g, "width"),
                h: number(g, "height"),
                relative: g.attribute("relative") == Some("1"),
                ..Geom::default()
            };
            for c in g.children().filter(roxmltree::Node::is_element) {
                match (c.tag_name().name(), c.attribute("as")) {
                    ("mxPoint", Some("sourcePoint")) => geom.source_point = Some(point(c)),
                    ("mxPoint", Some("targetPoint")) => geom.target_point = Some(point(c)),
                    ("Array", Some("points")) => {
                        geom.points = c
                            .children()
                            .filter(|p| p.tag_name().name() == "mxPoint")
                            .map(point)
                            .collect();
                    }
                    _ => {}
                }
            }
            out.geom = Some(geom);
        }
        cells.push(out);
    }
    Ok(XPage {
        name: name.to_owned(),
        background: model.attribute("background").map(str::to_owned),
        cells,
    })
}

/// The pages of a `.drawio` file.
pub fn read(bytes: &[u8]) -> Result<Vec<XPage>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8".to_owned())?;
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("the file is not XML: {e}"))?;
    let file = doc.root_element();
    if file.tag_name().name() != "mxfile" {
        return Err(format!(
            "the root element is {}, not mxfile",
            file.tag_name().name()
        ));
    }
    let mut pages = Vec::new();
    for d in file.children().filter(|n| n.tag_name().name() == "diagram") {
        let name = d.attribute("name").unwrap_or_default();
        match d.children().find(roxmltree::Node::is_element) {
            Some(model) => pages.push(page_of(name, model)?),
            None => {
                let inner = decompress(d.text().unwrap_or_default())?;
                let doc = roxmltree::Document::parse(&inner)
                    .map_err(|e| format!("a compressed page is not XML: {e}"))?;
                pages.push(page_of(name, doc.root_element())?);
            }
        }
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back() {
        let mut page = XPage::new("One");
        page.background = Some("#ABCDEF".into());
        page.cells.push(XCell {
            id: "a \"b\" <c>".into(),
            parent: Some("1".into()),
            label: "x\ty\nz &amp; <b>w</b>\u{7f}".into(),
            wrapper: Some("object"),
            attrs: vec![("excalidrawId".into(), "e&1".into())],
            style: "ellipse;html=1;image=data:image/png,AA==".into(),
            vertex: true,
            visible: true,
            geom: Some(Geom {
                x: -1.125,
                y: 2.0,
                w: 30.5,
                h: 4.0,
                ..Geom::default()
            }),
            ..XCell::default()
        });
        page.cells.push(XCell {
            id: "e".into(),
            parent: Some("1".into()),
            style: "endArrow=none".into(),
            edge: true,
            visible: false,
            collapsed: true,
            source: Some("a \"b\" <c>".into()),
            geom: Some(Geom {
                relative: true,
                target_point: Some((5.0, 6.5)),
                points: vec![(1.0, 2.0), (3.0, 4.0)],
                ..Geom::default()
            }),
            ..XCell::default()
        });
        let pages = vec![page, XPage::new("Two")];
        for compressed in [false, true] {
            let text = file_with(&pages, compressed);
            assert_eq!(read(text.as_bytes()).expect("reads"), pages);
        }
    }
}
