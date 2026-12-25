// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxGraph.js
// (removeCells, cellsRemoved, groupCells, ungroupCells, translateCell: the behaviour
// of delete, group and ungroup, now carried out by `graph.rs`) and
// src/main/webapp/mxgraph/src/util/mxUtils.js (setStyle: a key already in the
// style changes in place, a new one is appended) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: rewritten in Rust as operations on the Diagrove document model.

//! Operation semantics: each operation is validated against the current document
//! and, only if valid, written to storage. Nothing here touches the plain document;
//! it follows from storage (see `replica.rs`).

use std::collections::{HashMap, HashSet};

use diagrove_geom::{Point, Rect};
use diagrove_model::{order, Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use loro::ValueOrContainer;
use loro::{LoroDoc, LoroMap, LoroText, LoroTree, LoroValue, TreeID, TreeParentId, UpdateOptions};

use crate::graph::Graph;
use crate::ops::{ElementInit, End, Flag, Op, OpError, Place, StyleValue};
use crate::replica::Replica;
use crate::schema::{self, key, META, PAGES, SCHEMA_VERSION};

fn finite(values: &[f64]) -> Result<(), OpError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(OpError::Invalid("a number is not finite"))
    }
}

fn finite_geometry(g: &Geometry) -> Result<(), OpError> {
    finite(&[g.x, g.y, g.width, g.height])?;
    for p in g
        .points
        .iter()
        .chain(&g.offset)
        .chain(&g.source_point)
        .chain(&g.target_point)
    {
        finite(&[p.x, p.y])?;
    }
    Ok(())
}

/// `n` keys that sort after `ords[after]` (before everything for `None`) and before
/// the next larger key. `ords` is the page's sequence, in order. Never fails: with
/// keys it cannot work with (written by a broken peer) it appends at the end.
fn keys_between(ords: &[&str], after: Option<usize>, n: usize) -> Vec<String> {
    let lo = after.map(|i| ords[i]).filter(|k| order::is_valid(k));
    let start = after.map_or(0, |i| i + 1);
    let hi = ords[start..]
        .iter()
        .copied()
        .find(|k| order::is_valid(k) && lo.is_none_or(|l| *k > l));
    order::spread(lo, hi, n)
        .or_else(|| {
            let max = ords.iter().copied().filter(|k| order::is_valid(k)).max();
            order::spread(max, None, n)
        })
        .unwrap_or_else(|| order::initial(n))
}

fn set_opt(m: &LoroMap, k: &str, old: Option<&str>, new: Option<&str>) -> Result<(), OpError> {
    match new {
        Some(v) if old != new => m.insert(k, v)?,
        None if old.is_some() => m.delete(k)?,
        _ => {}
    }
    Ok(())
}

fn set_point(m: &LoroMap, k: &str, old: Option<Point>, new: Option<Point>) -> Result<(), OpError> {
    match new {
        Some(p) if old != new => m.insert(k, schema::pair(p))?,
        None if old.is_some() => m.delete(k)?,
        _ => {}
    }
    Ok(())
}

fn ensure_geometry(m: &LoroMap, e: &Element) -> Result<(), OpError> {
    if e.geometry.is_none() {
        m.insert(key::GEO, true)?;
    }
    Ok(())
}

pub(crate) fn text_of(m: &LoroMap) -> Result<LoroText, OpError> {
    match m.get(key::LABEL) {
        Some(ValueOrContainer::Container(c)) => c
            .into_text()
            .map_err(|_| OpError::Storage("label is not text".into())),
        _ => Err(OpError::Storage("record has no label".into())),
    }
}

pub(crate) fn map_of(m: &LoroMap, k: &str) -> Result<LoroMap, OpError> {
    match m.get(k) {
        Some(ValueOrContainer::Container(c)) => c
            .into_map()
            .map_err(|_| OpError::Storage(format!("{k} is not a map"))),
        _ => Err(OpError::Storage(format!("record has no {k}"))),
    }
}

fn element_from(id: &str, parent: &str, init: ElementInit) -> Element {
    Element {
        id: id.to_owned(),
        parent: Some(parent.to_owned()),
        kind: init.kind,
        label: init.label,
        style: Style::parse(&init.style),
        geometry: init.geometry,
        source: init.source,
        target: init.target,
        visible: init.visible,
        connectable: init.connectable,
        collapsed: init.collapsed,
        metadata: init.properties,
        passthrough: init.passthrough,
    }
}

/// The page keys a document gets when written: a page's key is its ID; a page with
/// no ID, or with one an earlier page already has, gets a generated key that is no
/// page's ID.
pub(crate) fn page_keys(document: &Document, peer: u64) -> Vec<String> {
    let ids: HashSet<&str> = document.pages.iter().map(|p| p.id.as_str()).collect();
    let mut used: HashSet<String> = HashSet::new();
    let mut keys = Vec::with_capacity(document.pages.len());
    for (n, page) in document.pages.iter().enumerate() {
        let mut page_key = page.id.clone();
        if page_key.is_empty() || used.contains(&page_key) {
            let mut i = n;
            loop {
                page_key = format!("{peer:x}-p{i}");
                if !used.contains(&page_key) && !ids.contains(page_key.as_str()) {
                    break;
                }
                i += 1;
            }
        }
        used.insert(page_key.clone());
        keys.push(page_key);
    }
    keys
}

/// Writes a whole document into an empty CRDT document.
pub(crate) fn write_document(doc: &LoroDoc, document: &Document, peer: u64) -> Result<(), OpError> {
    let meta = doc.get_map(META);
    meta.insert(key::SCHEMA, SCHEMA_VERSION)?;
    if !document.passthrough.is_empty() {
        meta.insert(
            key::PASSTHROUGH,
            schema::passthrough_value(&document.passthrough),
        )?;
    }
    // A file that states its page count correctly keeps stating it as pages come
    // and go; a wrong count is kept as it was.
    let n = document.pages.len().to_string();
    if document
        .passthrough
        .iter()
        .any(|(k, v)| k == "pages" && *v == n)
    {
        meta.insert(key::COUNT_PAGES, true)?;
    }
    let pages = doc.get_map(PAGES);
    let page_ords = order::initial(document.pages.len());
    for (n, (page, page_key)) in document
        .pages
        .iter()
        .zip(page_keys(document, peer))
        .enumerate()
    {
        pages.insert(&schema::stored_key(&page_key), true)?;
        let map = doc.get_map(schema::page_name(&page_key));
        map.insert(key::ID, page.id.as_str())?;
        map.insert(key::NAME, page.name.as_str())?;
        map.insert(key::ORD, page_ords[n].as_str())?;
        if let Some(root) = &page.root {
            map.insert(key::ROOT, root.as_str())?;
        }
        schema::encode_settings(&map, None, &page.settings)?;
        if !page.passthrough.is_empty() {
            map.insert(
                key::PASSTHROUGH,
                schema::passthrough_value(&page.passthrough),
            )?;
        }
        write_elements(&doc.get_tree(schema::tree_name(&page_key)), page)?;
    }
    Ok(())
}

/// Creates one tree node per element. An element whose parent names no element, or
/// whose parents form a cycle, hangs off the tree root and keeps the source parent
/// ID in its record, so the page reads back exactly as it was.
fn write_elements(tree: &LoroTree, page: &Page) -> Result<(), OpError> {
    let elements = page.elements();
    let ords = order::initial(elements.len());
    let mut nodes: Vec<Option<TreeID>> = vec![None; elements.len()];
    for (i, place) in placements(page) {
        let at = match place {
            Placement::Under(p) => TreeParentId::Node(nodes[p].expect("parents come first")),
            Placement::Top(_) => TreeParentId::Root,
        };
        let raw = match &place {
            Placement::Top(raw) => raw.as_deref(),
            Placement::Under(_) => None,
        };
        let node = tree.create(at)?;
        schema::encode(&tree.get_meta(node)?, &elements[i], &ords[i], raw)?;
        nodes[i] = Some(node);
    }
    Ok(())
}

/// Where an element of a written page sits in the tree.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Placement {
    /// Under the element with this index.
    Under(usize),
    /// At the top of the tree, with the source parent ID kept when it names no
    /// element (or closes a cycle).
    Top(Option<String>),
}

/// The tree placement of each element of `page`, by index, parents before their
/// children. An element whose parent names no element, or whose parents form a
/// cycle, hangs off the tree root and keeps the source parent ID in its record, so
/// the page reads back exactly as it was.
pub(crate) fn placements(page: &Page) -> Vec<(usize, Placement)> {
    let elements = page.elements();
    let index: HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let mut placed = vec![false; elements.len()];
    let mut out = Vec::with_capacity(elements.len());
    for start in 0..elements.len() {
        if placed[start] {
            continue;
        }
        // Walk up to the first ancestor that is placed (or has no usable parent),
        // then place back down.
        let mut chain = vec![start];
        let mut detached = false;
        loop {
            let last = chain[chain.len() - 1];
            match elements[last].parent.as_deref().map(|p| index.get(p)) {
                None => break,
                Some(None) => {
                    detached = true;
                    break;
                }
                Some(Some(&p)) => {
                    if placed[p] {
                        break;
                    }
                    if chain.contains(&p) {
                        detached = true;
                        break;
                    }
                    chain.push(p);
                }
            }
        }
        for (depth, &i) in chain.iter().enumerate().rev() {
            let e = &elements[i];
            let top = depth == chain.len() - 1;
            let parent = e
                .parent
                .as_deref()
                .and_then(|p| index.get(p))
                .copied()
                .filter(|&p| placed[p]);
            let place = match parent {
                Some(p) if !(top && detached) => Placement::Under(p),
                _ => Placement::Top(e.parent.clone().filter(|_| top && detached)),
            };
            out.push((i, place));
            placed[i] = true;
        }
    }
    out
}

impl Replica {
    fn meta(&self, pi: usize, id: &str) -> Result<LoroMap, OpError> {
        let state = &self.pages[pi];
        let node = state
            .ids
            .get(id)
            .ok_or_else(|| OpError::NoElement(id.to_owned()))?;
        Ok(state.tree.get_meta(node.node)?)
    }

    fn node(&self, pi: usize, id: &str) -> Result<TreeID, OpError> {
        self.pages[pi]
            .ids
            .get(id)
            .map(|n| n.node)
            .ok_or_else(|| OpError::NoElement(id.to_owned()))
    }

    fn elem(&self, pi: usize, id: &str) -> Result<&Element, OpError> {
        self.document.pages[pi]
            .get(id)
            .ok_or_else(|| OpError::NoElement(id.to_owned()))
    }

    fn is_root(&self, pi: usize, e: &Element) -> bool {
        e.parent.is_none() || self.document.pages[pi].root.as_deref() == Some(e.id.as_str())
    }

    fn is_layer(&self, pi: usize, e: &Element) -> bool {
        let root = self.document.pages[pi].root.as_deref();
        root.is_some() && e.parent.as_deref() == root
    }

    fn fresh_id(&mut self, pi: usize) -> String {
        loop {
            self.counter += 1;
            let id = format!("{:x}-{}", self.peer, self.counter);
            if !self.document.pages[pi].contains(&id) {
                return id;
            }
        }
    }

    fn new_id(&mut self, pi: usize, id: Option<String>) -> Result<String, OpError> {
        match id {
            None => Ok(self.fresh_id(pi)),
            Some(id) if id.is_empty() => Err(OpError::Invalid("an ID cannot be empty")),
            Some(id) if self.document.pages[pi].contains(&id) => Err(OpError::ElementExists(id)),
            Some(id) => Ok(id),
        }
    }

    /// Order keys for a block of `n` elements placed under `parent`. `block` holds
    /// the IDs being moved (empty for a new element); they are ignored when looking
    /// for the spot. The block lands directly after the last element of the subtree
    /// it goes on top of, so a page that is in tree order stays in tree order.
    fn place_keys(
        &self,
        pi: usize,
        block: &HashSet<&str>,
        parent: &str,
        place: &Place,
        n: usize,
    ) -> Result<Vec<String>, OpError> {
        let page = &self.document.pages[pi];
        let state = &self.pages[pi];
        let seq: Vec<&Element> = page
            .elements()
            .iter()
            .filter(|e| !block.contains(e.id.as_str()))
            .collect();
        let ords: Vec<&str> = seq
            .iter()
            .map(|e| state.ids.get(&e.id).map_or("", |n| n.ord.as_str()))
            .collect();
        let sibling = |s: &str| -> Result<usize, OpError> {
            seq.iter()
                .position(|e| e.id == s && e.parent.as_deref() == Some(parent))
                .ok_or_else(|| OpError::NotASibling {
                    sibling: s.to_owned(),
                    parent: parent.to_owned(),
                })
        };
        let last_of = |top: &str, range: std::ops::Range<usize>| -> Option<usize> {
            let subtree: HashSet<&str> = page.subtree(top).into_iter().collect();
            range.rev().find(|&i| subtree.contains(seq[i].id.as_str()))
        };
        let first_child = seq.iter().position(|e| e.parent.as_deref() == Some(parent));
        let after = match place {
            Place::Bottom if first_child.is_some() => first_child.and_then(|c| c.checked_sub(1)),
            Place::Top | Place::Bottom => last_of(parent, 0..seq.len()),
            Place::Above(s) => {
                let si = sibling(s)?;
                let next = (si + 1..seq.len())
                    .find(|&i| seq[i].parent.as_deref() == Some(parent))
                    .unwrap_or(seq.len());
                last_of(s, si..next).or(Some(si))
            }
            Place::Below(s) => sibling(s)?.checked_sub(1),
        };
        Ok(keys_between(&ords, after, n))
    }

    fn check_terminal(&self, pi: usize, edge: Option<&str>, t: &str) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let target = self.elem(pi, t)?;
        let bad = target.kind == ElementKind::Structural
            || edge.is_some_and(|e| page.is_self_or_ancestor(e, t));
        if bad {
            return Err(OpError::BadTerminal(t.to_owned()));
        }
        Ok(())
    }

    /// Checks that `id` may live under `parent`.
    fn check_parent(
        &self,
        pi: usize,
        id: &str,
        kind: ElementKind,
        parent: &str,
    ) -> Result<(), OpError> {
        let p = self.elem(pi, parent)?;
        let under_root = self.is_root(pi, p);
        let bad = |reason| OpError::BadParent {
            id: id.to_owned(),
            parent: parent.to_owned(),
            reason,
        };
        match (kind, under_root) {
            (ElementKind::Structural, false) => Err(bad("a layer goes under the root")),
            (ElementKind::Shape | ElementKind::Edge, true) => {
                Err(bad("only layers go under the root"))
            }
            _ => Ok(()),
        }
    }

    /// Dispatches one operation: validation first, then writes.
    pub(crate) fn run(&mut self, op: Op) -> Result<(), OpError> {
        if self.schema_version() == 0 {
            self.doc.get_map(META).insert(key::SCHEMA, SCHEMA_VERSION)?;
        }
        match op {
            Op::CreateElement {
                page,
                id,
                parent,
                place,
                init,
            } => {
                let pi = self.page_index(&page)?;
                if init.kind == ElementKind::Structural {
                    self.create(pi, id, &parent, &place, *init).map(|_| ())
                } else {
                    self.add_cell(pi, id, &parent, &place, *init)
                }
            }
            Op::DeleteElements {
                page,
                ids,
                include_edges,
            } => {
                let pi = self.page_index(&page)?;
                for id in &ids {
                    let e = self.elem(pi, id)?;
                    if self.is_root(pi, e) {
                        return Err(OpError::Root);
                    }
                    if self.is_layer(pi, e) {
                        return Err(OpError::IsLayer(id.clone()));
                    }
                }
                let mut g = Graph::new(&self.document.pages[pi]);
                g.remove_cells(&ids, include_edges);
                self.write_graph(pi, &g)
            }
            Op::Move { page, id, to } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                finite(&[to.x, to.y])?;
                if e.kind == ElementKind::Structural {
                    return Err(OpError::WrongKind {
                        id,
                        found: e.kind,
                        expected: "a shape or an edge",
                    });
                }
                let m = self.meta(pi, &id)?;
                ensure_geometry(&m, e)?;
                let old = e.geometry.as_ref().map(|g| Point::new(g.x, g.y));
                if old.unwrap_or_default() != to {
                    m.insert(key::POS, schema::pair(to))?;
                }
                Ok(())
            }
            Op::Resize { page, id, to } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                finite(&[to.x, to.y, to.width, to.height])?;
                if to.width < 0.0 || to.height < 0.0 {
                    return Err(OpError::Invalid("a size cannot be negative"));
                }
                if e.kind != ElementKind::Shape {
                    return Err(OpError::WrongKind {
                        id,
                        found: e.kind,
                        expected: "a shape",
                    });
                }
                if e.geometry.is_some() {
                    let mut g = Graph::new(&self.document.pages[pi]);
                    g.cells_resized(&[id], &[to]);
                    return self.write_graph(pi, &g);
                }
                let m = self.meta(pi, &id)?;
                ensure_geometry(&m, e)?;
                m.insert(key::POS, schema::pair(Point::new(to.x, to.y)))?;
                m.insert(key::SIZE, schema::pair(Point::new(to.width, to.height)))?;
                Ok(())
            }
            Op::Rotate { page, id, degrees } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                finite(&[degrees])?;
                if e.kind != ElementKind::Shape {
                    return Err(OpError::WrongKind {
                        id,
                        found: e.kind,
                        expected: "a shape",
                    });
                }
                let mut g = Graph::new(&self.document.pages[pi]);
                g.set_cell_rotation(&id, degrees);
                self.write_graph(pi, &g)
            }
            Op::SetOffset { page, id, offset } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if let Some(p) = offset {
                    finite(&[p.x, p.y])?;
                }
                let m = self.meta(pi, &id)?;
                ensure_geometry(&m, e)?;
                set_point(
                    &m,
                    key::OFFSET,
                    e.geometry.as_ref().and_then(|g| g.offset),
                    offset,
                )
            }
            Op::SetStyle {
                page,
                id,
                key,
                value,
            } => {
                let pi = self.page_index(&page)?;
                self.set_style(pi, &id, &key, &value)
            }
            Op::ReplaceStyle { page, id, style } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if e.style.to_string() == style {
                    return Ok(());
                }
                let m = self.meta(pi, &id)?;
                if style.is_empty() {
                    m.delete(key::STYLE_BASE)?;
                } else {
                    m.insert(key::STYLE_BASE, style)?;
                }
                let overrides = map_of(&m, key::STYLE)?;
                if !overrides.is_empty() {
                    overrides.clear()?;
                }
                Ok(())
            }
            Op::SetLabel { page, id, text } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if e.label == text {
                    return Ok(());
                }
                text_of(&self.meta(pi, &id)?)?
                    .update(&text, UpdateOptions::default())
                    .map_err(|e| OpError::Storage(e.to_string()))
            }
            Op::SpliceLabel {
                page,
                id,
                at,
                delete,
                insert,
            } => {
                let pi = self.page_index(&page)?;
                self.elem(pi, &id)?;
                let label = text_of(&self.meta(pi, &id)?)?;
                if at
                    .checked_add(delete)
                    .is_none_or(|end| end > label.len_unicode())
                {
                    return Err(OpError::Invalid("the range is outside the label"));
                }
                if delete > 0 || !insert.is_empty() {
                    label.splice(at, delete, &insert)?;
                }
                Ok(())
            }
            Op::Reparent {
                page,
                id,
                parent,
                place,
                keep_position,
            } => {
                let pi = self.page_index(&page)?;
                self.reparent(pi, &id, &parent, &place, keep_position)
            }
            Op::Reorder { page, id, place } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if self.is_root(pi, e) {
                    return Err(OpError::Root);
                }
                let parent = e.parent.clone().unwrap_or_default();
                self.elem(pi, &parent)?;
                self.move_block(pi, &id, &parent, &place)
            }
            Op::SetTerminal {
                page,
                edge,
                end,
                terminal,
                point,
            } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &edge)?;
                if e.kind != ElementKind::Edge {
                    return Err(OpError::WrongKind {
                        id: edge,
                        found: e.kind,
                        expected: "an edge",
                    });
                }
                if let Some(t) = &terminal {
                    self.check_terminal(pi, Some(&edge), t)?;
                }
                if let Some(p) = point {
                    finite(&[p.x, p.y])?;
                }
                let mut g = Graph::new(&self.document.pages[pi]);
                let source = end == End::Source;
                if let Some(p) = point {
                    let mut geo = e.geometry.clone().unwrap_or_default();
                    if source {
                        geo.source_point = Some(p);
                    } else {
                        geo.target_point = Some(p);
                    }
                    g.set_geometry(&edge, geo);
                }
                g.set_terminal(&edge, terminal.as_deref(), source);
                self.write_graph(pi, &g)
            }
            Op::SetWaypoints { page, edge, points } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &edge)?;
                if e.kind != ElementKind::Edge {
                    return Err(OpError::WrongKind {
                        id: edge,
                        found: e.kind,
                        expected: "an edge",
                    });
                }
                for p in &points {
                    finite(&[p.x, p.y])?;
                }
                let old = e.geometry.as_ref().map_or(&[][..], |g| &g.points[..]);
                if old == points.as_slice() {
                    return Ok(());
                }
                let m = self.meta(pi, &edge)?;
                ensure_geometry(&m, e)?;
                if points.is_empty() {
                    m.delete(key::POINTS)?;
                } else {
                    m.insert(key::POINTS, schema::points_value(&points))?;
                }
                Ok(())
            }
            Op::Group {
                page,
                ids,
                group_id,
                style,
            } => {
                let pi = self.page_index(&page)?;
                self.group(pi, &ids, group_id, &style)
            }
            Op::Ungroup { page, id } => {
                let pi = self.page_index(&page)?;
                self.ungroup(pi, &id)
            }
            Op::Detach { page, id } => {
                let pi = self.page_index(&page)?;
                self.detach(pi, &id)
            }
            Op::SetFlag {
                page,
                id,
                flag,
                value,
            } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if flag == Flag::Collapsed && e.kind == ElementKind::Shape {
                    let mut g = Graph::new(&self.document.pages[pi]);
                    g.fold(&id, value);
                    return self.write_graph(pi, &g);
                }
                let (k, old, default) = match flag {
                    Flag::Visible => (key::VISIBLE, e.visible, true),
                    Flag::Connectable => (key::CONNECTABLE, e.connectable, true),
                    Flag::Collapsed => (key::COLLAPSED, e.collapsed, false),
                };
                if old != value {
                    let m = self.meta(pi, &id)?;
                    if value == default {
                        m.delete(k)?;
                    } else {
                        m.insert(k, value)?;
                    }
                }
                Ok(())
            }
            Op::SetProperty {
                page,
                id,
                key: name,
                value,
            } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                // `id` and `label` are attributes draw.io reserves on the wrapper
                // that carries custom properties.
                if name.is_empty() || name == "id" || name == "label" {
                    return Err(OpError::Invalid("not a usable property name"));
                }
                let old = e
                    .metadata
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.as_str());
                let m = self.meta(pi, &id)?;
                // draw.io turns the value of a plain cell into a `UserObject` for
                // any property it sets or removes, and the wrapper stays.
                if !e.passthrough.iter().any(|(k, _)| k == "#wrapper") {
                    let mut pt = e.passthrough.clone();
                    pt.push(("#wrapper".to_owned(), "UserObject".to_owned()));
                    m.insert(key::PASSTHROUGH, schema::passthrough_value(&pt))?;
                }
                let props = map_of(&m, key::PROPS)?;
                set_opt(&props, &name, old, value.as_deref())
            }
            Op::AddLayer { page, id, name } => {
                let pi = self.page_index(&page)?;
                let root = self.document.pages[pi].root.clone().ok_or(OpError::Root)?;
                let init = ElementInit {
                    kind: ElementKind::Structural,
                    label: name,
                    geometry: None,
                    ..ElementInit::shape("", "", Rect::default())
                };
                self.create(pi, id, &root, &Place::Top, init).map(|_| ())
            }
            Op::RemoveLayer { page, id } => {
                let pi = self.page_index(&page)?;
                let e = self.elem(pi, &id)?;
                if !self.is_layer(pi, e) {
                    return Err(OpError::NotALayer(id));
                }
                if self.document.pages[pi].layers().len() < 2 {
                    return Err(OpError::LastLayer);
                }
                let mut g = Graph::new(&self.document.pages[pi]);
                g.remove_cells(&[id], false);
                self.write_graph(pi, &g)
            }
            Op::AddPage { key, name, index } => self.add_page(key, &name, index),
            Op::RemovePage { page } => {
                self.page_index(&page)?;
                if self.pages.len() < 2 {
                    return Err(OpError::LastPage);
                }
                self.doc
                    .get_map(PAGES)
                    .insert(&schema::stored_key(&page), false)?;
                Ok(())
            }
            Op::RenamePage { page, name } => {
                let pi = self.page_index(&page)?;
                if self.document.pages[pi].name != name {
                    self.pages[pi].map.insert(key::NAME, name)?;
                }
                Ok(())
            }
            Op::MovePage { page, index } => {
                let pi = self.page_index(&page)?;
                let others: Vec<&str> = self
                    .pages
                    .iter()
                    .filter(|p| p.key != page)
                    .map(|p| p.ord.as_str())
                    .collect();
                let index = index.min(others.len());
                if index == pi {
                    return Ok(());
                }
                let ord = keys_between(&others, index.checked_sub(1), 1).remove(0);
                self.pages[pi].map.insert(key::ORD, ord)?;
                Ok(())
            }
            Op::SetPageSettings { page, settings } => {
                let pi = self.page_index(&page)?;
                finite(&[
                    settings.page_width.unwrap_or(0.0),
                    settings.page_height.unwrap_or(0.0),
                ])?;
                schema::encode_settings(
                    &self.pages[pi].map,
                    Some(&self.document.pages[pi].settings),
                    &settings,
                )?;
                Ok(())
            }
        }
    }

    fn create(
        &mut self,
        pi: usize,
        id: Option<String>,
        parent: &str,
        place: &Place,
        init: ElementInit,
    ) -> Result<String, OpError> {
        let id = self.new_id(pi, id)?;
        self.check_parent(pi, &id, init.kind, parent)?;
        if let Some(g) = &init.geometry {
            finite_geometry(g)?;
        }
        for t in init.source.iter().chain(&init.target) {
            self.check_terminal(pi, None, t)?;
        }
        if init.properties.iter().any(|(k, _)| k.is_empty()) {
            return Err(OpError::Invalid("not a usable property name"));
        }
        let ord = self
            .place_keys(pi, &HashSet::new(), parent, place, 1)?
            .remove(0);
        let parent_node = self.node(pi, parent)?;
        let element = element_from(&id, parent, init);
        let tree = &self.pages[pi].tree;
        let node = tree.create(parent_node)?;
        schema::encode(&tree.get_meta(node)?, &element, &ord, None)?;
        Ok(id)
    }

    fn set_style(
        &self,
        pi: usize,
        id: &str,
        name: &str,
        value: &StyleValue,
    ) -> Result<(), OpError> {
        let e = self.elem(pi, id)?;
        if name.is_empty() || name.contains([';', '=']) {
            return Err(OpError::Invalid("not a usable style key"));
        }
        let mut after = e.style.clone();
        let append = match value {
            StyleValue::Value(v) => {
                if v.contains(';') {
                    return Err(OpError::Invalid("a style value cannot contain ';'"));
                }
                after.set(name, v);
                e.style.get(name).is_none()
            }
            StyleValue::Token => {
                after.set_token(name);
                true
            }
            StyleValue::Unset => {
                after.remove(name);
                false
            }
        };
        if after != e.style {
            self.write_style(pi, id, name, value, append)?;
        }
        Ok(())
    }

    /// Writes one style override. A key set in place keeps the order key it has, so
    /// it stays where it is among keys set later; an appended or removed key gets a
    /// key after every other.
    fn write_style(
        &self,
        pi: usize,
        id: &str,
        name: &str,
        value: &StyleValue,
        append: bool,
    ) -> Result<(), OpError> {
        let overrides = map_of(&self.meta(pi, id)?, key::STYLE)?;
        let all = overrides.get_value();
        let mut last: Option<String> = None;
        let mut existing: Option<(bool, String, bool)> = None;
        if let LoroValue::Map(m) = &all {
            for (k, v) in m.iter() {
                let (stored, ord, app) = schema::style_entry(v);
                if order::is_valid(&ord) && last.as_deref().is_none_or(|l| ord.as_str() > l) {
                    last = Some(ord.clone());
                }
                if k == name {
                    existing = Some((!matches!(stored, LoroValue::Null), ord, app));
                }
            }
        }
        let next = || order::between(last.as_deref(), None).unwrap_or_default();
        let (ord, append) = match (value, existing) {
            (StyleValue::Unset, _) => (next(), false),
            _ if append => (next(), true),
            (_, Some((true, ord, app))) => (ord, app),
            _ => (next(), false),
        };
        let stored: LoroValue = match value {
            StyleValue::Value(v) => v.as_str().into(),
            StyleValue::Token => true.into(),
            StyleValue::Unset => LoroValue::Null,
        };
        overrides.insert(name, schema::style_entry_value(stored, &ord, append))?;
        Ok(())
    }

    /// Gives `id` and everything below it new order keys at `place` under `parent`.
    fn move_block(&self, pi: usize, id: &str, parent: &str, place: &Place) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let block = page.subtree(id);
        let set: HashSet<&str> = block.iter().copied().collect();
        if let Place::Above(s) | Place::Below(s) = place {
            if set.contains(s.as_str()) {
                return Err(OpError::NotASibling {
                    sibling: s.clone(),
                    parent: parent.to_owned(),
                });
            }
        }
        let keys = self.place_keys(pi, &set, parent, place, block.len())?;
        // The moved element leads its block, the rest keep their relative order.
        let ordered = std::iter::once(id).chain(block.iter().copied().filter(|b| *b != id));
        for (member, ord) in ordered.zip(keys) {
            let state = &self.pages[pi];
            if state.ids.get(member).is_some_and(|n| n.ord != ord) {
                self.meta(pi, member)?.insert(key::ORD, ord)?;
            }
        }
        Ok(())
    }

    fn reparent(
        &self,
        pi: usize,
        id: &str,
        parent: &str,
        place: &Place,
        keep_position: bool,
    ) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let e = self.elem(pi, id)?;
        if self.is_root(pi, e) {
            return Err(OpError::Root);
        }
        if self.is_layer(pi, e) {
            return Err(OpError::BadParent {
                id: id.to_owned(),
                parent: parent.to_owned(),
                reason: "a layer stays under the root",
            });
        }
        self.check_parent(pi, id, e.kind, parent)?;
        if page.is_self_or_ancestor(id, parent) {
            return Err(OpError::Cycle {
                id: id.to_owned(),
                parent: parent.to_owned(),
            });
        }
        if e.parent.as_deref() == Some(parent) {
            return self.move_block(pi, id, parent, place);
        }
        let mut g = Graph::new(page);
        let index = graph_index(&g, parent, place, Some(id))?;
        if keep_position && *place == Place::Top {
            // What dropping a cell on a container does.
            g.cells_added(&[id.to_owned()], parent, index, true, true);
        } else {
            g.cells_added(&[id.to_owned()], parent, index, keep_position, true);
        }
        self.write_graph(pi, &g)
    }

    fn group(
        &mut self,
        pi: usize,
        ids: &[String],
        group_id: Option<String>,
        style: &str,
    ) -> Result<(), OpError> {
        let first = ids.first().ok_or(OpError::NothingToGroup)?;
        let parent = self.elem(pi, first)?.parent.clone().ok_or(OpError::Root)?;
        let mut bounds: Option<Rect> = None;
        let mut seen = HashSet::new();
        for id in ids {
            let e = self.elem(pi, id)?;
            if !seen.insert(id.as_str()) {
                return Err(OpError::Invalid("an element is listed twice"));
            }
            if e.parent.as_deref() != Some(parent.as_str()) {
                return Err(OpError::MixedParents);
            }
            if e.kind == ElementKind::Structural {
                return Err(OpError::WrongKind {
                    id: id.clone(),
                    found: e.kind,
                    expected: "a shape or an edge",
                });
            }
            if let (ElementKind::Shape, Some(g)) = (e.kind, &e.geometry) {
                if !g.relative {
                    bounds = Some(bounds.map_or(g.rect(), |b| b.union(&g.rect())));
                }
            }
        }
        bounds.ok_or(OpError::NothingToGroup)?;
        let group = self.new_id(pi, group_id)?;
        let page = &self.document.pages[pi];
        // In document order, as draw.io sorts the cells it groups.
        let members: Vec<String> = page
            .elements()
            .iter()
            .filter(|e| seen.contains(e.id.as_str()))
            .map(|e| e.id.clone())
            .collect();
        let mut g = Graph::new(page);
        let init = ElementInit {
            connectable: false,
            ..ElementInit::shape(style, "", Rect::default())
        };
        g.create(element_from(&group, &parent, init));
        if !g.group_cells(&group, &members) {
            return Err(OpError::NothingToGroup);
        }
        self.write_graph(pi, &g)
    }

    fn ungroup(&self, pi: usize, id: &str) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let g = self.elem(pi, id)?;
        if g.kind != ElementKind::Shape {
            return Err(OpError::WrongKind {
                id: id.to_owned(),
                found: g.kind,
                expected: "a shape with children",
            });
        }
        g.parent.as_ref().ok_or(OpError::Root)?;
        if page.children(id).next().is_none() {
            return Err(OpError::Invalid("the element has no children"));
        }
        let mut graph = Graph::new(page);
        graph.ungroup(id);
        self.write_graph(pi, &graph)
    }

    /// `Detach` (06-mermaid, "Detach"): the generated elements of the block's
    /// expansion become real children of it, before the children it has; the block
    /// loses its source and its `mermaid` property.
    fn detach(&self, pi: usize, id: &str) -> Result<(), OpError> {
        use diagrove_mermaid::live;
        let page = &self.document.pages[pi];
        let block = self.elem(pi, id)?;
        if !live::is_block(block) {
            return Err(OpError::Invalid("the element is not a live Mermaid block"));
        }
        if live::check(&block.label).is_err() {
            return Err(OpError::Invalid("the block's source is refused"));
        }
        let expanded = live::expand(page);
        // The file form's elements carry the source text a file gave them.
        let file = live::to_file(page);
        let mut pending: Vec<&Element> = file
            .elements()
            .iter()
            .filter(|e| expanded.owner.get(&e.id).is_some_and(|b| b == id))
            .collect();
        for e in &pending {
            if let Some(g) = &e.geometry {
                finite_geometry(g)?;
            }
        }
        let mut graph = Graph::new(page);
        let edges: HashSet<String> = pending
            .iter()
            .filter(|e| e.kind == ElementKind::Edge)
            .map(|e| e.id.clone())
            .collect();
        // Parents before their children; siblings stay in the diagram's order.
        let mut ordered: Vec<&Element> = Vec::with_capacity(pending.len());
        let mut placed: HashSet<&str> = HashSet::from([id]);
        while !pending.is_empty() {
            let before = ordered.len();
            let mut later = Vec::new();
            for e in pending {
                if e.parent.as_deref().is_some_and(|p| placed.contains(p)) {
                    ordered.push(e);
                } else {
                    later.push(e);
                }
            }
            for e in &ordered[before..] {
                placed.insert(e.id.as_str());
            }
            pending = later;
            if ordered.len() == before {
                return Err(OpError::Storage("a generated element has no parent".into()));
            }
        }
        for e in &ordered {
            graph.create((*e).clone());
        }
        let mut next: HashMap<&str, usize> = HashMap::new();
        for e in &ordered {
            let parent = e.parent.as_deref().unwrap_or(id);
            let index = next.entry(parent).or_insert(0);
            graph.add(parent, &e.id, *index, &edges);
            *index += 1;
        }
        self.write_graph(pi, &graph)?;

        let m = self.meta(pi, id)?;
        if !block.label.is_empty() {
            text_of(&m)?
                .update("", UpdateOptions::default())
                .map_err(|e| OpError::Storage(e.to_string()))?;
        }
        map_of(&m, key::PROPS)?.delete(diagrove_mermaid::ROLE)?;
        // The cell stays wrapped as its file form was, and the text kept for the
        // generated cells went with them.
        let mut pt = block.passthrough.clone();
        pt.retain(|(k, _)| k != live::RETAINED);
        if !pt.iter().any(|(k, _)| k == "#wrapper") {
            pt.push(("#wrapper".to_owned(), "object".to_owned()));
        }
        if pt != block.passthrough {
            m.insert(key::PASSTHROUGH, schema::passthrough_value(&pt))?;
        }
        Ok(())
    }

    /// `CreateElement` of a shape or an edge: draw.io's `addCell`.
    fn add_cell(
        &mut self,
        pi: usize,
        id: Option<String>,
        parent: &str,
        place: &Place,
        init: ElementInit,
    ) -> Result<(), OpError> {
        let id = self.new_id(pi, id)?;
        self.check_parent(pi, &id, init.kind, parent)?;
        if let Some(g) = &init.geometry {
            finite_geometry(g)?;
            if g.width < 0.0 || g.height < 0.0 {
                return Err(OpError::Invalid("a size cannot be negative"));
            }
        }
        for t in init.source.iter().chain(&init.target) {
            self.check_terminal(pi, None, t)?;
        }
        if init.properties.iter().any(|(k, _)| k.is_empty()) {
            return Err(OpError::Invalid("not a usable property name"));
        }
        let mut g = Graph::new(&self.document.pages[pi]);
        let index = graph_index(&g, parent, place, None)?;
        let (source, target) = (init.source.clone(), init.target.clone());
        let mut element = element_from(&id, parent, init);
        element.source = None;
        element.target = None;
        g.create(element);
        g.cells_added(std::slice::from_ref(&id), parent, index, false, true);
        if let Some(s) = source {
            g.set_terminal(&id, Some(&s), true);
        }
        if let Some(t) = target {
            g.set_terminal(&id, Some(&t), false);
        }
        self.write_graph(pi, &g)
    }

    fn add_page(
        &mut self,
        page_key: Option<String>,
        name: &str,
        index: usize,
    ) -> Result<(), OpError> {
        let pages = self.doc.get_map(PAGES);
        let page_key = match page_key {
            Some(k) if k.is_empty() => return Err(OpError::Invalid("a page key cannot be empty")),
            // A removed page keeps its key, so the key is never reused.
            Some(k) if pages.get(&schema::stored_key(&k)).is_some() => {
                return Err(OpError::PageExists(k))
            }
            Some(k) => k,
            None => loop {
                self.counter += 1;
                let k = format!("{:x}-p{}", self.peer, self.counter);
                if pages.get(&schema::stored_key(&k)).is_none() {
                    break k;
                }
            },
        };
        let ords: Vec<&str> = self.pages.iter().map(|p| p.ord.as_str()).collect();
        let index = index.min(ords.len());
        let ord = keys_between(&ords, index.checked_sub(1), 1).remove(0);
        pages.insert(&schema::stored_key(&page_key), true)?;
        let map = self.doc.get_map(schema::page_name(&page_key));
        map.insert(key::ID, page_key.as_str())?;
        map.insert(key::NAME, name)?;
        map.insert(key::ORD, ord)?;
        map.insert(key::ROOT, "0")?;
        let tree = self.doc.get_tree(schema::tree_name(&page_key));
        let structural = |id: &str, parent: Option<&str>| Element {
            parent: parent.map(str::to_owned),
            ..element_from(
                id,
                "",
                ElementInit {
                    kind: ElementKind::Structural,
                    geometry: None,
                    ..ElementInit::shape("", "", Rect::default())
                },
            )
        };
        let keys = order::initial(2);
        let root = tree.create(TreeParentId::Root)?;
        schema::encode(
            &tree.get_meta(root)?,
            &structural("0", None),
            &keys[0],
            None,
        )?;
        let layer = tree.create(root)?;
        schema::encode(
            &tree.get_meta(layer)?,
            &structural("1", Some("0")),
            &keys[1],
            None,
        )?;
        Ok(())
    }
}

/// The index among the children of `parent` that a place names, once `moving` (if
/// it is one of them) has been taken out.
fn graph_index(
    g: &Graph,
    parent: &str,
    place: &Place,
    moving: Option<&str>,
) -> Result<usize, OpError> {
    let kids: Vec<String> = g
        .children(parent)
        .into_iter()
        .filter(|k| Some(k.as_str()) != moving)
        .collect();
    let sibling = |s: &str| {
        kids.iter()
            .position(|k| k == s)
            .ok_or_else(|| OpError::NotASibling {
                sibling: s.to_owned(),
                parent: parent.to_owned(),
            })
    };
    Ok(match place {
        Place::Top => kids.len(),
        Place::Bottom => 0,
        Place::Above(s) => sibling(s)? + 1,
        Place::Below(s) => sibling(s)?,
    })
}

/// Longest strictly increasing subsequence of the present values: the indices kept.
pub(crate) fn increasing<T: Ord>(values: &[Option<T>]) -> HashSet<usize> {
    // Patience sorting with back links.
    let mut tails: Vec<usize> = Vec::new();
    let mut back: Vec<Option<usize>> = vec![None; values.len()];
    for (i, v) in values.iter().enumerate() {
        let Some(v) = v else { continue };
        let at = tails.partition_point(|&t| values[t].as_ref().is_some_and(|tv| tv < v));
        back[i] = at.checked_sub(1).map(|a| tails[a]);
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut kept = HashSet::new();
    let mut cur = tails.last().copied();
    while let Some(i) = cur {
        kept.insert(i);
        cur = back[i];
    }
    kept
}

/// The page's sequence after a graph edit: cells keep their place unless their
/// parent changed or they changed place among their siblings; those go where
/// draw.io writes them, after the subtree of the sibling before them (directly
/// after the parent for a first child).
fn final_sequence(page: &Page, g: &Graph) -> Vec<String> {
    let pos: HashMap<&str, usize> = page
        .elements()
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let live: Vec<&String> = g.order.iter().filter(|id| g.contains(id)).collect();
    let mut moved: HashSet<String> = HashSet::new();
    for parent in &live {
        let kids = g.children(parent);
        let mut stay: Vec<Option<usize>> = Vec::new();
        for c in &kids {
            let same = page
                .get(c)
                .is_some_and(|e| e.parent.as_deref() == Some(parent.as_str()));
            stay.push(if same {
                pos.get(c.as_str()).copied()
            } else {
                None
            });
        }
        let kept = increasing(&stay);
        for (i, c) in kids.iter().enumerate() {
            if !kept.contains(&i) {
                moved.insert(c.clone());
            }
        }
    }
    let under_moved = |id: &str| -> bool {
        let mut cur = Some(id.to_owned());
        let mut guard = 0;
        while let Some(c) = cur {
            if moved.contains(&c) {
                return true;
            }
            guard += 1;
            if guard > g.order.len() {
                return false;
            }
            cur = g.parent(&c);
        }
        false
    };
    let mut seq: Vec<String> = page
        .elements()
        .iter()
        .filter(|e| g.contains(&e.id) && !under_moved(&e.id))
        .map(|e| e.id.clone())
        .collect();
    if moved.is_empty() {
        return seq;
    }
    let mut placed: HashSet<String> = seq.iter().cloned().collect();
    let subtree_end = |seq: &[String], top: &str| -> Option<usize> {
        seq.iter().rposition(|id| g.is_ancestor(top, id))
    };
    let tops: Vec<String> = live
        .iter()
        .filter(|id| g.parent(id).is_none())
        .map(|id| (*id).clone())
        .collect();
    let mut stack: Vec<String> = tops.into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        if !placed.contains(&id) {
            let at = match g.parent(&id) {
                None => seq.len(),
                Some(p) => {
                    let kids = g.children(&p);
                    let k = kids.iter().position(|c| *c == id).unwrap_or(0);
                    let anchor = if k > 0 {
                        subtree_end(&seq, &kids[k - 1])
                    } else {
                        seq.iter().position(|s| *s == p)
                    };
                    anchor.map_or(seq.len(), |a| a + 1)
                }
            };
            seq.insert(at, id.clone());
            placed.insert(id.clone());
        }
        for c in g.children(&id).into_iter().rev() {
            stack.push(c);
        }
    }
    seq
}

impl Replica {
    /// Writes what a graph edit changed: new cells, parents, order, fields, style
    /// edits, removed cells.
    pub(crate) fn write_graph(&self, pi: usize, g: &Graph) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let state = &self.pages[pi];
        let seq = final_sequence(page, g);
        let current: Vec<Option<&str>> = seq
            .iter()
            .map(|id| {
                state
                    .ids
                    .get(id)
                    .map(|n| n.ord.as_str())
                    .filter(|k| order::is_valid(k) && page.contains(id))
            })
            .collect();
        let kept = increasing(&current);
        let mut ords: HashMap<&str, String> = HashMap::new();
        let mut i = 0;
        while i < seq.len() {
            if kept.contains(&i) {
                i += 1;
                continue;
            }
            let start = i;
            while i < seq.len() && !kept.contains(&i) {
                i += 1;
            }
            let lo = start.checked_sub(1).and_then(|j| current[j]);
            let hi = current.get(i).copied().flatten();
            let keys = order::spread(lo, hi, i - start)
                .ok_or_else(|| OpError::Storage("no room for order keys".into()))?;
            for (id, k) in seq[start..i].iter().zip(keys) {
                ords.insert(id.as_str(), k);
            }
        }

        // New cells, parents first.
        let mut created: HashMap<&str, TreeID> = HashMap::new();
        for id in &g.created {
            let Some(e) = g.get(id) else { continue };
            let parent = e.parent.as_deref().unwrap_or_default();
            let parent_node = match created.get(parent) {
                Some(n) => *n,
                None => self.node(pi, parent)?,
            };
            let node = state.tree.create(parent_node)?;
            let ord = ords.get(id.as_str()).cloned().unwrap_or_default();
            schema::encode(&state.tree.get_meta(node)?, e, &ord, None)?;
            created.insert(id.as_str(), node);
        }
        // Cells that stay.
        for old in page.elements() {
            let Some(new) = g.get(&old.id) else { continue };
            let m = self.meta(pi, &old.id)?;
            if new.parent != old.parent {
                if let Some(p) = new.parent.as_deref() {
                    let parent_node = match created.get(p) {
                        Some(n) => *n,
                        None => self.node(pi, p)?,
                    };
                    state.tree.mov(self.node(pi, &old.id)?, parent_node)?;
                    if matches!(m.get(key::PARENT_RAW), Some(ValueOrContainer::Value(_))) {
                        m.delete(key::PARENT_RAW)?;
                    }
                }
            }
            if let Some(ord) = ords.get(old.id.as_str()) {
                m.insert(key::ORD, ord.as_str())?;
            }
            write_fields(&m, old, new)?;
        }
        for (id, k, v, append) in &g.style_edits {
            if page.contains(id) && g.contains(id) {
                self.write_style(pi, id, k, v, *append)?;
            }
        }
        self.keep_leads(pi, g)?;
        // Removed cells: the top of each removed subtree takes the rest along.
        for old in page.elements() {
            if g.contains(&old.id) {
                continue;
            }
            // Removed cells were not moved in storage: the original parent counts.
            let parent_gone = old
                .parent
                .as_deref()
                .is_some_and(|p| page.contains(p) && !g.contains(p));
            let node = self.node(pi, &old.id)?;
            if !parent_gone && state.alive(node) {
                state.tree.delete(node)?;
            }
        }
        Ok(())
    }
}

impl Replica {
    /// Comments and other source text that preceded a removed cell stay: they go
    /// before the next cell that stays, or at the end of the page's root.
    fn keep_leads(&self, pi: usize, g: &Graph) -> Result<(), OpError> {
        let page = &self.document.pages[pi];
        let mut pending = String::new();
        let mut gifts: Vec<(&Element, String)> = Vec::new();
        for e in page.elements() {
            if !g.contains(&e.id) {
                let lead = e
                    .passthrough
                    .iter()
                    .find(|(k, _)| k == "#lead")
                    .map_or("", |(_, v)| v.as_str());
                if !lead.trim().is_empty() {
                    pending.push_str(lead.trim_end());
                }
            } else if !pending.is_empty() {
                gifts.push((e, std::mem::take(&mut pending)));
            }
        }
        for (e, text) in gifts {
            let mut pt = e.passthrough.clone();
            match pt.iter_mut().find(|(k, _)| k == "#lead") {
                Some((_, v)) => v.insert_str(0, &text),
                None => pt.push(("#lead".to_owned(), text)),
            }
            self.meta(pi, &e.id)?
                .insert(key::PASSTHROUGH, schema::passthrough_value(&pt))?;
        }
        if !pending.is_empty() {
            let mut pt = page.passthrough.clone();
            match pt.iter_mut().find(|(k, _)| k == "#root-tail") {
                Some((_, v)) => v.insert_str(0, &pending),
                None => pt.push(("#root-tail".to_owned(), pending)),
            }
            self.pages[pi]
                .map
                .insert(key::PASSTHROUGH, schema::passthrough_value(&pt))?;
        }
        Ok(())
    }
}

/// Writes the fields of an element that a graph edit changes.
fn write_fields(m: &LoroMap, old: &Element, new: &Element) -> Result<(), OpError> {
    set_opt(m, key::SOURCE, old.source.as_deref(), new.source.as_deref())?;
    set_opt(m, key::TARGET, old.target.as_deref(), new.target.as_deref())?;
    if old.collapsed != new.collapsed {
        if new.collapsed {
            m.insert(key::COLLAPSED, true)?;
        } else {
            m.delete(key::COLLAPSED)?;
        }
    }
    let Some(n) = &new.geometry else {
        return Ok(());
    };
    if old.geometry.is_none() {
        m.insert(key::GEO, true)?;
    }
    let o = old.geometry.clone().unwrap_or_default();
    if (o.x, o.y) != (n.x, n.y) {
        m.insert(key::POS, schema::pair(Point::new(n.x, n.y)))?;
    }
    if (o.width, o.height) != (n.width, n.height) {
        m.insert(key::SIZE, schema::pair(Point::new(n.width, n.height)))?;
    }
    if o.relative != n.relative {
        if n.relative {
            m.insert(key::RELATIVE, true)?;
        } else {
            m.delete(key::RELATIVE)?;
        }
    }
    set_point(m, key::OFFSET, o.offset, n.offset)?;
    set_point(m, key::SOURCE_POINT, o.source_point, n.source_point)?;
    set_point(m, key::TARGET_POINT, o.target_point, n.target_point)?;
    if o.points != n.points {
        if n.points.is_empty() {
            m.delete(key::POINTS)?;
        } else {
            m.insert(key::POINTS, schema::points_value(&n.points))?;
        }
    }
    if o.alternate_bounds != n.alternate_bounds {
        match n.alternate_bounds {
            Some(r) => m.insert(key::ALTERNATE, schema::rect_value(r))?,
            None => m.delete(key::ALTERNATE)?,
        }
    }
    Ok(())
}
