//! The document model (docs/specs/03-document-model.md).
//!
//! This crate is the plain-data form of a document: what the importer produces, what
//! the scene builder and the exporter read, and what an editable replica
//! (`diagrove-replica`) keeps up to date as operations are applied. Elements are stored
//! in document order, which is also z-order. Everything the importer does not
//! interpret is kept in passthrough bags so the exporter can reproduce it.
//!
//! Element IDs are unique within a page, not across a document: every `.drawio` page
//! has its own cells `0` and `1`.

pub mod order;
mod tree;

pub use tree::Invalid;

use std::collections::HashMap;

use diagrove_geom::{Point, Rect};
use diagrove_style::Style;

/// Uninterpreted source attributes, in source order.
pub type Passthrough = Vec<(String, String)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub pages: Vec<Page>,
    pub passthrough: Passthrough,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub settings: PageSettings,
    /// ID of the root element (draw.io cell `0`).
    pub root: Option<String>,
    elements: Vec<Element>,
    index: HashMap<String, usize>,
    pub passthrough: Passthrough,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(default, deny_unknown_fields))]
pub struct PageSettings {
    pub page_width: Option<f64>,
    pub page_height: Option<f64>,
    pub background: Option<String>,
    pub grid: bool,
    pub shadow: bool,
    pub math: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ElementKind {
    /// The root or a layer: has neither `vertex` nor `edge` set.
    Structural,
    Shape,
    Edge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: String,
    pub parent: Option<String>,
    pub kind: ElementKind,
    /// The label source: plain text, or HTML when the style has `html=1`.
    pub label: String,
    pub style: Style,
    pub geometry: Option<Geometry>,
    /// Edge terminals (element IDs).
    pub source: Option<String>,
    pub target: Option<String>,
    pub visible: bool,
    pub connectable: bool,
    pub collapsed: bool,
    /// Custom properties from a `UserObject` / `object` wrapper.
    pub metadata: Vec<(String, String)>,
    pub passthrough: Passthrough,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(default, deny_unknown_fields))]
pub struct Geometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// For shapes: `x`/`y` are fractions of the parent's size. For edges: label position.
    pub relative: bool,
    pub offset: Option<Point>,
    /// Free end points of an edge, used when a terminal is not connected.
    pub source_point: Option<Point>,
    pub target_point: Option<Point>,
    /// Edge waypoints.
    pub points: Vec<Point>,
    /// The bounds a container takes when it is collapsed or expanded again
    /// (`<mxRectangle as="alternateBounds">`): folding swaps them with `x`, `y`,
    /// `width`, `height`.
    pub alternate_bounds: Option<Rect>,
}

impl Geometry {
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

impl Page {
    pub fn new(id: String, name: String) -> Self {
        Self {
            id,
            name,
            ..Self::default()
        }
    }

    /// Appends an element. Returns `false` and ignores it if the ID already exists.
    pub fn push(&mut self, element: Element) -> bool {
        if self.index.contains_key(&element.id) {
            return false;
        }
        self.index.insert(element.id.clone(), self.elements.len());
        self.elements.push(element);
        true
    }

    /// Inserts an element at `index` in document order (clamped to the end). Returns
    /// `false` and ignores it if the ID already exists. Costs one pass over the
    /// elements after `index`.
    pub fn insert(&mut self, index: usize, element: Element) -> bool {
        if self.index.contains_key(&element.id) {
            return false;
        }
        let index = index.min(self.elements.len());
        self.elements.insert(index, element);
        self.reindex_from(index);
        true
    }

    /// Removes and returns the element `id`. Its children and the edges that refer to
    /// it are not touched: keeping the page valid is the caller's job (see
    /// [`Page::validate`]).
    pub fn remove(&mut self, id: &str) -> Option<Element> {
        let index = self.index.remove(id)?;
        let element = self.elements.remove(index);
        self.reindex_from(index);
        Some(element)
    }

    /// Replaces all elements, in the given order. Elements whose ID repeats an earlier
    /// one are dropped; the number dropped is returned.
    pub fn replace_elements(&mut self, elements: Vec<Element>) -> usize {
        self.elements.clear();
        self.index.clear();
        let mut dropped = 0;
        for element in elements {
            if !self.push(element) {
                dropped += 1;
            }
        }
        dropped
    }

    fn reindex_from(&mut self, start: usize) {
        for (i, e) in self.elements.iter().enumerate().skip(start) {
            self.index.insert(e.id.clone(), i);
        }
    }

    /// Elements in document (z) order.
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    pub fn get(&self, id: &str) -> Option<&Element> {
        self.index.get(id).map(|&i| &self.elements[i])
    }

    /// Mutable access to an element. The `id` field must not be changed through it.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Element> {
        self.index.get(id).map(|&i| &mut self.elements[i])
    }

    /// Position of `id` in document order.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    /// Direct children of `id`, in z-order.
    pub fn children<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.elements
            .iter()
            .filter(move |e| e.parent.as_deref() == Some(id))
    }

    /// Layers: the direct children of the root, in order.
    pub fn layers(&self) -> Vec<&Element> {
        match &self.root {
            Some(root) => self.children(root).collect(),
            None => Vec::new(),
        }
    }

    /// True when the element and all its ancestors are visible.
    pub fn is_effectively_visible(&self, element: &Element) -> bool {
        let mut cur = Some(element);
        let mut guard = 0;
        while let Some(e) = cur {
            if !e.visible {
                return false;
            }
            guard += 1;
            if guard > self.elements.len() {
                return false;
            }
            cur = e.parent.as_deref().and_then(|p| self.get(p));
        }
        true
    }
}
