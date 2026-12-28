//! Reading the written `.drawio` file (with `roxmltree`, nothing of the product) and
//! holding it to the expected page.

use crate::model::{Cell, Page};
use crate::num;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Got {
    pub id: String,
    pub wrapped: bool,
    /// The wrapper's attributes other than `id` and `label`, in the order written.
    pub attrs: Vec<(String, String)>,
    pub label: String,
    pub style: String,
    pub vertex: bool,
    pub edge: bool,
    pub parent: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub connectable: Option<String>,
    pub bbox: [String; 4],
    pub source_point: Option<(String, String)>,
    pub target_point: Option<(String, String)>,
    pub waypoints: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct GotPage {
    pub name: String,
    pub background: Option<String>,
    pub cells: Vec<Got>,
}

fn number_attr(n: roxmltree::Node, key: &str) -> String {
    n.attribute(key).unwrap_or("0").to_owned()
}

fn point(n: roxmltree::Node) -> (String, String) {
    (number_attr(n, "x"), number_attr(n, "y"))
}

/// The one page of a written file.
pub fn read(bytes: &[u8]) -> Result<GotPage, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not UTF-8".to_owned())?;
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("the file is not XML: {e}"))?;
    let file = doc.root_element();
    if file.tag_name().name() != "mxfile" {
        return Err(format!(
            "the root element is {}, not mxfile",
            file.tag_name().name()
        ));
    }
    let pages: Vec<_> = file
        .children()
        .filter(|n| n.tag_name().name() == "diagram")
        .collect();
    if pages.len() != 1 {
        return Err(format!("{} pages, not one", pages.len()));
    }
    let page = pages[0];
    let model = page
        .children()
        .find(|n| n.tag_name().name() == "mxGraphModel")
        .ok_or("the page is not written inline (no mxGraphModel element inside diagram)")?;
    let root = model
        .children()
        .find(|n| n.tag_name().name() == "root")
        .ok_or("mxGraphModel has no root")?;
    let mut out = GotPage {
        name: page.attribute("name").unwrap_or_default().to_owned(),
        background: model
            .attribute("background")
            .filter(|b| *b != "none")
            .map(str::to_owned),
        cells: Vec::new(),
    };
    let nodes: Vec<_> = root
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    let is_cell = |n: &roxmltree::Node, id: &str, parent: Option<&str>| {
        n.tag_name().name() == "mxCell"
            && n.attribute("id") == Some(id)
            && n.attribute("parent") == parent
    };
    if !nodes.first().is_some_and(|n| is_cell(n, "0", None)) {
        return Err("the first cell is not the root cell `0`".to_owned());
    }
    if !nodes.get(1).is_some_and(|n| is_cell(n, "1", Some("0"))) {
        return Err("the second cell is not the layer `1` under `0`".to_owned());
    }
    for n in &nodes[2..] {
        let mut got = Got::default();
        let cell = match n.tag_name().name() {
            "mxCell" => {
                got.label = n.attribute("value").unwrap_or_default().to_owned();
                *n
            }
            "object" => {
                got.wrapped = true;
                got.label = n.attribute("label").unwrap_or_default().to_owned();
                for a in n.attributes() {
                    if !matches!(a.name(), "id" | "label") {
                        got.attrs.push((a.name().to_owned(), a.value().to_owned()));
                    }
                }
                n.children()
                    .find(|c| c.tag_name().name() == "mxCell")
                    .ok_or("an object without mxCell")?
            }
            other => return Err(format!("an element {other} among the cells")),
        };
        got.id = n
            .attribute("id")
            .or_else(|| cell.attribute("id"))
            .ok_or("a cell without id")?
            .to_owned();
        got.style = cell.attribute("style").unwrap_or_default().to_owned();
        got.vertex = cell.attribute("vertex") == Some("1");
        got.edge = cell.attribute("edge") == Some("1");
        got.parent = cell.attribute("parent").map(str::to_owned);
        got.source = cell.attribute("source").map(str::to_owned);
        got.target = cell.attribute("target").map(str::to_owned);
        got.connectable = cell.attribute("connectable").map(str::to_owned);
        if let Some(g) = cell
            .children()
            .find(|c| c.tag_name().name() == "mxGeometry")
        {
            got.bbox = [
                number_attr(g, "x"),
                number_attr(g, "y"),
                number_attr(g, "width"),
                number_attr(g, "height"),
            ];
            for c in g.children().filter(roxmltree::Node::is_element) {
                match (c.tag_name().name(), c.attribute("as")) {
                    ("mxPoint", Some("sourcePoint")) => got.source_point = Some(point(c)),
                    ("mxPoint", Some("targetPoint")) => got.target_point = Some(point(c)),
                    ("Array", Some("points")) => {
                        got.waypoints = c
                            .children()
                            .filter(|p| p.tag_name().name() == "mxPoint")
                            .map(point)
                            .collect();
                    }
                    _ => {}
                }
            }
        } else {
            return Err(format!("the cell {} has no mxGeometry", got.id));
        }
        out.cells.push(got);
    }
    Ok(out)
}

type Keys<'a> = BTreeMap<&'a str, Option<&'a str>>;

fn style_keys(style: &str) -> Result<Keys<'_>, String> {
    let mut out = Keys::new();
    for part in style.split(';').filter(|p| !p.is_empty()) {
        let (k, v) = match part.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (part, None),
        };
        if out.insert(k, v).is_some() {
            return Err(format!("`{k}` is in the style twice"));
        }
    }
    Ok(out)
}

fn show_style(cell: &Cell) -> String {
    cell.style
        .iter()
        .map(|(k, v)| match v {
            Some(v) => format!("{k}={}", num::show(v)),
            None => k.clone(),
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn same_style(want: &Cell, got: &Got) -> Result<(), String> {
    let keys = style_keys(&got.style)?;
    let mut problems = Vec::new();
    for (k, v) in &want.style {
        match (keys.get(k.as_str()), v) {
            (None, _) => problems.push(format!("`{k}` is missing")),
            (Some(None), None) => {}
            (Some(Some(g)), Some(w)) if num::matches(w, g) => {}
            (Some(g), w) => problems.push(format!(
                "`{k}` is {}, not {}",
                g.map_or_else(|| "a bare token".to_owned(), |g| format!("`{g}`")),
                w.as_ref().map_or_else(
                    || "a bare token".to_owned(),
                    |w| format!("`{}`", num::show(w))
                )
            )),
        }
    }
    for k in keys.keys() {
        if !want.style.iter().any(|(w, _)| w == k) {
            problems.push(format!(
                "`{k}` is not a key the contract gives this element"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "style: {} (written `{}`, expected the set `{}`)",
            problems.join("; "),
            got.style,
            show_style(want)
        ))
    }
}

fn same_points(want: &[(String, String)], got: &[(String, String)]) -> bool {
    want.len() == got.len()
        && want
            .iter()
            .zip(got)
            .all(|(w, g)| num::matches(&w.0, &g.0) && num::matches(&w.1, &g.1))
}

fn show_points(p: &[(String, String)]) -> String {
    p.iter()
        .map(|(x, y)| format!("{},{}", num::show(x), num::show(y)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn same_cell(want: &Cell, got: &Got) -> Result<(), String> {
    if got.id != want.id {
        return Err(format!("its ID is {}, not {}", got.id, want.id));
    }
    match &want.of {
        Some(of) => {
            if !got.wrapped {
                return Err("it is not wrapped in `object`".to_owned());
            }
            let mut attrs = vec![("excalidrawId".to_owned(), of.id.clone())];
            if let Some(s) = &of.seed {
                attrs.push(("excalidrawSeed".to_owned(), s.clone()));
            }
            if let Some(l) = &of.link {
                attrs.push(("link".to_owned(), l.clone()));
            }
            if got.attrs != attrs {
                return Err(format!(
                    "the object's attributes after label are {:?}, not {:?}",
                    got.attrs, attrs
                ));
            }
        }
        None => {
            if !got.attrs.is_empty() {
                return Err(format!("a group cell has the attributes {:?}", got.attrs));
            }
            if got.connectable.as_deref() != Some("0") {
                return Err("a group cell is connectable".to_owned());
            }
        }
    }
    if got.label != want.label {
        return Err(format!(
            "its label is {:?}, not {:?}",
            got.label, want.label
        ));
    }
    if want.edge && !(got.edge && !got.vertex) {
        return Err("it is not an edge".to_owned());
    }
    if !want.edge && !(got.vertex && !got.edge) {
        return Err("it is not a shape".to_owned());
    }
    same_style(want, got)?;
    if got.parent.as_deref() != Some(want.parent.as_str()) {
        return Err(format!(
            "its parent is {}, not {}",
            got.parent.as_deref().unwrap_or("missing"),
            want.parent
        ));
    }
    if got.source != want.source || got.target != want.target {
        return Err(format!(
            "its source and target are {:?} and {:?}, not {:?} and {:?}",
            got.source, got.target, want.source, want.target
        ));
    }
    if want.edge {
        let mut pts = Vec::new();
        match (&got.source_point, &got.target_point) {
            (Some(s), Some(t)) => {
                pts.push(s.clone());
                pts.extend(got.waypoints.iter().cloned());
                pts.push(t.clone());
            }
            _ => return Err("its geometry lacks a source or target point".to_owned()),
        }
        if !same_points(&want.points, &pts) {
            return Err(format!(
                "its points are {}, not {}",
                show_points(&pts),
                show_points(&want.points)
            ));
        }
    } else if !want
        .bbox
        .iter()
        .zip(&got.bbox)
        .all(|(w, g)| num::matches(w, g))
    {
        return Err(format!(
            "its geometry is {}, not {}",
            got.bbox.join(" "),
            want.bbox
                .iter()
                .map(|b| num::show(b))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    Ok(())
}

/// The first way the written page differs from the expected one.
pub fn same_page(want: &Page, got: &GotPage) -> Result<(), String> {
    if got.name != "Page-1" {
        return Err(format!("the page is named {:?}, not \"Page-1\"", got.name));
    }
    if got.background != want.background {
        return Err(format!(
            "the page background is {:?}, not {:?}",
            got.background, want.background
        ));
    }
    let name = |c: &Cell| match &c.of {
        Some(of) => format!("{} (element {:?})", c.id, of.id),
        None => format!("{} (a group)", c.id),
    };
    for (w, g) in want.cells.iter().zip(&got.cells) {
        // A cell in the wrong place reads better as an order problem.
        if let Some(of) = &w.of {
            let written = g.attrs.iter().find(|(k, _)| k == "excalidrawId");
            if written.is_some_and(|(_, v)| *v != of.id) {
                return Err(format!(
                    "cell {} is element {:?}, expected element {:?} there (order: {})",
                    g.id,
                    written.map(|(_, v)| v.as_str()).unwrap_or_default(),
                    of.id,
                    order(got)
                ));
            }
        }
        same_cell(w, g).map_err(|e| format!("cell {}: {e}", name(w)))?;
    }
    if want.cells.len() != got.cells.len() {
        return Err(format!(
            "{} cells, not {} (written: {})",
            got.cells.len(),
            want.cells.len(),
            order(got)
        ));
    }
    Ok(())
}

fn order(got: &GotPage) -> String {
    got.cells
        .iter()
        .map(|c| {
            c.attrs
                .iter()
                .find(|(k, _)| k == "excalidrawId")
                .map_or_else(|| "(group)".to_owned(), |(_, v)| v.clone())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first way the lines on standard error differ from the expected notes.
pub fn same_notes(want: &[String], stderr: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(stderr);
    if !text.is_empty() && !text.ends_with('\n') {
        return Err("standard error does not end with a line break".to_owned());
    }
    let got: Vec<&str> = text.lines().collect();
    for (i, (w, g)) in want.iter().zip(&got).enumerate() {
        if w != g {
            return Err(format!("note {} is {g:?}, not {w:?}", i + 1));
        }
    }
    if want.len() != got.len() {
        let extra = if got.len() > want.len() {
            format!("first extra: {:?}", got[want.len()])
        } else {
            format!("first missing: {:?}", want[got.len()])
        };
        return Err(format!(
            "{} lines on standard error, not {} ({extra})",
            got.len(),
            want.len()
        ));
    }
    Ok(())
}
