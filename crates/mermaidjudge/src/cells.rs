//! A `.drawio` file as its cells, read and written by the judge itself.
//!
//! M4 (live blocks) judges what `diagrove-compat-drawio` does with a block on reading
//! and writing, so the judge and its reference stub cannot read those files through
//! that crate: this is a plain reader of the XML (through `roxmltree`) and a plain
//! writer. It reads uncompressed pages, which is what Diagrove writes for a page that
//! was given to it uncompressed (04, "File format").

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Geo {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub relative: bool,
    pub offset: Option<P>,
    pub source_point: Option<P>,
    pub target_point: Option<P>,
    pub points: Vec<P>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Structural,
    Shape,
    Edge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub id: String,
    pub parent: Option<String>,
    pub label: String,
    pub style: String,
    pub kind: Kind,
    pub source: Option<String>,
    pub target: Option<String>,
    pub visible: bool,
    pub connectable: bool,
    pub collapsed: bool,
    /// The custom properties (the attributes of the `object` wrapper other than `id`
    /// and `label`), in the order they are written.
    pub props: Vec<(String, String)>,
    pub geo: Option<Geo>,
}

impl Cell {
    pub fn new(id: &str, parent: Option<&str>, kind: Kind) -> Cell {
        Cell {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            label: String::new(),
            style: String::new(),
            kind,
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            props: Vec::new(),
            geo: None,
        }
    }

    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The role of a generated element, or `block` for a live block (06, "Roles").
    pub fn role(&self) -> Option<&str> {
        self.prop("mermaid")
    }

    pub fn is_block(&self) -> bool {
        self.kind == Kind::Shape && self.role() == Some("block")
    }
}

/// The first page of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// The page's key (the `id` of its `<diagram>`).
    pub key: String,
    pub name: String,
    pub pages: usize,
    pub cells: Vec<Cell>,
    /// IDs that more than one cell of the page has, and cells without one.
    pub repeated: Vec<String>,
}

impl File {
    pub fn new(cells: Vec<Cell>) -> File {
        File {
            key: "p1".to_owned(),
            name: "Page-1".to_owned(),
            pages: 1,
            cells,
            repeated: Vec::new(),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Cell> {
        self.cells.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Cell> {
        self.cells.iter_mut().find(|c| c.id == id)
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.cells.iter().position(|c| c.id == id)
    }

    /// The children of a cell, in the order of the file (which is their order).
    pub fn children(&self, id: &str) -> Vec<&Cell> {
        self.cells
            .iter()
            .filter(|c| c.parent.as_deref() == Some(id))
            .collect()
    }

    /// Each cell's children, by the parent's ID.
    pub fn tree(&self) -> BTreeMap<&str, Vec<&Cell>> {
        let mut kids: BTreeMap<&str, Vec<&Cell>> = BTreeMap::new();
        for c in &self.cells {
            if let Some(p) = &c.parent {
                kids.entry(p.as_str()).or_default().push(c);
            }
        }
        kids
    }

    /// Every cell below `id`, at any depth.
    pub fn below(&self, id: &str) -> BTreeSet<String> {
        let kids = self.tree();
        let mut found: BTreeSet<String> = BTreeSet::new();
        let mut work = vec![id];
        while let Some(at) = work.pop() {
            for c in kids.get(at).map(Vec::as_slice).unwrap_or_default() {
                if c.id != id && found.insert(c.id.clone()) {
                    work.push(c.id.as_str());
                }
            }
        }
        found
    }

    /// The default layer: the first cell whose parent is a cell without a parent.
    pub fn layer(&self) -> Option<&Cell> {
        let root = self.cells.iter().find(|c| c.parent.is_none())?;
        self.cells
            .iter()
            .find(|c| c.parent.as_deref() == Some(root.id.as_str()))
    }
}

fn number(text: Option<&str>) -> f64 {
    text.and_then(|t| t.trim().parse().ok()).unwrap_or(0.0)
}

fn point(node: roxmltree::Node) -> P {
    P {
        x: number(node.attribute("x")),
        y: number(node.attribute("y")),
    }
}

fn geometry(node: roxmltree::Node) -> Geo {
    let mut g = Geo {
        x: number(node.attribute("x")),
        y: number(node.attribute("y")),
        w: number(node.attribute("width")),
        h: number(node.attribute("height")),
        relative: node.attribute("relative") == Some("1"),
        ..Geo::default()
    };
    for child in node.children().filter(roxmltree::Node::is_element) {
        match (child.tag_name().name(), child.attribute("as")) {
            ("mxPoint", Some("offset")) => g.offset = Some(point(child)),
            ("mxPoint", Some("sourcePoint")) => g.source_point = Some(point(child)),
            ("mxPoint", Some("targetPoint")) => g.target_point = Some(point(child)),
            ("Array", Some("points")) => {
                g.points = child
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "mxPoint")
                    .map(point)
                    .collect();
            }
            _ => {}
        }
    }
    g
}

fn cell(wrapper: Option<roxmltree::Node>, node: roxmltree::Node) -> Cell {
    let own = |name: &str| node.attribute(name).map(str::to_owned);
    let mut props = Vec::new();
    let mut id = own("id").unwrap_or_default();
    let mut label = own("value").unwrap_or_default();
    if let Some(w) = wrapper {
        for a in w.attributes() {
            match a.name() {
                "id" => id = a.value().to_owned(),
                "label" => label = a.value().to_owned(),
                name => props.push((name.to_owned(), a.value().to_owned())),
            }
        }
    }
    let kind = if node.attribute("vertex") == Some("1") {
        Kind::Shape
    } else if node.attribute("edge") == Some("1") {
        Kind::Edge
    } else {
        Kind::Structural
    };
    Cell {
        id,
        parent: own("parent"),
        label,
        style: own("style").unwrap_or_default(),
        kind,
        source: own("source"),
        target: own("target"),
        visible: node.attribute("visible") != Some("0"),
        connectable: node.attribute("connectable") != Some("0"),
        collapsed: node.attribute("collapsed") == Some("1"),
        props,
        geo: node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "mxGeometry")
            .map(geometry),
    }
}

pub fn read(bytes: &[u8]) -> Result<File, String> {
    read_page(bytes, 1)
}

/// How many pages a file has.
pub fn pages(bytes: &[u8]) -> Result<usize, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8".to_owned())?;
    let options = roxmltree::ParsingOptions {
        nodes_limit: u32::MAX,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| format!("the file is not XML: {e}"))?;
    let top = doc.root_element();
    match top.tag_name().name() {
        "mxGraphModel" => Ok(1),
        "mxfile" => Ok(top
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "diagram")
            .count()),
        other => Err(format!("the file's root is <{other}>")),
    }
}

/// Page `number` of a file, counting from 1.
pub fn read_page(bytes: &[u8], number: usize) -> Result<File, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8".to_owned())?;
    let options = roxmltree::ParsingOptions {
        nodes_limit: u32::MAX,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| format!("the file is not XML: {e}"))?;
    let top = doc.root_element();
    let (model, key, name, pages) = match top.tag_name().name() {
        "mxGraphModel" if number == 1 => (top, String::new(), String::new(), 1),
        "mxGraphModel" => return Err(format!("no page {number} (the file has 1)")),
        "mxfile" => {
            let diagrams: Vec<roxmltree::Node> = top
                .children()
                .filter(|n| n.is_element() && n.tag_name().name() == "diagram")
                .collect();
            if diagrams.is_empty() {
                return Err("the file has no page".to_owned());
            }
            let first = *number
                .checked_sub(1)
                .and_then(|i| diagrams.get(i))
                .ok_or_else(|| format!("no page {number} (the file has {})", diagrams.len()))?;
            let model = first
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "mxGraphModel")
                .ok_or("the page is compressed or empty; the judge reads plain pages")?;
            (
                model,
                first.attribute("id").unwrap_or_default().to_owned(),
                first.attribute("name").unwrap_or_default().to_owned(),
                diagrams.len(),
            )
        }
        other => return Err(format!("the file's root is <{other}>")),
    };
    let root = model
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "root")
        .ok_or("the page has no <root>")?;
    let mut cells = Vec::new();
    let mut seen = BTreeSet::new();
    let mut repeated = Vec::new();
    for node in root.children().filter(roxmltree::Node::is_element) {
        let read = match node.tag_name().name() {
            "mxCell" => cell(None, node),
            "object" | "UserObject" => {
                match node
                    .children()
                    .find(|n| n.is_element() && n.tag_name().name() == "mxCell")
                {
                    Some(inner) => cell(Some(node), inner),
                    None => continue,
                }
            }
            _ => continue,
        };
        if read.id.is_empty() || !seen.insert(read.id.clone()) {
            repeated.push(read.id.clone());
        }
        cells.push(read);
    }
    Ok(File {
        key,
        name,
        pages,
        cells,
        repeated,
    })
}

/// An attribute value as 04 writes one ("Attribute values on write").
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#xa;"),
            '\t' => out.push_str("&#x9;"),
            '\r' => out.push_str("&#xd;"),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// What reading gives back for a value written with `escape`.
pub fn representable(value: &str) -> String {
    value
        .chars()
        .filter(|&c| {
            matches!(c, '\n' | '\t' | '\r')
                || !((c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}')
        })
        .collect()
}

fn attribute(out: &mut String, name: &str, value: &str) {
    let _ = write!(out, " {name}=\"{}\"", escape(value));
}

fn coordinate(out: &mut String, name: &str, value: f64) {
    if value != 0.0 {
        let _ = write!(out, " {name}=\"{value}\"");
    }
}

fn write_point(out: &mut String, p: P, role: Option<&str>) {
    out.push_str("<mxPoint");
    coordinate(out, "x", p.x);
    coordinate(out, "y", p.y);
    if let Some(r) = role {
        attribute(out, "as", r);
    }
    out.push_str("/>");
}

fn write_cell(out: &mut String, c: &Cell) {
    let wrapped = !c.props.is_empty();
    if wrapped {
        out.push_str("<object");
        if !c.label.is_empty() {
            attribute(out, "label", &c.label);
        }
        for (k, v) in &c.props {
            attribute(out, k, v);
        }
        attribute(out, "id", &c.id);
        out.push_str("><mxCell");
    } else {
        out.push_str("<mxCell");
        attribute(out, "id", &c.id);
        if !c.label.is_empty() {
            attribute(out, "value", &c.label);
        }
    }
    if !c.style.is_empty() {
        attribute(out, "style", &c.style);
    }
    match c.kind {
        Kind::Shape => out.push_str(" vertex=\"1\""),
        Kind::Edge => out.push_str(" edge=\"1\""),
        Kind::Structural => {}
    }
    if let Some(p) = &c.parent {
        attribute(out, "parent", p);
    }
    if let Some(s) = &c.source {
        attribute(out, "source", s);
    }
    if let Some(t) = &c.target {
        attribute(out, "target", t);
    }
    if !c.connectable {
        out.push_str(" connectable=\"0\"");
    }
    if !c.visible {
        out.push_str(" visible=\"0\"");
    }
    if c.collapsed {
        out.push_str(" collapsed=\"1\"");
    }
    match &c.geo {
        None => out.push_str("/>"),
        Some(g) => {
            out.push_str("><mxGeometry");
            coordinate(out, "x", g.x);
            coordinate(out, "y", g.y);
            coordinate(out, "width", g.w);
            coordinate(out, "height", g.h);
            if g.relative {
                out.push_str(" relative=\"1\"");
            }
            out.push_str(" as=\"geometry\"");
            let inner = g.source_point.is_some()
                || g.target_point.is_some()
                || g.offset.is_some()
                || !g.points.is_empty();
            if inner {
                out.push('>');
                if let Some(p) = g.source_point {
                    write_point(out, p, Some("sourcePoint"));
                }
                if let Some(p) = g.target_point {
                    write_point(out, p, Some("targetPoint"));
                }
                if !g.points.is_empty() {
                    out.push_str("<Array as=\"points\">");
                    for p in &g.points {
                        write_point(out, *p, None);
                    }
                    out.push_str("</Array>");
                }
                if let Some(p) = g.offset {
                    write_point(out, p, Some("offset"));
                }
                out.push_str("</mxGeometry></mxCell>");
            } else {
                out.push_str("/></mxCell>");
            }
        }
    }
    if wrapped {
        out.push_str("</object>");
    }
}

/// The file as text: one plain page, no whitespace between elements.
pub fn write(file: &File) -> String {
    write_pages(std::slice::from_ref(file))
}

/// A file of several plain pages.
pub fn write_pages(pages: &[File]) -> String {
    let mut out = String::from("<mxfile>");
    for file in pages {
        out.push_str("<diagram");
        attribute(&mut out, "id", &file.key);
        attribute(&mut out, "name", &file.name);
        out.push_str("><mxGraphModel><root>");
        for c in &file.cells {
            write_cell(&mut out, c);
        }
        out.push_str("</root></mxGraphModel></diagram>");
    }
    out.push_str("</mxfile>");
    out
}

/// A style string as its entries: `key=value`, or a bare token with no value.
pub fn style_entries(style: &str) -> Vec<(String, Option<String>)> {
    style
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|s| match s.split_once('=') {
            Some((k, v)) => (k.trim().to_owned(), Some(v.trim().to_owned())),
            None => (s.trim().to_owned(), None),
        })
        .collect()
}

pub fn style_value(style: &str, key: &str) -> Option<String> {
    style_entries(style)
        .into_iter()
        .rev()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v)
}

/// The style with `key` set to `value`: in place when it is there, else at the end.
pub fn with_style(style: &str, key: &str, value: &str) -> String {
    let mut entries = style_entries(style);
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(e) => e.1 = Some(value.to_owned()),
        None => entries.push((key.to_owned(), Some(value.to_owned()))),
    }
    let mut out = String::new();
    for (k, v) in entries {
        match v {
            Some(v) => {
                let _ = write!(out, "{k}={v};");
            }
            None => {
                let _ = write!(out, "{k};");
            }
        }
    }
    out
}

/// The font size a style gives: `fontSize`, or what the renderer uses when the
/// style has none, which is 12 for a shape and 11 for an edge (draw.io's default
/// edge style).
pub fn font_size(style: &str, kind: Kind) -> f64 {
    style_value(style, "fontSize")
        .and_then(|v| v.parse().ok())
        .unwrap_or(if kind == Kind::Edge { 11.0 } else { 12.0 })
}
