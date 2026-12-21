// Ported from jgraph/drawio src/main/webapp/js/grapheditor/Graph.js,
// src/main/webapp/js/diagramly/EditorUi.js, src/main/webapp/js/diagramly/Editor.js,
// src/main/webapp/mxgraph/src/view/mxGraph.js,
// src/main/webapp/mxgraph/src/model/mxGraphModel.js and
// src/main/webapp/mxgraph/src/util/mxClipboard.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.
//
// Upstream notice carried over from the mxgraph files:
// Copyright (c) 2006-2015, JGraph Ltd
// Copyright (c) 2006-2015, Gaudenz Alder

//! The XML draw.io puts on the clipboard, and reading it back
//! (docs/specs/04-drawio-compat.md, "Clipboard").
//!
//! [`encode`] follows `Graph.encodeCells` as called by `EditorUi.copyXml`: the
//! selected cells without their selected descendants, in document order, cloned
//! with everything below them into a new model under layer `1`, with fresh IDs
//! `2`, `3`, ... and positions made absolute. [`decode`] follows
//! `EditorUi.pasteCells`, `EditorUi.importXml` and `Graph.importGraphModel`: it
//! accepts the plain and URL-encoded forms and a one-page file, and returns the
//! cells with new IDs, ready to insert.
//!
//! Input to [`decode`] is untrusted and goes through the same parser as a file:
//! no DTD, no entity expansion, and the same size cap on text and on a
//! decompressed page.

use std::collections::{HashMap, HashSet};

use diagrove_geom::{Point, Rect};
use diagrove_model::{Document, Element, ElementKind, Page};

use crate::export::URI_COMPONENT;
use crate::{export_with, ExportOptions, ImportError, Layout, PageEncoding, MAX_PAGE_BYTES};

/// Where cells are on the page as drawn, which copying needs in three places:
/// to make the position of a copied cell absolute, to give an edge a free end
/// point where a terminal that is not copied was, and to place a relative child
/// that is copied without its parent.
///
/// [`ModelView`] answers from geometry alone. A caller that has laid the page
/// out (the scene builder) should answer with what was drawn; that is what
/// draw.io uses (`mxCellState`).
pub trait View {
    /// The page position that the children of `id` are placed against
    /// (`mxCellState.origin`).
    fn origin(&self, page: &Page, id: &str) -> Point;

    /// The first (`source`) or last point of the edge as drawn
    /// (`mxCellState.absolutePoints`).
    fn edge_end(&self, page: &Page, edge: &str, source: bool) -> Option<Point>;

    /// The top-left corner of a shape as drawn (`mxCellState.x`, `y`).
    fn position(&self, page: &Page, id: &str) -> Option<Point>;
}

/// A [`View`] computed from geometry. Exact for origins and for shapes that are
/// not placed along an edge. Approximate where draw.io uses the routed edge: an
/// edge end is taken to be the centre of the terminal (draw.io: the point on its
/// perimeter), and a child placed along an edge is placed on the straight line
/// between the edge's ends.
pub struct ModelView;

impl ModelView {
    fn end(&self, page: &Page, edge: &Element, source: bool) -> Option<Point> {
        if let Some(terminal) = page.terminal(edge, source) {
            let at = self.position(page, &terminal.id)?;
            let g = terminal.geometry.as_ref()?;
            return Some(Point::new(at.x + g.width / 2.0, at.y + g.height / 2.0));
        }
        let g = edge.geometry.as_ref()?;
        let p = if source {
            g.source_point
        } else {
            g.target_point
        }?;
        let o = edge
            .parent
            .as_deref()
            .map_or(Point::ZERO, |parent| self.origin(page, parent));
        Some(Point::new(p.x + o.x, p.y + o.y))
    }
}

impl View for ModelView {
    fn origin(&self, page: &Page, id: &str) -> Point {
        // mxGraphView.updateCellState: an edge's origin is its parent's; a
        // shape's is its own position.
        let mut chain = vec![];
        let mut cur = page.get(id);
        while let Some(e) = cur {
            if chain.len() > page.elements().len() {
                break;
            }
            chain.push(e);
            cur = e.parent.as_deref().and_then(|p| page.get(p));
        }
        let mut origin = Point::ZERO;
        let mut parent: Option<&Element> = None;
        for e in chain.into_iter().rev() {
            if e.kind != ElementKind::Edge {
                if let Some(g) = &e.geometry {
                    let offset = g.offset.unwrap_or(Point::ZERO);
                    match parent {
                        Some(p) if g.relative && p.kind == ElementKind::Edge => {
                            let (a, b) = (self.end(page, p, true), self.end(page, p, false));
                            if let (Some(a), Some(b)) = (a, b) {
                                let t = (g.x + 1.0) / 2.0;
                                origin = Point::new(
                                    a.x + (b.x - a.x) * t + offset.x,
                                    a.y + (b.y - a.y) * t + offset.y,
                                );
                            }
                        }
                        Some(p) if g.relative => {
                            let (w, h) = p
                                .geometry
                                .as_ref()
                                .map_or((0.0, 0.0), |pg| (pg.width, pg.height));
                            origin.x += g.x * w + offset.x;
                            origin.y += g.y * h + offset.y;
                        }
                        _ => {
                            origin.x += g.x;
                            origin.y += g.y;
                        }
                    }
                }
            }
            parent = Some(e);
        }
        origin
    }

    fn edge_end(&self, page: &Page, edge: &str, source: bool) -> Option<Point> {
        self.end(page, page.get(edge)?, source)
    }

    fn position(&self, page: &Page, id: &str) -> Option<Point> {
        let e = page.get(id)?;
        e.geometry.as_ref()?;
        Some(self.origin(page, id))
    }
}

/// The clipboard XML for the elements `ids` of `page`, as draw.io writes it with
/// the native clipboard (`EditorUi.copyXml`): a bare `<mxGraphModel>` on one line.
///
/// IDs that are missing, the root, a layer, or below another listed element
/// are ignored. An empty selection gives a model with only the root and
/// the layer.
pub fn encode(page: &Page, ids: &[&str], view: &dyn View) -> String {
    let document = clip_document(page, ids, view);
    export_with(
        &document,
        &ExportOptions {
            pages: PageEncoding::Keep,
            layout: Layout::Compact,
        },
    )
}

/// [`encode`], then `encodeURIComponent`: what draw.io puts in its hidden text
/// field when the native clipboard is not used (`EditorUi.copyCells`).
pub fn encode_uri(page: &Page, ids: &[&str], view: &dyn View) -> String {
    percent_encoding::utf8_percent_encode(&encode(page, ids, view), URI_COMPONENT).to_string()
}

fn round(v: f64) -> f64 {
    // Math.round: halves go up.
    (v + 0.5).floor()
}

fn shift(p: &mut Point, by: Point) {
    p.x += by.x;
    p.y += by.y;
}

/// Children of each parent, in document order.
fn children_of(page: &Page) -> HashMap<&str, Vec<&Element>> {
    let mut children: HashMap<&str, Vec<&Element>> = HashMap::new();
    for e in page.elements() {
        if let Some(p) = e.parent.as_deref() {
            children.entry(p).or_default().push(e);
        }
    }
    children
}

/// `root` and everything below it, parents before children, siblings in document
/// order. Each element appears once even in a malformed page.
fn walk<'a>(
    root: &'a Element,
    children: &HashMap<&str, Vec<&'a Element>>,
    seen: &mut HashSet<&'a str>,
    out: &mut Vec<&'a Element>,
) {
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if !seen.insert(e.id.as_str()) {
            continue;
        }
        out.push(e);
        if let Some(list) = children.get(e.id.as_str()) {
            stack.extend(list.iter().rev());
        }
    }
}

/// The one-page document that holds the copies (`Graph.encodeCells`).
fn clip_document(page: &Page, ids: &[&str], view: &dyn View) -> Document {
    let children = children_of(page);

    // mxGraphModel.getTopmostCells, then mxUtils.sortCells: document order.
    let chosen: HashSet<&str> = ids
        .iter()
        .copied()
        .filter(|id| {
            // Not the root and not a layer (a child of the root).
            page.get(id)
                .and_then(|e| e.parent.as_deref())
                .is_some_and(|parent| page.root.as_deref() != Some(parent))
        })
        .collect();
    let tops: Vec<&Element> = page
        .tree_order()
        .into_iter()
        .filter(|e| chosen.contains(e.id.as_str()))
        .filter(|e| {
            !page
                .ancestors(&e.id)
                .any(|a| chosen.contains(a.id.as_str()))
        })
        .collect();

    // Clones get the IDs a new mxGraphModel hands out: 2, 3, ... parents first.
    let mut seen = HashSet::new();
    let mut copied: Vec<&Element> = Vec::new();
    for top in &tops {
        walk(top, &children, &mut seen, &mut copied);
    }
    let new_id: HashMap<&str, String> = copied
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), (i + 2).to_string()))
        .collect();
    let top_ids: HashSet<&str> = tops.iter().map(|e| e.id.as_str()).collect();

    let structural = |id: &str, parent: Option<&str>| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind: ElementKind::Structural,
        label: String::new(),
        style: diagrove_style::Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    };
    let mut out = Page::new(String::new(), "Page-1".to_owned());
    out.root = Some("0".to_owned());
    out.push(structural("0", None));
    out.push(structural("1", Some("0")));

    for e in copied {
        let mut clone = e.clone();
        clone.id.clone_from(&new_id[e.id.as_str()]);
        // The text in front of the cell in its file is not part of the cell.
        clone.passthrough.retain(|(k, _)| k != "#lead");
        // mxGraphModel.restoreClone: a terminal that is not copied is dropped.
        let mapped = |t: &Option<String>| t.as_deref().and_then(|t| new_id.get(t).cloned());
        clone.source = mapped(&e.source);
        clone.target = mapped(&e.target);

        if top_ids.contains(e.id.as_str()) {
            clone.parent = Some("1".to_owned());
            make_absolute(page, e, &mut clone, view);
        } else {
            clone.parent = e.parent.as_deref().and_then(|p| new_id.get(p).cloned());
        }
        out.push(clone);
    }

    Document {
        pages: vec![out],
        passthrough: vec![("#bare".to_owned(), "1".to_owned())],
    }
}

/// What `mxGraph.cloneCells` and `Graph.encodeCells` do to the geometry of a
/// copied cell whose parent is not copied.
fn make_absolute(page: &Page, original: &Element, clone: &mut Element, view: &dyn View) {
    let Some(g) = clone.geometry.as_mut() else {
        return;
    };
    let origin = original
        .parent
        .as_deref()
        .map_or(Point::ZERO, |p| view.origin(page, p));

    if original.kind == ElementKind::Edge {
        // A terminal that was connected and is not copied leaves a free end
        // where the edge ended, rounded.
        for source in [true, false] {
            let had = page.terminal(original, source).is_some();
            let kept = if source {
                clone.source.is_some()
            } else {
                clone.target.is_some()
            };
            if had && !kept {
                if let Some(p) = view.edge_end(page, &original.id, source) {
                    let free = Point::new(round(p.x - origin.x), round(p.y - origin.y));
                    if source {
                        g.source_point = Some(free);
                    } else {
                        g.target_point = Some(free);
                    }
                }
            }
        }
    } else if !g.relative {
        g.x += origin.x;
        g.y += origin.y;
    }
    for p in g
        .source_point
        .iter_mut()
        .chain(g.target_point.iter_mut())
        .chain(g.points.iter_mut())
    {
        shift(p, origin);
    }

    // Graph.encodeCells: a relative child copied without its parent becomes
    // absolute, at the place it was drawn.
    if g.relative && original.kind != ElementKind::Edge {
        if let Some(at) = view.position(page, &original.id) {
            g.offset = None;
            g.relative = false;
            g.x = at.x;
            g.y = at.y;
        }
    }
}

/// Why clipboard text was not accepted.
#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("the text is larger than the size limit")]
    TooLarge,
    #[error("the text is not a diagram: {0}")]
    NotADiagram(&'static str),
    #[error("{0}")]
    Import(#[from] ImportError),
    /// A file with several pages. draw.io adds them as pages; use
    /// [`crate::import`] for that.
    #[error("the text is a file with {0} pages, not a set of cells")]
    Pages(usize),
}

/// Cells read from the clipboard, with new IDs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paste {
    /// Empty when the text held one layer: draw.io merges that layer's content
    /// into the current layer. Otherwise the layers, to add under the page root
    /// (`parent` is `None`), back to front.
    pub layers: Vec<Element>,
    /// The cells, parents before children and back to front among siblings, so
    /// that inserting them in this order, each on top, reproduces the z-order.
    /// A cell with `parent: None` goes under the layer pasted into; any other
    /// parent is an ID in `elements` or `layers`.
    pub elements: Vec<Element>,
    /// Cells left out because they were not below the root (a parent that does
    /// not exist, or a cycle); draw.io does not read those either.
    pub dropped: usize,
}

impl Paste {
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    fn is_top(&self, e: &Element) -> bool {
        match e.parent.as_deref() {
            None => true,
            Some(p) => self.layers.iter().any(|l| l.id == p),
        }
    }

    /// The cells that are not inside another pasted cell.
    pub fn top_level(&self) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(|e| self.is_top(e))
    }

    /// The bounding box of the top-level cells from their geometry
    /// (`mxGraph.getBoundingBoxFromGeometry` with edges included): shapes by
    /// their rectangle, rotated; edges by their free end points and waypoints.
    pub fn bounds(&self) -> Option<Rect> {
        let mut result: Option<Rect> = None;
        for e in self.top_level() {
            let Some(g) = &e.geometry else { continue };
            let mut bbox: Option<Rect> = None;
            if e.kind == ElementKind::Edge {
                let ends = [
                    e.source.is_none().then_some(g.source_point).flatten(),
                    e.target.is_none().then_some(g.target_point).flatten(),
                ];
                for p in ends.into_iter().flatten().chain(g.points.iter().copied()) {
                    let r = Rect::new(p.x, p.y, 0.0, 0.0);
                    bbox = Some(bbox.map_or(r, |b| b.union(&r)));
                }
            } else if !g.relative {
                let mut r = g.rect();
                if let Some(o) = g.offset {
                    r.x += o.x;
                    r.y += o.y;
                }
                let angle = e.style.f64_or("rotation", 0.0);
                if angle != 0.0 {
                    r = r.rotated_bounds(angle);
                }
                bbox = Some(r);
            }
            if let Some(b) = bbox {
                result = Some(result.map_or(b, |r| r.union(&b)));
            }
        }
        result
    }

    /// Moves the top-level cells (`mxGraph.translateCell`): shapes by their
    /// position, edges by their free end points and waypoints, and a top-level
    /// cell with relative geometry by its offset, rounded.
    pub fn translate(&mut self, dx: f64, dy: f64) {
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let by = Point::new(dx, dy);
        let layers: HashSet<&str> = self.layers.iter().map(|l| l.id.as_str()).collect();
        for e in &mut self.elements {
            let top = e.parent.as_deref().is_none_or(|p| layers.contains(p));
            let Some(g) = e.geometry.as_mut().filter(|_| top) else {
                continue;
            };
            if !g.relative {
                g.x += dx;
                g.y += dy;
            }
            for p in g
                .source_point
                .iter_mut()
                .chain(g.target_point.iter_mut())
                .chain(g.points.iter_mut())
            {
                shift(p, by);
            }
            if g.relative && e.kind != ElementKind::Edge {
                let o = g.offset.unwrap_or(Point::ZERO);
                g.offset = Some(Point::new(round(o.x + dx), round(o.y + dy)));
            }
        }
    }
}

/// Decodes `%XX` sequences as `decodeURIComponent` does: a `%` that is not
/// followed by two hexadecimal digits, or bytes that are not UTF-8, are errors.
pub(crate) fn decode_uri(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(at) = bytes[i..].iter().position(|b| *b == b'%') {
        let hex = bytes.get(i + at + 1..i + at + 3)?;
        if !hex.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        i += at + 3;
    }
    percent_encoding::percent_decode_str(text)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}

/// The XML held by clipboard text, in any of the forms accepted on paste.
fn unwrap(text: &str) -> Result<String, ClipboardError> {
    if text.len() as u64 > MAX_PAGE_BYTES {
        return Err(ClipboardError::TooLarge);
    }
    // mxUtils.zapGremlins: characters XML cannot hold are removed, then trim.
    let cleaned: String = text
        .chars()
        .filter(|c| {
            let c = *c as u32;
            (c >= 32 || c == 9 || c == 10 || c == 13) && c != 0xFFFF && c != 0xFFFE
        })
        .collect();
    let mut data = cleaned.trim();
    if data.is_empty() {
        return Err(ClipboardError::NotADiagram("it is empty"));
    }
    if data.starts_with('<') {
        return Ok(data.to_owned());
    }
    // EditorUi.pasteCells: junk after URL-encoded XML is cut at the last `%3E`.
    if data.starts_with("%3C") {
        if let Some(end) = data.rfind("%3E") {
            data = &data[..end + 3];
        }
    }
    if let Some(decoded) = decode_uri(data) {
        let decoded = decoded.trim();
        if decoded.starts_with('<') {
            return Ok(decoded.to_owned());
        }
    }
    // Not accepted by draw.io on paste, but the same data: the compressed form
    // of a page (base64 of deflate of URL-encoded XML) on its own.
    match crate::decode_compressed(data, 0) {
        Ok(xml) if xml.trim_start().starts_with('<') => Ok(xml.trim().to_owned()),
        Err(ImportError::TooLarge { .. }) => Err(ClipboardError::TooLarge),
        _ => Err(ClipboardError::NotADiagram(
            "it is neither XML nor an encoded form of it",
        )),
    }
}

/// True when [`decode`] would accept `text` (`EditorUi.isCompatibleString`,
/// extended to the encoded forms).
pub fn is_clipboard_xml(text: &str) -> bool {
    let mut n = 0;
    decode(text, || {
        n += 1;
        n.to_string()
    })
    .is_ok()
}

/// Reads clipboard text: a bare `<mxGraphModel>` (what [`encode`] writes), the
/// same URL-encoded ([`encode_uri`]), a `<diagram>` or a one-page `<mxfile>`
/// with an inline or compressed page, or a compressed page on its own.
///
/// Every cell gets a new ID from `fresh_id`, which must return IDs that are
/// unique and not in use on the target page. Parents, edge terminals between
/// pasted cells and all other data are kept; a terminal that is not among the
/// pasted cells is dropped, and the edge keeps that end's free point if it has
/// one.
pub fn decode(text: &str, mut fresh_id: impl FnMut() -> String) -> Result<Paste, ClipboardError> {
    let mut xml = unwrap(text)?;
    // Editor.extractGraphModel also takes a lone <diagram>.
    if xml.starts_with("<diagram") {
        xml = format!("<mxfile>{xml}</mxfile>");
    }
    let import = crate::import_str(&xml)?;
    let page = match import.document.pages.as_slice() {
        [page] => page,
        [] => return Err(ClipboardError::NotADiagram("it has no page")),
        pages => return Err(ClipboardError::Pages(pages.len())),
    };

    let Some(root) = page.root.as_deref().and_then(|r| page.get(r)) else {
        return Ok(Paste {
            dropped: page.elements().len(),
            ..Paste::default()
        });
    };
    let children = children_of(page);
    let layers: Vec<&Element> = children.get(root.id.as_str()).cloned().unwrap_or_default();

    // Graph.importGraphModel: the content of a single layer goes into the
    // current layer; several layers are added as layers.
    let merge = layers.len() == 1;
    let mut seen: HashSet<&str> = HashSet::from([root.id.as_str()]);
    let mut kept_layers: Vec<&Element> = Vec::new();
    let mut kept: Vec<&Element> = Vec::new();
    for layer in &layers {
        let mut below = Vec::new();
        walk(layer, &children, &mut seen, &mut below);
        let mut below = below.into_iter();
        if let Some(first) = below.next() {
            if !merge {
                kept_layers.push(first);
            }
        }
        kept.extend(below);
    }

    let mut new_id: HashMap<&str, String> = HashMap::new();
    for e in kept_layers.iter().chain(kept.iter()) {
        new_id.insert(e.id.as_str(), fresh_id());
    }
    let remap = |e: &Element, parent: Option<String>| {
        let mut out = e.clone();
        out.id.clone_from(&new_id[e.id.as_str()]);
        out.parent = parent;
        let mapped = |t: &Option<String>| t.as_deref().and_then(|t| new_id.get(t).cloned());
        out.source = mapped(&e.source);
        out.target = mapped(&e.target);
        out.passthrough.retain(|(k, _)| k != "#lead");
        out
    };
    let paste = Paste {
        layers: kept_layers.iter().map(|e| remap(e, None)).collect(),
        elements: kept
            .iter()
            .map(|e| {
                let parent = e.parent.as_deref().and_then(|p| new_id.get(p).cloned());
                remap(e, parent)
            })
            .collect(),
        dropped: page.elements().len() - seen.len(),
    };
    Ok(paste)
}
