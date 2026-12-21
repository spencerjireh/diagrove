// Ported from jgraph/drawio src/main/webapp/mxgraph/src/model/mxGraphModel.js
// (add, updateEdgeParents, updateEdgeParent, getOrigin, getNearestCommonAncestor,
// setTerminal), src/main/webapp/mxgraph/src/view/mxGraph.js (cellsAdded,
// cellsRemoved, removeCells, groupCells, getBoundsForGroup, ungroupCells,
// cellsResized, cellResized, extendParent, getChildExtent,
// cellsMoved, translateCell, cellsFolded, swapBounds,
// updateAlternateBounds, getPreferredSizeForCell, getBoundingBoxFromGeometry,
// isTransparentState), src/main/webapp/mxgraph/src/model/mxGeometry.js (translate,
// rotate, swap), src/main/webapp/mxgraph/src/util/mxUtils.js (normalizeAngle,
// getBoundingBox, getRotatedPoint) and src/main/webapp/js/grapheditor/Graph.js
// (cellsRemoved, removeCellsAfterUngroup, setCellRotation, rotateCell,
// isRotatableGroup, getPreferredSizeForCell, isContainer) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2024, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: rewritten in Rust over a plain copy of one page of the Diagrove
// document model; the result is written to the replica's storage as a difference.

//! draw.io's model and graph rules for structural edits.
//!
//! An operation that moves cells between parents, adds or removes them, resizes,
//! rotates or folds them runs here, on a plain copy of the page, the way draw.io's
//! model and graph functions run on its cells: edges follow their ends to the
//! nearest common ancestor, parents grow to hold their children, and so on. The
//! result is then compared with the page and only what differs is written to
//! storage (`Replica::write_graph`), so the operation stays a small set of CRDT
//! changes.
//!
//! What draw.io reads from its view (where an edge meets a shape, the position of a
//! cell on the page) is computed from the page as it was before the operation, as
//! draw.io's view is not revalidated during one model update.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;

use crate::ops::StyleValue;

/// `Math.round`: halves go up.
pub(crate) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `mxUtils.mod`.
fn js_mod(n: f64, m: f64) -> f64 {
    ((n % m) + m) % m
}

/// `mxUtils.normalizeAngle`: the same turn between 0 and 360.
pub(crate) fn normalize_angle(angle: f64) -> f64 {
    let result = js_round(js_mod(angle, 360.0) * 1e10) / 1e10;
    if result >= 360.0 || result == 0.0 {
        0.0
    } else {
        result
    }
}

/// A number as JavaScript writes it into a style string.
pub(crate) fn js_number(v: f64) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else {
        format!("{v}")
    }
}

/// `mxUtils.getRotatedPoint`.
fn rotated_point(p: Point, cos: f64, sin: f64, c: Point) -> Point {
    let x = p.x - c.x;
    let y = p.y - c.y;
    Point::new(x * cos - y * sin + c.x, y * cos + x * sin + c.y)
}

/// `mxUtils.getBoundingBox` of a rectangle turned by `rotation` degrees about its
/// centre.
fn rotated_bounds(r: Rect, rotation: f64) -> Rect {
    if rotation == 0.0 {
        return r;
    }
    let rad = rotation.to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    let c = Point::new(r.x + r.width / 2.0, r.y + r.height / 2.0);
    let corners = [
        Point::new(r.x, r.y),
        Point::new(r.x + r.width, r.y),
        Point::new(r.x + r.width, r.y + r.height),
        Point::new(r.x, r.y + r.height),
    ]
    .map(|p| rotated_point(p, cos, sin, c));
    let (mut x0, mut y0, mut x1, mut y1) = (corners[0].x, corners[0].y, corners[0].x, corners[0].y);
    for p in &corners[1..] {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn union(a: Option<Rect>, b: Rect) -> Rect {
    a.map_or(b, |a| a.union(&b))
}

/// `mxGeometry.translate`. Edges keep `x`, `y` (`ignorePosition`).
fn translate_geometry(g: &mut Geometry, dx: f64, dy: f64, ignore_position: bool) {
    if !g.relative && !ignore_position {
        g.x += dx;
        g.y += dy;
    }
    for p in g.source_point.iter_mut().chain(g.target_point.iter_mut()) {
        p.x += dx;
        p.y += dy;
    }
    for p in &mut g.points {
        p.x += dx;
        p.y += dy;
    }
}

/// `mxGeometry.rotate`: about `c`, rounding to whole units.
fn rotate_geometry(g: &mut Geometry, angle: f64, c: Point) {
    let rad = angle.to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    if !g.relative {
        let ct = Point::new(g.x + g.width / 2.0, g.y + g.height / 2.0);
        let pt = rotated_point(ct, cos, sin, c);
        g.x = js_round(pt.x - g.width / 2.0);
        g.y = js_round(pt.y - g.height / 2.0);
    }
    for p in g
        .source_point
        .iter_mut()
        .chain(g.target_point.iter_mut())
        .chain(g.points.iter_mut())
    {
        let pt = rotated_point(*p, cos, sin, c);
        *p = Point::new(js_round(pt.x), js_round(pt.y));
    }
}

/// Whether the style names `name` as its shape, directly or as its first token
/// (a named style that sets it).
fn shape_is(style: &Style, name: &str) -> bool {
    match style.get("shape") {
        Some(s) => s == name,
        None => style.tokens().next() == Some(name),
    }
}

fn is_swimlane(style: &Style) -> bool {
    shape_is(style, "swimlane")
}

/// The named styles of draw.io's default stylesheet that draw neither a fill nor a
/// stroke.
fn named_transparent(style: &Style) -> bool {
    style
        .tokens()
        .any(|t| matches!(t, "text" | "edgeLabel" | "group"))
}

/// `mxGraph.isTransparentState`: no stroke, no fill, no image.
fn is_transparent(e: &Element) -> bool {
    let s = &e.style;
    let named = named_transparent(s);
    let fill_none = s
        .get("fillColor")
        .map_or(e.kind == ElementKind::Edge || named, |v| v == "none");
    let stroke_none = s.get("strokeColor").map_or(named, |v| v == "none");
    let image = s.get("image").is_some() || shape_is(s, "image");
    fill_none && stroke_none && !image
}

/// `getStartSize`: the title area of a swimlane, as (width, height).
fn start_size(style: &Style) -> (f64, f64) {
    let size = style.f64("startSize").unwrap_or_else(|| {
        if style.has_token("swimlane") {
            23.0
        } else {
            40.0
        }
    });
    if style.flag("horizontal", true) {
        (0.0, size)
    } else {
        (size, 0.0)
    }
}

/// Where a terminal point is computed from when a terminal is removed.
fn view_origin(page: &Page, id: &str, depth: usize) -> Option<Point> {
    let e = page.get(id)?;
    if depth > page.elements().len() || !e.visible {
        return None;
    }
    let Some(parent) = e.parent.as_deref().and_then(|p| page.get(p)) else {
        return Some(Point::default());
    };
    if parent.collapsed && parent.kind != ElementKind::Structural {
        return None;
    }
    let po = view_origin(page, &parent.id, depth + 1)?;
    let Some(g) = e.geometry.as_ref() else {
        return Some(po);
    };
    if e.kind == ElementKind::Edge {
        return Some(po);
    }
    let off = g.offset.unwrap_or_default();
    match (g.relative, parent.kind, parent.geometry.as_ref()) {
        (true, ElementKind::Shape, Some(pg)) => Some(Point::new(
            po.x + g.x * pg.width + off.x,
            po.y + g.y * pg.height + off.y,
        )),
        (true, _, _) => Some(Point::new(po.x + off.x, po.y + off.y)),
        _ => Some(Point::new(po.x + g.x + off.x, po.y + g.y + off.y)),
    }
}

/// One page's cells, edited the way draw.io's model edits its cells.
pub(crate) struct Graph<'a> {
    /// The page before the operation: what draw.io's view shows during it.
    pub page: &'a Page,
    pub root: Option<String>,
    pub cells: HashMap<String, Element>,
    kids: HashMap<String, Vec<String>>,
    /// Every cell, in document order, then cells created here in order.
    pub order: Vec<String>,
    pub removed: HashSet<String>,
    pub created: Vec<String>,
    /// Style edits in the order they were made: (id, key, value, appended).
    pub style_edits: Vec<(String, String, StyleValue, bool)>,
    grid: bool,
    grid_size: f64,
}

impl<'a> Graph<'a> {
    pub fn new(page: &'a Page) -> Self {
        let mut kids: HashMap<String, Vec<String>> = HashMap::new();
        let mut cells = HashMap::new();
        let mut order = Vec::new();
        for e in page.elements() {
            if let Some(p) = &e.parent {
                kids.entry(p.clone()).or_default().push(e.id.clone());
            }
            cells.insert(e.id.clone(), e.clone());
            order.push(e.id.clone());
        }
        let grid_size = page
            .passthrough
            .iter()
            .find(|(k, _)| k == "gridSize")
            .and_then(|(_, v)| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(10.0);
        Self {
            page,
            root: page.root.clone(),
            cells,
            kids,
            order,
            removed: HashSet::new(),
            created: Vec::new(),
            style_edits: Vec::new(),
            grid: page.settings.grid,
            grid_size,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Element> {
        if self.removed.contains(id) {
            return None;
        }
        self.cells.get(id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Element> {
        if self.removed.contains(id) {
            return None;
        }
        self.cells.get_mut(id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// The parent, if it is a cell of the page.
    pub fn parent(&self, id: &str) -> Option<String> {
        let p = self.get(id)?.parent.clone()?;
        self.contains(&p).then_some(p)
    }

    pub fn children(&self, id: &str) -> Vec<String> {
        self.kids
            .get(id)
            .map(|k| k.iter().filter(|c| self.contains(c)).cloned().collect())
            .unwrap_or_default()
    }

    pub fn child_count(&self, id: &str) -> usize {
        self.children(id).len()
    }

    fn is_edge(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| e.kind == ElementKind::Edge)
    }

    fn is_vertex(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| e.kind == ElementKind::Shape)
    }

    pub fn geometry(&self, id: &str) -> Option<&Geometry> {
        self.get(id)?.geometry.as_ref()
    }

    pub fn set_geometry(&mut self, id: &str, g: Geometry) {
        if let Some(e) = self.get_mut(id) {
            e.geometry = Some(g);
        }
    }

    fn style(&self, id: &str) -> Style {
        self.get(id).map(|e| e.style.clone()).unwrap_or_default()
    }

    fn collapsed(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| e.collapsed)
    }

    /// `setCellStyles(key, value)`: `mxUtils.setStyle` keeps the place of a key that
    /// is there and appends one that is not.
    pub fn set_style(&mut self, id: &str, key: &str, value: Option<&str>) {
        let Some(e) = self.get_mut(id) else { return };
        let before = e.style.clone();
        match value {
            Some(v) => e.style.set(key, v),
            None => e.style.remove(key),
        }
        if e.style != before {
            let append = value.is_some() && before.get(key).is_none();
            let value = value.map_or(StyleValue::Unset, |v| StyleValue::Value(v.to_owned()));
            self.style_edits
                .push((id.to_owned(), key.to_owned(), value, append));
        }
    }

    pub fn set_collapsed(&mut self, id: &str, value: bool) {
        if let Some(e) = self.get_mut(id) {
            e.collapsed = value;
        }
    }

    /// `isAncestor`: `parent` is `child` or one of its ancestors.
    pub fn is_ancestor(&self, parent: &str, child: &str) -> bool {
        let mut cur = Some(child.to_owned());
        let mut guard = 0;
        while let Some(c) = cur {
            if c == parent {
                return true;
            }
            guard += 1;
            if guard > self.order.len() {
                return false;
            }
            cur = self.parent(&c);
        }
        false
    }

    fn top(&self, id: &str) -> String {
        let mut cur = id.to_owned();
        let mut guard = 0;
        while let Some(p) = self.parent(&cur) {
            cur = p;
            guard += 1;
            if guard > self.order.len() {
                break;
            }
        }
        cur
    }

    fn depth(&self, id: &str) -> usize {
        let mut d = 0;
        let mut cur = self.parent(id);
        while let Some(p) = cur {
            d += 1;
            if d > self.order.len() {
                break;
            }
            cur = self.parent(&p);
        }
        d
    }

    /// `mxGraphModel.getOrigin`: the summed positions of a cell and its ancestors,
    /// edges not counted.
    fn origin(&self, id: Option<&str>) -> Point {
        let mut o = Point::default();
        let mut cur = id.map(str::to_owned);
        let mut guard = 0;
        while let Some(c) = cur {
            if !self.is_edge(&c) {
                if let Some(g) = self.geometry(&c) {
                    o.x += g.x;
                    o.y += g.y;
                }
            }
            guard += 1;
            if guard > self.order.len() {
                break;
            }
            cur = self.parent(&c);
        }
        o
    }

    /// `getNearestCommonAncestor`. Never the root.
    fn nearest_common_ancestor(&self, a: &str, b: &str) -> Option<String> {
        let (da, db) = (self.depth(a), self.depth(b));
        let (mut deeper, mut cell) = if da > db {
            (Some(a.to_owned()), Some(b.to_owned()))
        } else {
            (Some(b.to_owned()), Some(a.to_owned()))
        };
        for _ in 0..da.abs_diff(db) {
            deeper = deeper.and_then(|d| self.parent(&d));
        }
        if da == db {
            cell = cell.and_then(|c| self.parent(&c));
            deeper = deeper.and_then(|d| self.parent(&d));
        }
        let mut guard = 0;
        while let Some(c) = cell.clone() {
            if Some(&c) == deeper.as_ref() {
                break;
            }
            guard += 1;
            if guard > self.order.len() {
                return None;
            }
            cell = self.parent(&c);
            deeper = deeper.and_then(|d| self.parent(&d));
        }
        cell.filter(|c| self.parent(c).is_some())
    }

    /// The edges connected to `id`, in document order.
    pub fn edges_of(&self, id: &str) -> Vec<String> {
        self.order
            .iter()
            .filter(|e| {
                self.get(e).is_some_and(|e| {
                    e.kind == ElementKind::Edge
                        && (e.source.as_deref() == Some(id) || e.target.as_deref() == Some(id))
                })
            })
            .cloned()
            .collect()
    }

    fn terminal(&self, edge: &str, source: bool) -> Option<String> {
        let e = self.get(edge)?;
        let t = if source { &e.source } else { &e.target };
        t.clone().filter(|t| self.contains(t))
    }

    /// `updateEdgeParent`: moves the edge under the nearest common ancestor of its
    /// ends, keeping its points where they are on the page.
    fn update_edge_parent(&mut self, edge: &str, root: &str, skip: &HashSet<String>) {
        if skip.contains(edge) {
            return;
        }
        let mut source = self.terminal(edge, true);
        let mut target = self.terminal(edge, false);
        // The first non-relative ancestors of the ends.
        while let Some(s) = source.clone() {
            if self.is_edge(&s) || !self.geometry(&s).is_some_and(|g| g.relative) {
                break;
            }
            source = self.parent(&s);
        }
        while let Some(t) = target.clone() {
            if self.is_edge(&t) || !self.geometry(&t).is_some_and(|g| g.relative) {
                break;
            }
            target = self.parent(&t);
        }
        let (Some(source), Some(target)) = (source, target) else {
            return;
        };
        if !self.is_ancestor(root, &source) || !self.is_ancestor(root, &target) {
            return;
        }
        // Never the root (not draw.io's): an edge whose ends climb to one layer (an
        // edge label moved into a layer) would otherwise go directly under the page's
        // root, which only layers may (03 "Invariants", 08 V5).
        let cell = if source == target {
            self.parent(&source).filter(|c| self.parent(c).is_some())
        } else {
            self.nearest_common_ancestor(&source, &target)
        };
        let Some(cell) = cell else { return };
        let cell_parent = self.parent(&cell);
        let model_root = self.root.clone();
        // The last condition is not draw.io's: never move the edge below itself (M3-22).
        let ok = (cell_parent != model_root || self.is_ancestor(&cell, edge))
            && self.parent(edge).as_deref() != Some(cell.as_str())
            && !self.is_ancestor(edge, &cell);
        if !ok {
            return;
        }
        if let Some(mut g) = self.geometry(edge).cloned() {
            let o1 = self.origin(self.parent(edge).as_deref());
            let o2 = self.origin(Some(&cell));
            translate_geometry(&mut g, -(o2.x - o1.x), -(o2.y - o1.y), false);
            self.set_geometry(edge, g);
        }
        let n = self.child_count(&cell);
        self.add(&cell, edge, n, skip);
    }

    /// `updateEdgeParents`: for the edges of the cell and of its descendants, children
    /// first. Walked with an explicit stack (each cell's children listed when it is
    /// reached, as the recursive original does), so a deep tree cannot overflow the
    /// stack (M3-22).
    fn update_edge_parents(&mut self, cell: &str, root: &str, skip: &HashSet<String>) {
        let mut stack: Vec<(String, Vec<String>, usize)> =
            vec![(cell.to_owned(), self.children(cell), 0)];
        // `add` keeps the tree acyclic; the budget only guards against a damaged page.
        let mut budget = self.order.len() + 1;
        while let Some((_, kids, next)) = stack.last_mut() {
            if let Some(child) = kids.get(*next).cloned() {
                *next += 1;
                if budget == 0 {
                    continue;
                }
                budget -= 1;
                let grandchildren = self.children(&child);
                stack.push((child, grandchildren, 0));
                continue;
            }
            let (done, _, _) = stack.pop().expect("stack is not empty");
            for edge in self.edges_of(&done) {
                if self.is_ancestor(root, &edge) {
                    self.update_edge_parent(&edge, root, skip);
                }
            }
        }
    }

    /// `mxGraphModel.add`: puts `child` at `index` among the children of `parent`,
    /// then moves edges to the nearest common ancestor of their ends. Edges in
    /// `skip` are left where they are (`cellsAdded` does so for the cells it adds).
    ///
    /// Unlike draw.io, never puts a cell below itself: `updateEdgeParent` can choose a
    /// descendant of the edge as its new parent (an edge whose ends were moved under
    /// it), and that move is skipped, leaving the edge where it is (M3-22).
    pub fn add(&mut self, parent: &str, child: &str, index: usize, skip: &HashSet<String>) {
        if !self.contains(parent) || !self.contains(child) || self.is_ancestor(child, parent) {
            return;
        }
        let previous = self.get(child).and_then(|e| e.parent.clone());
        let parent_changed = previous.as_deref() != Some(parent);
        if let Some(p) = &previous {
            if let Some(list) = self.kids.get_mut(p) {
                list.retain(|c| c != child);
            }
        }
        // The index counts live children only.
        let list = self.kids.entry(parent.to_owned()).or_default();
        let mut live = 0;
        let mut at = list.len();
        for (i, c) in list.iter().enumerate() {
            if live == index {
                at = i;
                break;
            }
            if !self.removed.contains(c) && self.cells.contains_key(c) {
                live += 1;
            }
        }
        list.insert(at, child.to_owned());
        if let Some(e) = self.cells.get_mut(child) {
            e.parent = Some(parent.to_owned());
        }
        if parent_changed {
            let root = self.top(child);
            self.update_edge_parents(child, &root, skip);
        }
    }

    /// `mxGraphModel.setTerminal`, then `updateEdgeParent`.
    pub fn set_terminal(&mut self, edge: &str, terminal: Option<&str>, source: bool) {
        let Some(e) = self.get_mut(edge) else { return };
        let slot = if source { &mut e.source } else { &mut e.target };
        let changed = slot.as_deref() != terminal;
        *slot = terminal.map(str::to_owned);
        if changed {
            let root = self.top(edge);
            self.update_edge_parent(edge, &root, &HashSet::new());
        }
    }

    /// Creates a cell (it is added with `cells_added`).
    pub fn create(&mut self, element: Element) {
        let id = element.id.clone();
        self.cells.insert(
            id.clone(),
            Element {
                parent: None,
                ..element
            },
        );
        self.order.push(id.clone());
        self.created.push(id);
    }

    /// `mxGraphModel.remove`: the cell and everything below it.
    pub fn remove(&mut self, id: &str) {
        if !self.contains(id) {
            return;
        }
        let mut stack = vec![id.to_owned()];
        let mut all = Vec::new();
        while let Some(c) = stack.pop() {
            stack.extend(self.children(&c));
            all.push(c);
        }
        for c in all {
            self.removed.insert(c);
        }
    }

    /// `getAllEdges`: edges connected to the cells or their descendants.
    fn all_edges(&self, cells: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for c in cells {
            out.extend(self.edges_of(c));
            out.extend(self.all_edges(&self.children(c)));
        }
        out
    }

    /// `cellsAdded` with no terminals. draw.io's editor turns `constrainChildren`
    /// off, so the constraint step does nothing and is left out.
    pub fn cells_added(
        &mut self,
        cells: &[String],
        parent: &str,
        index: usize,
        absolute: bool,
        extend: bool,
    ) {
        let o1 = if absolute {
            view_origin(self.page, parent, 0)
        } else {
            None
        };
        let skip: HashSet<String> = cells.iter().cloned().collect();
        let mut index = index;
        for (i, cell) in cells.iter().enumerate() {
            let previous = self.parent(cell);
            if let Some(o1) = o1 {
                if cell != parent && previous.as_deref() != Some(parent) {
                    let o2 = previous
                        .as_deref()
                        .and_then(|p| view_origin(self.page, p, 0))
                        .unwrap_or_default();
                    if let Some(mut g) = self.geometry(cell).cloned() {
                        let edge = self.is_edge(cell);
                        translate_geometry(&mut g, o2.x - o1.x, o2.y - o1.y, edge);
                        self.set_geometry(cell, g);
                    }
                }
            }
            if previous.as_deref() == Some(parent) && index + i > self.child_count(parent) {
                index = index.saturating_sub(1);
            }
            self.add(parent, cell, index + i, &skip);
            if extend && self.is_extend_parent(cell) {
                self.extend_parent(cell);
            }
        }
    }

    fn is_extend_parent(&self, cell: &str) -> bool {
        if self.is_edge(cell) {
            return false;
        }
        match self.parent(cell) {
            Some(p) => {
                let style = self.style(&p);
                if style.get("transparentBounds") == Some("1") {
                    return false;
                }
                if let Some(v) = style.get("expand") {
                    return v != "0";
                }
                !shape_is(&style, "table") && !shape_is(&style, "tableRow")
            }
            None => true,
        }
    }

    /// `getChildExtent`: the right and bottom edge of the child in its parent,
    /// using the bounds of the turned shape when it is rotated.
    fn child_extent(&self, cell: &str, g: &Geometry) -> Point {
        let rotation = self.style(cell).f64_or("rotation", 0.0);
        if rotation % 360.0 != 0.0 {
            let b = rotated_bounds(g.rect(), rotation);
            return Point::new(
                js_round((b.x + b.width) * 100.0) / 100.0,
                js_round((b.y + b.height) * 100.0) / 100.0,
            );
        }
        Point::new(g.x + g.width, g.y + g.height)
    }

    /// `extendParent`: grows the parent to the right and down to hold the child.
    pub fn extend_parent(&mut self, cell: &str) {
        let Some(parent) = self.parent(cell) else {
            return;
        };
        let Some(p) = self.geometry(&parent).cloned() else {
            return;
        };
        if self.collapsed(&parent) {
            return;
        }
        let Some(g) = self.geometry(cell).cloned() else {
            return;
        };
        if g.relative {
            return;
        }
        let (pe, ps) = padding(&self.style(&parent));
        let extent = self.child_extent(cell, &g);
        if p.width < extent.x + pe || p.height < extent.y + ps {
            let bounds = Rect::new(
                p.x,
                p.y,
                p.width.max(extent.x + pe),
                p.height.max(extent.y + ps),
            );
            self.cells_resized(&[parent], &[bounds]);
        }
    }

    /// `cellsResized` (not recursive).
    pub fn cells_resized(&mut self, cells: &[String], bounds: &[Rect]) {
        for (cell, b) in cells.iter().zip(bounds) {
            self.cell_resized(cell, *b);
            if self.is_extend_parent(cell) {
                self.extend_parent(cell);
            }
        }
    }

    /// `cellResized`.
    fn cell_resized(&mut self, cell: &str, b: Rect) {
        let Some(prev) = self.geometry(cell).cloned() else {
            return;
        };
        if prev.x == b.x && prev.y == b.y && prev.width == b.width && prev.height == b.height {
            return;
        }
        let mut g = prev.clone();
        if g.relative {
            if let Some(off) = g.offset.as_mut() {
                off.x += b.x - prev.x;
                off.y += b.y - prev.y;
            }
        } else {
            g.x = b.x;
            g.y = b.y;
        }
        g.width = b.width;
        g.height = b.height;
        self.set_geometry(cell, g);
    }

    /// `translateCell` (negative coordinates are allowed).
    pub fn translate_cell(&mut self, cell: &str, dx: f64, dy: f64) {
        let Some(mut g) = self.geometry(cell).cloned() else {
            return;
        };
        let edge = self.is_edge(cell);
        translate_geometry(&mut g, dx, dy, edge);
        if g.relative && !edge {
            let (mut dx, mut dy) = (dx, dy);
            let angle = self
                .parent(cell)
                .filter(|p| self.is_vertex(p))
                .map_or(0.0, |p| self.style(&p).f64_or("rotation", 0.0));
            if angle != 0.0 {
                let rad = (-angle).to_radians();
                let pt = rotated_point(Point::new(dx, dy), rad.cos(), rad.sin(), Point::default());
                dx = pt.x;
                dy = pt.y;
            }
            g.offset = Some(match g.offset {
                None => Point::new(js_round(dx), js_round(dy)),
                Some(o) => Point::new(js_round(o.x + dx), js_round(o.y + dy)),
            });
        }
        self.set_geometry(cell, g);
    }

    /// `getBoundingBoxFromGeometry` (`ancestors` are the cells themselves).
    pub fn bounding_box(&self, cells: &[String], include_edges: bool) -> Option<Rect> {
        let set: HashSet<&str> = cells.iter().map(String::as_str).collect();
        let mut result: Option<Rect> = None;
        for cell in cells {
            let Some(e) = self.get(cell) else { continue };
            if !include_edges && e.kind != ElementKind::Shape {
                continue;
            }
            let Some(g) = &e.geometry else { continue };
            let parent = self.parent(cell);
            let parent_in_set = parent.as_deref().is_some_and(|p| set.contains(p));
            let parent_box = |me: &Self| -> Option<Rect> {
                let p = parent.as_deref()?;
                if !me.is_vertex(p) {
                    return None;
                }
                me.parent_box(p, &set, 0)
            };
            let mut bbox: Option<Rect> = None;
            if e.kind == ElementKind::Edge {
                let mut add = |p: Option<Point>| {
                    if let Some(p) = p {
                        bbox = Some(union(bbox, Rect::new(p.x, p.y, 0.0, 0.0)));
                    }
                };
                if e.source.as_deref().is_none_or(|s| !self.contains(s)) {
                    add(g.source_point);
                }
                if e.target.as_deref().is_none_or(|t| !self.contains(t)) {
                    add(g.target_point);
                }
                for p in &g.points {
                    add(Some(*p));
                }
                if let (Some(b), true) = (bbox.as_mut(), parent_in_set) {
                    if let Some(t) = parent_box(self) {
                        b.x += t.x;
                        b.y += t.y;
                    }
                }
            } else if e.kind == ElementKind::Shape {
                if g.relative {
                    if let Some(t) = parent_box(self) {
                        let mut b = Rect::new(g.x * t.width, g.y * t.height, g.width, g.height);
                        if parent_in_set {
                            b.x += t.x;
                            b.y += t.y;
                        }
                        bbox = Some(b);
                    }
                } else {
                    let mut b = g.rect();
                    if parent_in_set {
                        if let Some(t) = parent_box(self) {
                            b.x += t.x;
                            b.y += t.y;
                        }
                    }
                    bbox = Some(b);
                }
                // draw.io's own result leaves rotation out of these bounds.
                if let (Some(b), Some(off)) = (bbox.as_mut(), g.offset) {
                    b.x += off.x;
                    b.y += off.y;
                }
            }
            if let Some(b) = bbox {
                result = Some(union(result, b));
            }
        }
        result
    }

    /// `getParentBoundingBoxFromGeometry`: a vertex's box, offset by its own
    /// ancestors among the cells.
    fn parent_box(&self, id: &str, set: &HashSet<&str>, depth: usize) -> Option<Rect> {
        let g = self.geometry(id)?;
        if depth > self.order.len() {
            return None;
        }
        let parent = self.parent(id);
        let pbox = parent
            .as_deref()
            .filter(|p| self.is_vertex(p))
            .and_then(|p| self.parent_box(p, set, depth + 1));
        let mut b = if g.relative {
            let t = pbox?;
            Rect::new(g.x * t.width, g.y * t.height, g.width, g.height)
        } else {
            g.rect()
        };
        if let (Some(t), true) = (pbox, parent.as_deref().is_some_and(|p| set.contains(p))) {
            b.x += t.x;
            b.y += t.y;
        }
        Some(b)
    }

    /// `removeCells` with `cellsRemoved`, draw.io's own removal: edges that stay
    /// get a free point where they met the removed shape.
    pub fn remove_cells(&mut self, cells: &[String], include_edges: bool) {
        let mut cells: Vec<String> = cells.to_vec();
        let mut seen: HashSet<String> = cells.iter().cloned().collect();
        if include_edges {
            // Edges of the cells and of their descendants, and the edges that end
            // on those edges, and so on.
            let mut i = 0;
            while i < cells.len() {
                for e in self.all_edges(&cells[i..=i]) {
                    if seen.insert(e.clone()) {
                        cells.push(e);
                    }
                }
                i += 1;
            }
        } else {
            // Edges draw.io does not show cannot be updated; they go.
            for e in self.all_edges(&cells) {
                if !seen.contains(&e) && !self.shown(&e) {
                    seen.insert(e.clone());
                    cells.push(e);
                }
            }
        }
        self.cells_removed(cells);
    }

    /// Whether draw.io's view has a state for the cell.
    fn shown(&self, id: &str) -> bool {
        view_origin(self.page, id, 0).is_some()
    }

    /// Graph.cellsRemoved, then mxGraph.cellsRemoved.
    pub fn cells_removed(&mut self, mut cells: Vec<String>) {
        let mut dict: HashSet<String> = cells.iter().cloned().collect();
        // A transparent parent whose children all go is removed with them.
        let mut parents = Vec::new();
        for c in &cells {
            if let Some(p) = self.parent(c) {
                if dict.insert(p.clone()) {
                    parents.push(p);
                }
            }
        }
        for p in parents {
            let Some(e) = self.get(&p) else { continue };
            if e.kind == ElementKind::Structural || !self.shown(&p) {
                continue;
            }
            let transparent = is_transparent(e) || e.style.get("transparentBounds") == Some("1");
            if transparent && self.children(&p).iter().all(|c| cells.contains(c)) {
                cells.push(p);
            }
        }
        let gone: HashSet<String> = cells.iter().cloned().collect();
        let page = self.page;
        for cell in &cells {
            for edge in self.all_edges(std::slice::from_ref(cell)) {
                // draw.io keeps a dictionary of edges already handled, so an edge
                // whose two ends go with different removed cells is disconnected
                // from the first only and keeps a reference to a cell that is gone.
                // Diagrove disconnects it from both: a terminal must exist.
                if gone.contains(&edge) {
                    continue;
                }
                for source in [true, false] {
                    self.disconnect_terminal(page, &edge, source, cell);
                }
            }
            self.remove(cell);
        }
    }

    fn disconnect_terminal(&mut self, page: &Page, edge: &str, source: bool, removed: &str) {
        let Some(g) = self.geometry(edge).cloned() else {
            return;
        };
        let Some(terminal) = self.terminal(edge, source) else {
            return;
        };
        if !self.is_ancestor(removed, &terminal) {
            return;
        }
        let point = self.free_point(page, edge, &terminal, source);
        let mut g = g;
        if source {
            g.source_point = Some(point);
        } else {
            g.target_point = Some(point);
        }
        self.set_geometry(edge, g);
        self.set_terminal(edge, None, source);
    }

    /// Where the edge's end goes when its terminal is removed: the end of its route
    /// as shown, in the edge's coordinates; the terminal's centre when the edge has
    /// no route.
    fn free_point(&self, page: &Page, edge: &str, terminal: &str, source: bool) -> Point {
        let edge_origin = view_origin(page, edge, 0);
        if let (Some(route), Some(o)) = (diagrove_scene::edge_route(page, edge), edge_origin) {
            if let Some(p) = if source { route.first() } else { route.last() } {
                return Point::new(p.x - o.x, p.y - o.y);
            }
        }
        let geometry_origin = |id: &str| -> Point {
            let mut o = Point::default();
            let mut cur = self.parent(id);
            while let Some(p) = cur {
                if let Some(g) = self.geometry(&p).filter(|g| !g.relative) {
                    if !self.is_edge(&p) {
                        o.x += g.x;
                        o.y += g.y;
                    }
                }
                cur = self.parent(&p);
            }
            o
        };
        let eo = geometry_origin(edge);
        if let (Some(to), Some(tg)) = (view_origin(page, terminal, 0), self.geometry(terminal)) {
            if self.is_vertex(terminal) {
                return Point::new(to.x + tg.width / 2.0 - eo.x, to.y + tg.height / 2.0 - eo.y);
            }
        }
        if let Some(tg) = self.geometry(terminal).filter(|g| !g.relative) {
            if !self.is_edge(terminal) {
                let to = geometry_origin(terminal);
                return Point::new(
                    to.x + tg.x + tg.width / 2.0 - eo.x,
                    to.y + tg.y + tg.height / 2.0 - eo.y,
                );
            }
        }
        let mut anchor = self.parent(terminal);
        while let Some(a) = anchor {
            if let Some(ag) = self.geometry(&a).filter(|g| !g.relative) {
                if !self.is_edge(&a) {
                    let ao = geometry_origin(&a);
                    return Point::new(
                        ao.x + ag.x + ag.width / 2.0 - eo.x,
                        ao.y + ag.y + ag.height / 2.0 - eo.y,
                    );
                }
            }
            anchor = self.parent(&a);
        }
        let eg = self.geometry(edge);
        Point::new(
            eg.map_or(0.0, |g| g.x) + if source { -60.0 } else { 60.0 },
            eg.map_or(0.0, |g| g.y),
        )
    }

    /// `groupCells` with a group made by the caller (not yet in the model).
    pub fn group_cells(&mut self, group: &str, cells: &[String]) -> bool {
        let Some(mut bounds) = self.bounding_box(cells, true) else {
            return false;
        };
        let style = self.style(group);
        if is_swimlane(&style) {
            let (sw, sh) = start_size(&style);
            bounds.x -= sw;
            bounds.y -= sh;
            bounds.width += sw;
            bounds.height += sh;
        }
        let Some(parent) = self.parent(&cells[0]) else {
            return false;
        };
        let mut g = self.geometry(group).cloned().unwrap_or_default();
        g.x = bounds.x;
        g.y = bounds.y;
        g.width = bounds.width;
        g.height = bounds.height;
        self.set_geometry(group, g);
        let n = self.child_count(&parent);
        self.cells_added(&[group.to_owned()], &parent, n, false, false);
        self.cells_added(cells, group, 0, false, false);
        for c in cells {
            self.translate_cell(c, -bounds.x, -bounds.y);
        }
        true
    }

    /// `ungroupCells` for one cell, then the editor's Ungroup action: a group that is
    /// drawn stays, as a shape that is no container.
    pub fn ungroup(&mut self, cell: &str) {
        let children = self.children(cell);
        if !children.is_empty() {
            let Some(parent) = self.parent(cell) else {
                return;
            };
            let n = self.child_count(&parent);
            self.cells_added(&children, &parent, n, true, true);
            for c in &children {
                if !self.is_vertex(c) {
                    continue;
                }
                let origin = view_origin(self.page, c, 0);
                if let (Some(o), Some(mut g)) = (origin, self.geometry(c).cloned()) {
                    if g.relative {
                        g.x = o.x;
                        g.y = o.y;
                        g.relative = false;
                        self.set_geometry(c, g);
                    }
                }
            }
        }
        // Graph.removeCellsAfterUngroup: only groups that draw nothing go.
        let removable = self.get(cell).is_some_and(|e| {
            self.shown(cell) && (is_transparent(e) || e.style.get("transparentBounds") == Some("1"))
        });
        if removable {
            let mut cells = vec![cell.to_owned()];
            for e in self.all_edges(&cells) {
                if !cells.contains(&e) {
                    cells.push(e);
                }
            }
            self.cells_removed(cells);
        }
        if self.contains(cell) && self.child_count(cell) == 0 && self.is_vertex(cell) {
            self.set_style(cell, "container", Some("0"));
        }
    }

    /// Graph.setCellRotation.
    pub fn set_cell_rotation(&mut self, cell: &str, angle: f64) {
        let style = self.style(cell);
        let rotatable_group = self.is_vertex(cell)
            && self.child_count(cell) > 0
            && !shape_is(&style, "table")
            && !shape_is(&style, "tableRow")
            && !shape_is(&style, "tableCell")
            && !is_swimlane(&style);
        if rotatable_group {
            let current = finite_rotation(&style);
            let mut delta = 0.0;
            if normalize_angle(angle) != normalize_angle(current) {
                delta = ((angle % 360.0) - (current % 360.0)) % 360.0;
            }
            self.rotate_cell(cell, delta, None);
        } else {
            self.set_style(cell, "rotation", Some(&js_number(normalize_angle(angle))));
        }
    }

    /// Graph.rotateCell: turns a cell and its children about the centre of the
    /// parent it is called for, as one rigid body.
    fn rotate_cell(&mut self, cell: &str, angle: f64, parent: Option<&str>) {
        if angle == 0.0 || !(self.is_vertex(cell) || self.is_edge(cell)) {
            return;
        }
        if !self.is_edge(cell) {
            let total = normalize_angle(finite_rotation(&self.style(cell)) + angle);
            self.set_style(cell, "rotation", Some(&js_number(total)));
        }
        let Some(mut g) = self.geometry(cell).cloned() else {
            return;
        };
        if let Some(p) = parent {
            if let Some(pg) = self.geometry(p).cloned() {
                if !self.is_edge(p) {
                    rotate_geometry(&mut g, angle, Point::new(pg.width / 2.0, pg.height / 2.0));
                    self.set_geometry(cell, g.clone());
                }
            }
        }
        if (self.is_vertex(cell) && !g.relative) || self.is_edge(cell) {
            for child in self.children(cell) {
                self.rotate_cell(&child, angle, Some(cell));
            }
        }
    }

    /// `cellsFolded` for one cell (`checkFoldable` off), with draw.io's preferred
    /// size for a collapsed cell that has no alternate bounds.
    pub fn fold(&mut self, cell: &str, collapse: bool) {
        if self.collapsed(cell) == collapse {
            return;
        }
        self.set_collapsed(cell, collapse);
        // swapBounds
        if let Some(mut g) = self.geometry(cell).cloned() {
            let style = self.style(cell);
            let mut alt = g.alternate_bounds.unwrap_or_else(|| {
                let (w, h) = self.preferred_size(cell).unwrap_or((g.width, g.height));
                Rect::new(0.0, 0.0, w, h)
            });
            alt.x = g.x;
            alt.y = g.y;
            let alpha = style.f64_or("rotation", 0.0).to_radians();
            if alpha != 0.0 {
                let dx = alt.x + alt.width / 2.0 - (g.x + g.width / 2.0);
                let dy = alt.y + alt.height / 2.0 - (g.y + g.height / 2.0);
                let (cos, sin) = (alpha.cos(), alpha.sin());
                let dx2 = cos * dx - sin * dy;
                let dy2 = sin * dx + cos * dy;
                alt.x += dx2 - dx;
                alt.y += dy2 - dy;
            }
            let old = Rect::new(g.x, g.y, g.width, g.height);
            g.x = alt.x;
            g.y = alt.y;
            g.width = alt.width;
            g.height = alt.height;
            g.alternate_bounds = Some(old);
            self.set_geometry(cell, g);
        }
        if self.is_extend_parent(cell) {
            self.extend_parent(cell);
        }
    }

    fn snap(&self, v: f64) -> f64 {
        if self.grid {
            js_round(v / self.grid_size) * self.grid_size
        } else {
            v
        }
    }

    /// Graph.getPreferredSizeForCell on a vertex (no shape-inside text flow).
    fn preferred_size(&self, cell: &str) -> Option<(f64, f64)> {
        let e = self.get(cell)?;
        if e.kind == ElementKind::Edge {
            return None;
        }
        let style = &e.style;
        let named = |key: &str| -> Option<f64> {
            style.f64(key).or_else(|| {
                (style.has_token("swimlane")).then_some(())?;
                match key {
                    "fontSize" => Some(12.0),
                    "fontStyle" => Some(1.0),
                    "startSize" => Some(23.0),
                    _ => None,
                }
            })
        };
        let font_size = named("fontSize").unwrap_or(11.0);
        let spacing = style.f64_or("spacing", 2.0);
        let mut dx =
            2.0 * spacing + style.f64_or("spacingLeft", 2.0) + style.f64_or("spacingRight", 2.0);
        let dy =
            2.0 * spacing + style.f64_or("spacingTop", 2.0) + style.f64_or("spacingBottom", 2.0);
        // The folding icon of a container.
        let container = if is_swimlane(style) {
            style.get("container") != Some("0")
        } else {
            style.get("container") == Some("1")
        };
        if container && style.get("collapsible") != Some("0") {
            dx += 9.0 + 8.0;
        }
        let label = plain_label(&e.label, style.flag("html", false));
        let (mut w, mut h) = if label.is_empty() {
            let gs2 = 4.0 * self.grid_size;
            (gs2, gs2)
        } else {
            let font_style = named("fontStyle").unwrap_or(0.0) as i64;
            let (tw, th) = text_size(&label, font_size, font_style & 1 != 0, font_style & 2 != 0);
            let (mut w, mut h) = (tw + dx, th + dy);
            if !style.flag("horizontal", true) {
                std::mem::swap(&mut w, &mut h);
            }
            if self.grid {
                w = self.snap(w + self.grid_size / 2.0);
                h = self.snap(h + self.grid_size / 2.0);
            }
            (w, h)
        };
        w += 10.0;
        h += 4.0;
        if self.grid {
            w = self.snap(w);
            h = self.snap(h);
        }
        if let Some(start) = named("startSize").filter(|s| *s > 0.0) {
            h = h.max(start);
        }
        Some((w, h))
    }
}

/// `mxUtils.parsePadding` of `groupPadding`: the east and south values.
fn padding(style: &Style) -> (f64, f64) {
    let Some(v) = style.get("groupPadding") else {
        return (0.0, 0.0);
    };
    let parts: Vec<f64> = v
        .split([',', ' '])
        .filter(|s| !s.is_empty())
        .map(|s| s.trim().parse::<f64>().unwrap_or(0.0))
        .collect();
    match parts.len() {
        0 => (0.0, 0.0),
        1 => (parts[0], parts[0]),
        2 => (parts[1], parts[0]),
        3 => (parts[1], parts[2]),
        _ => (parts[1], parts[2]),
    }
}

/// Graph.getFiniteRotation.
fn finite_rotation(style: &Style) -> f64 {
    style.f64("rotation").unwrap_or(0.0)
}

/// The text of a label as measured: markup removed for an HTML label.
fn plain_label(label: &str, html: bool) -> String {
    if !html {
        return label.to_owned();
    }
    let mut out = String::new();
    let mut rest = label;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[i + 1..i + j].trim().to_ascii_lowercase();
        if tag.starts_with("br") || tag.starts_with("div") || tag.starts_with("/div") {
            out.push('\n');
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .trim_matches('\n')
        .to_owned()
}

/// `mxUtils.getSizeForString` in the default font, as whole pixels.
fn text_size(text: &str, size: f64, bold: bool, italic: bool) -> (f64, f64) {
    static FONTS: OnceLock<diagrove_text::Fonts> = OnceLock::new();
    let fonts = FONTS.get_or_init(diagrove_text::Fonts::bundled);
    let layout = fonts.layout(text, &diagrove_text::TextStyle { size, bold, italic }, None);
    (layout.width.ceil(), layout.height.ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_normalize_like_draw_io() {
        assert_eq!(normalize_angle(-30.0), 330.0);
        assert_eq!(normalize_angle(360.0), 0.0);
        assert_eq!(normalize_angle(90.0), 90.0);
        assert_eq!(js_number(90.0), "90");
        assert_eq!(js_number(1.5), "1.5");
    }

    #[test]
    fn padding_takes_east_and_south() {
        assert_eq!(padding(&Style::parse("groupPadding=5")), (5.0, 5.0));
        assert_eq!(padding(&Style::parse("groupPadding=1,2,3,4")), (2.0, 3.0));
    }
}
