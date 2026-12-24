//! The elements the stub writes: one page with a root, one layer and the generated
//! elements, each with its role in the property `mermaid` (06, "Roles").

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;

pub const ROOT: &str = "0";
pub const LAYER: &str = "1";

#[derive(Default)]
pub struct Out {
    pub elements: Vec<Element>,
}

impl Out {
    pub fn push(&mut self, e: Element) {
        self.elements.push(e);
    }

    pub fn page(self) -> Page {
        let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
        page.root = Some(ROOT.to_owned());
        page.push(structural(ROOT, None));
        page.push(structural(LAYER, Some(ROOT)));
        for e in self.elements {
            page.push(e);
        }
        page
    }
}

fn structural(id: &str, parent: Option<&str>) -> Element {
    Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind: ElementKind::Structural,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

fn element(
    id: &str,
    parent: Option<String>,
    kind: ElementKind,
    role: &str,
    label: &str,
    style: &str,
) -> Element {
    Element {
        id: id.to_owned(),
        parent: Some(parent.unwrap_or_else(|| LAYER.to_owned())),
        kind,
        label: label.to_owned(),
        style: Style::parse(style),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: vec![("mermaid".to_owned(), role.to_owned())],
        passthrough: Vec::new(),
    }
}

/// A shape; `rect` is relative to its parent.
pub fn shape(
    id: &str,
    parent: Option<String>,
    role: &str,
    label: &str,
    style: &str,
    rect: Rect,
) -> Element {
    let mut e = element(id, parent, ElementKind::Shape, role, label, style);
    e.geometry = Some(Geometry {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        ..Geometry::default()
    });
    e
}

/// An edge between two elements.
pub fn edge(
    id: &str,
    role: &str,
    label: &str,
    style: &str,
    source: Option<String>,
    target: Option<String>,
) -> Element {
    let mut e = element(id, None, ElementKind::Edge, role, label, style);
    e.geometry = Some(Geometry {
        relative: true,
        ..Geometry::default()
    });
    e.source = source;
    e.target = target;
    e
}

/// An edge through the points given, connected to nothing.
pub fn line(id: &str, role: &str, label: &str, style: &str, points: &[Point]) -> Element {
    let mut e = element(id, None, ElementKind::Edge, role, label, style);
    e.geometry = Some(Geometry {
        relative: true,
        source_point: points.first().copied(),
        target_point: points.last().copied(),
        points: points
            .get(1..points.len().saturating_sub(1))
            .unwrap_or(&[])
            .to_vec(),
        ..Geometry::default()
    });
    e
}
