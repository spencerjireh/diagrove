// The gestures and commands here follow jgraph/drawio
// mxgraph/src/handler/mxGraphHandler.js, mxgraph/src/handler/mxVertexHandler.js,
// mxgraph/src/view/mxGraph.js, js/grapheditor/Graph.js, js/grapheditor/Actions.js
// and js/grapheditor/EditorUi.js at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: reimplemented in Rust for Diagrove; edits are expressed as replica
// operations instead of model transactions.

//! Edits as operations.
//!
//! Nothing here changes a document. A drag builds a [`Draft`] of the geometries it
//! would set ([`Gesture`]); when the pointer is released the draft becomes a list of
//! [`Op`]s that the editor applies to the replica as one undo step. The menu
//! commands (delete, duplicate, order, group) are built the same way.

use std::collections::{HashMap, HashSet};

use diagrove_compat_drawio::clipboard::Paste;
use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_replica::{ElementInit, End, Op, Place, StyleValue};

use crate::geometry::{
    absolute_rect, is_recursive_resize, move_cells, resize_cell, resize_vertex, rotate_cell,
    rotation_at, rotation_delta, rotation_handle, round_length, snap_delta, topmost, Draft, Handle,
    Model, ResizeOptions, RotationStart, GRID,
};
use crate::guides::{guide_move, guide_rect, GuideLine, GuideState};

/// Selections larger than this (descendants included) are dragged as outlines
/// instead of being redrawn live (`mxGraphHandler.maxLivePreview`, as draw.io sets it).
pub const MAX_LIVE_PREVIEW: usize = 32;
/// Distance of the rotation handle from the top right corner, in screen points.
pub const ROTATION_HANDLE_SPACING: f64 = 12.0;

/// Modifier keys during a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    /// Ctrl, or Cmd on a Mac.
    pub ctrl: bool,
}

/// What a press on the canvas grabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Move,
    Resize(Handle),
    Rotate,
}

#[derive(Clone, Debug)]
enum Kind {
    Move {
        ids: Vec<String>,
        bounds: Option<Rect>,
        states: Vec<GuideState>,
    },
    Resize {
        id: String,
        handle: Handle,
    },
    Rotate {
        id: String,
        center: Point,
        start: RotationStart,
    },
}

/// A drag on the selection, from press to release.
#[derive(Clone, Debug)]
pub struct Gesture {
    kind: Kind,
    start: Point,
    pub draft: Draft,
    /// Alignment guides to show.
    pub lines: Vec<GuideLine>,
    pub distances: Vec<(Point, Point)>,
    /// Too many cells to redraw live: show outlines only.
    pub outline_only: bool,
    /// The rotation being set, for the status line.
    pub angle: Option<f64>,
}

fn rotation(e: &Element) -> f64 {
    let r = e.style.f64_or("rotation", 0.0);
    if r.is_finite() {
        r
    } else {
        0.0
    }
}

fn count_descendants(m: &Model, id: &str, limit: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        count += 1;
        if count > limit {
            break;
        }
        stack.extend(m.index.children(id).iter().map(String::as_str));
    }
    count
}

impl Gesture {
    /// Starts a drag of `target` at `point`. `None` when the selection has nothing
    /// that can be dragged that way. `zoom` is screen points per page unit.
    pub fn begin(
        m: &Model,
        selection: &[String],
        target: Target,
        point: Point,
        zoom: f64,
        sheet: Option<Rect>,
    ) -> Option<Self> {
        let none = Draft::default();
        let kind = match target {
            Target::Move => {
                let movable: Vec<String> = selection
                    .iter()
                    .filter(|id| m.is_movable(id))
                    .cloned()
                    .collect();
                let ids = topmost(m, &movable);
                if ids.is_empty() {
                    return None;
                }
                let moved: HashSet<&str> = ids.iter().map(String::as_str).collect();
                let mut bounds: Option<Rect> = None;
                for id in &ids {
                    let Some(e) = m.get(id).filter(|e| e.kind == ElementKind::Shape) else {
                        continue;
                    };
                    if let Some(r) = absolute_rect(m, &none, id) {
                        let r = r.rotated_bounds(rotation(e));
                        bounds = Some(bounds.map_or(r, |b| b.union(&r)));
                    }
                }
                // getGuideStates: the vertices under the default parent that have an
                // absolute geometry, without the ones being moved.
                let mut states = Vec::new();
                if let Some(layer) = m.page.layers().first() {
                    let mut stack: Vec<&str> = vec![layer.id.as_str()];
                    while let Some(id) = stack.pop() {
                        for child in m.index.children(id) {
                            if moved.contains(child.as_str()) {
                                continue;
                            }
                            stack.push(child);
                            let Some(e) = m.get(child) else { continue };
                            let absolute = e.geometry.as_ref().is_some_and(|g| !g.relative);
                            if e.kind == ElementKind::Shape && absolute && e.visible {
                                if let Some(r) = absolute_rect(m, &none, child) {
                                    states.push(GuideState {
                                        rect: guide_rect(r, rotation(e)),
                                        cell: true,
                                    });
                                }
                            }
                        }
                    }
                }
                if let Some(sheet) = sheet {
                    states.push(GuideState {
                        rect: sheet,
                        cell: false,
                    });
                }
                Kind::Move {
                    ids,
                    bounds,
                    states,
                }
            }
            Target::Resize(handle) => {
                let id = selection.first().filter(|id| m.is_resizable(id))?;
                m.get(id)?.geometry.as_ref()?;
                Kind::Resize {
                    id: id.clone(),
                    handle,
                }
            }
            Target::Rotate => {
                let id = selection.first().filter(|id| m.is_rotatable(id))?;
                let rect = absolute_rect(m, &none, id)?;
                let handle = rotation_handle(rect, ROTATION_HANDLE_SPACING / zoom);
                Kind::Rotate {
                    id: id.clone(),
                    center: rect.center(),
                    start: RotationStart::new(handle, rect.center()),
                }
            }
        };
        let cells = match &kind {
            Kind::Move { ids, .. } => ids
                .iter()
                .map(|id| count_descendants(m, id, MAX_LIVE_PREVIEW))
                .sum(),
            Kind::Resize { id, .. } | Kind::Rotate { id, .. } => {
                count_descendants(m, id, MAX_LIVE_PREVIEW)
            }
        };
        Some(Self {
            kind,
            start: point,
            draft: Draft::default(),
            lines: Vec::new(),
            distances: Vec::new(),
            outline_only: cells > MAX_LIVE_PREVIEW,
            angle: None,
        })
    }

    pub fn is_move(&self) -> bool {
        matches!(self.kind, Kind::Move { .. })
    }

    /// The pointer is at `point`: works out what the drag would set.
    pub fn drag(&mut self, m: &Model, point: Point, mods: Mods, zoom: f64) {
        let grid = (!mods.alt).then_some(GRID);
        let mut draft = Draft::default();
        self.lines.clear();
        self.distances.clear();
        self.angle = None;
        let pointer = Point::new(point.x - self.start.x, point.y - self.start.y);
        match &self.kind {
            Kind::Move {
                ids,
                bounds,
                states,
            } => {
                let mut delta = pointer;
                if let Some(bounds) = *bounds {
                    // Guides are off with Alt and while Shift constrains the move.
                    if !mods.alt && !mods.shift {
                        let guided = guide_move(states, bounds, delta, grid, zoom);
                        delta = guided.delta;
                        self.lines = guided.lines;
                        self.distances = guided.distances;
                    } else {
                        delta = snap_delta(delta, bounds, grid, (false, false));
                    }
                } else if let Some(g) = grid {
                    delta = Point::new(
                        crate::geometry::snap(delta.x, g),
                        crate::geometry::snap(delta.y, g),
                    );
                }
                if mods.shift {
                    if delta.x.abs() > delta.y.abs() {
                        delta.y = 0.0;
                    } else {
                        delta.x = 0.0;
                    }
                }
                move_cells(
                    m,
                    &mut draft,
                    ids,
                    round_length(delta.x),
                    round_length(delta.y),
                );
            }
            Kind::Resize { id, handle } => {
                let Some(e) = m.get(id) else { return };
                let Some(geo) = e.geometry.as_ref() else {
                    return;
                };
                let centered = e.style.get("resizeCentered") == Some("1");
                let recurse = is_recursive_resize(m, id) && !mods.alt;
                // updateMinBounds: a container cannot become smaller than its children.
                let min_bounds = (!recurse)
                    .then(|| {
                        m.index
                            .children(id)
                            .iter()
                            .filter(|c| m.get(c).is_some_and(|c| c.kind == ElementKind::Shape))
                            .filter_map(|c| m.get(c)?.geometry.as_ref().filter(|g| !g.relative))
                            .map(Geometry::rect)
                            .reduce(|a, b| a.union(&b))
                    })
                    .flatten()
                    .map(|children| (children, Point::new(geo.x, geo.y)));
                let options = ResizeOptions {
                    grid,
                    // A live Mermaid block keeps its proportions unless Shift is held
                    // (docs/specs/06-mermaid.md, "Editor").
                    constrained: if crate::mermaid::is_block(e) {
                        !mods.shift
                    } else {
                        mods.shift || e.style.get("aspect") == Some("fixed")
                    },
                    centered: centered != mods.ctrl,
                    rotation: rotation(e),
                    min_bounds,
                };
                let resized = resize_vertex(geo.rect(), pointer, *handle, e.collapsed, &options);
                if resized.bounds != geo.rect() {
                    resize_cell(m, &mut draft, id, &resized, recurse);
                }
            }
            Kind::Rotate { id, center, start } => {
                let target = rotation_at(*center, point, *start, !mods.alt, zoom);
                let current = m.get(id).map_or(0.0, rotation);
                let delta = rotation_delta(current, target);
                rotate_cell(m, &mut draft, id, delta);
                self.angle = Some(target);
            }
        }
        self.draft = draft;
    }

    /// Outlines of the shapes the drag changes: unrotated rectangle and rotation.
    pub fn outlines(&self, m: &Model) -> Vec<(Rect, f64)> {
        self.draft
            .touched()
            .iter()
            .filter(|id| m.get(id).is_some_and(|e| e.kind == ElementKind::Shape))
            .filter_map(|id| {
                Some((
                    absolute_rect(m, &self.draft, id)?,
                    self.draft.rotation(m, id),
                ))
            })
            .collect()
    }
}

// ---- drafts as operations ------------------------------------------------------

/// The operations that set what `draft` holds.
pub fn draft_ops(m: &Model, page: &str, draft: &Draft) -> Vec<Op> {
    let mut ops = Vec::new();
    let page = page.to_owned();
    for id in draft.touched() {
        let Some(e) = m.get(id) else { continue };
        if let (Some(new), Some(old)) = (draft.changed_geometry(id), e.geometry.as_ref()) {
            match e.kind {
                ElementKind::Shape => {
                    if (new.width, new.height) != (old.width, old.height) {
                        ops.push(Op::Resize {
                            page: page.clone(),
                            id: id.clone(),
                            to: Rect::new(new.x, new.y, new.width.max(0.0), new.height.max(0.0)),
                        });
                    } else if (new.x, new.y) != (old.x, old.y) {
                        ops.push(Op::Move {
                            page: page.clone(),
                            id: id.clone(),
                            to: Point::new(new.x, new.y),
                        });
                    }
                    if new.offset != old.offset {
                        ops.push(Op::SetOffset {
                            page: page.clone(),
                            id: id.clone(),
                            offset: new.offset,
                        });
                    }
                }
                ElementKind::Edge => {
                    if new.points != old.points {
                        ops.push(Op::SetWaypoints {
                            page: page.clone(),
                            edge: id.clone(),
                            points: new.points.clone(),
                        });
                    }
                    for (end, a, b, terminal) in [
                        (End::Source, new.source_point, old.source_point, &e.source),
                        (End::Target, new.target_point, old.target_point, &e.target),
                    ] {
                        if a != b && a.is_some() {
                            ops.push(Op::SetTerminal {
                                page: page.clone(),
                                edge: id.clone(),
                                end,
                                terminal: terminal.clone(),
                                point: a,
                            });
                        }
                    }
                }
                ElementKind::Structural => {}
            }
        }
        if let Some(degrees) = draft.changed_rotation(id) {
            if e.kind == ElementKind::Shape && degrees != rotation(e) {
                ops.push(Op::Rotate {
                    page: page.clone(),
                    id: id.clone(),
                    degrees,
                });
            }
        }
    }
    ops
}

// ---- commands ------------------------------------------------------------------

/// Arrow keys: moves the selection by `(dx, dy)` without snapping.
pub fn nudge_ops(m: &Model, page: &str, selection: &[String], dx: f64, dy: f64) -> Vec<Op> {
    let ids: Vec<String> = selection
        .iter()
        .filter(|id| m.is_movable(id))
        .cloned()
        .collect();
    let mut draft = Draft::default();
    move_cells(m, &mut draft, &ids, dx, dy);
    draft_ops(m, page, &draft)
}

/// Ctrl+arrow keys: changes the size of the selected shapes by `(dx, dy)`.
pub fn resize_by_ops(m: &Model, page: &str, selection: &[String], dx: f64, dy: f64) -> Vec<Op> {
    selection
        .iter()
        .filter(|id| m.is_resizable(id))
        .filter_map(|id| {
            let g = m.get(id)?.geometry.as_ref()?;
            let to = Rect::new(g.x, g.y, (g.width + dx).max(0.0), (g.height + dy).max(0.0));
            (to != g.rect()).then(|| Op::Resize {
                page: page.to_owned(),
                id: id.clone(),
                to,
            })
        })
        .collect()
}

/// draw.io's delete: the selected cells go with everything below them. Without
/// `include_edges` the edges attached to them stay, and the freed end stays where
/// it was drawn (`mxGraph.cellsRemoved`); `ends` gives an edge's routed end points.
pub fn delete_ops(
    m: &Model,
    page: &str,
    selection: &[String],
    include_edges: bool,
    ends: &dyn Fn(&str) -> Option<(Point, Point)>,
) -> Vec<Op> {
    let ids: Vec<String> = selection
        .iter()
        .filter(|id| m.is_deletable(id))
        .cloned()
        .collect();
    let ids = topmost(m, &ids);
    if ids.is_empty() {
        return Vec::new();
    }
    let mut ops = Vec::new();
    if !include_edges {
        let mut gone: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&str> = ids.iter().map(String::as_str).collect();
        while let Some(id) = stack.pop() {
            if gone.insert(id) {
                stack.extend(m.index.children(id).iter().map(String::as_str));
            }
        }
        let mut seen = HashSet::new();
        let mut removed: Vec<&str> = gone.iter().copied().collect();
        removed.sort_unstable();
        for id in removed {
            for edge in m.index.edges(id) {
                if gone.contains(edge.as_str()) || !seen.insert(edge.as_str()) {
                    continue;
                }
                let (Some(e), Some((first, last))) = (m.get(edge), ends(edge)) else {
                    continue;
                };
                // The point is stored relative to the edge's parent.
                let origin = e
                    .parent
                    .as_deref()
                    .filter(|p| m.get(p).is_some_and(|p| p.kind == ElementKind::Shape))
                    .and_then(|p| absolute_rect(m, &Draft::default(), p))
                    .map_or(Point::ZERO, |r| r.origin());
                for (end, terminal, at) in [
                    (End::Source, &e.source, first),
                    (End::Target, &e.target, last),
                ] {
                    if terminal.as_deref().is_some_and(|t| gone.contains(t)) {
                        ops.push(Op::SetTerminal {
                            page: page.to_owned(),
                            edge: edge.clone(),
                            end,
                            terminal: None,
                            point: Some(Point::new(at.x - origin.x, at.y - origin.y)),
                        });
                    }
                }
            }
        }
    }
    ops.push(Op::DeleteElements {
        page: page.to_owned(),
        ids,
        include_edges,
    });
    ops
}

/// The selection in document order.
fn in_page_order(m: &Model, selection: &[String]) -> Vec<String> {
    let mut ids: Vec<(usize, &String)> = selection
        .iter()
        .filter_map(|id| Some((m.page.position(id)?, id)))
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter().map(|(_, id)| id.clone()).collect()
}

/// `mxGraph.orderCells`: to the front or the back of their parents, keeping the
/// order the cells have among themselves.
pub fn order_ops(m: &Model, page: &str, selection: &[String], front: bool) -> Vec<Op> {
    let mut ids: Vec<String> = in_page_order(m, selection)
        .into_iter()
        .filter(|id| {
            m.get(id).is_some_and(|e| e.kind != ElementKind::Structural) && !m.is_locked(id)
        })
        .collect();
    if !front {
        ids.reverse();
    }
    ids.into_iter()
        .map(|id| Op::Reorder {
            page: page.to_owned(),
            id,
            place: if front { Place::Top } else { Place::Bottom },
        })
        .collect()
}

/// An ID no element of the page has.
pub fn fresh_id(page: &Page, taken: &HashSet<String>) -> String {
    let mut n = page.elements().len() + taken.len() + 1;
    loop {
        let id = format!("tsr-{n}");
        if !page.contains(&id) && !taken.contains(&id) {
            return id;
        }
        n += 1;
    }
}

/// The layer new cells go into: the first that is shown and not locked, else the
/// first.
pub fn insert_layer(page: &Page) -> Option<&Element> {
    let layers = page.layers();
    layers
        .iter()
        .find(|l| l.visible && !crate::hit::is_locked(l))
        .or(layers.first())
        .copied()
}

/// Inserts pasted cells where they are: each gets an ID no element of the page
/// has, parents and edge terminals among them follow, a cell without a parent
/// goes on top of `layer`, in the order given, and those cells are selected
/// afterwards. A cell whose parent is not among the pasted ones (one of several
/// pasted layers) goes on `layer` too; a terminal that is not pasted is dropped.
pub fn paste_ops(page: &Page, key: &str, layer: &str, paste: &Paste) -> Outcome {
    let mut taken = HashSet::new();
    let mut map: HashMap<&str, String> = HashMap::new();
    for e in &paste.elements {
        let id = fresh_id(page, &taken);
        taken.insert(id.clone());
        map.insert(e.id.as_str(), id);
    }
    let mut ops = Vec::new();
    let mut select = Vec::new();
    for e in &paste.elements {
        let Some(id) = map.get(e.id.as_str()) else {
            continue;
        };
        let parent = e.parent.as_deref().and_then(|p| map.get(p));
        if parent.is_none() {
            select.push(id.clone());
        }
        let end = |end: &Option<String>| {
            end.as_deref()
                .filter(|_| e.kind == ElementKind::Edge)
                .and_then(|s| map.get(s).cloned())
        };
        ops.push(Op::CreateElement {
            page: key.to_owned(),
            id: Some(id.clone()),
            parent: parent.cloned().unwrap_or_else(|| layer.to_owned()),
            place: Place::Top,
            init: Box::new(ElementInit {
                kind: e.kind,
                label: e.label.clone(),
                style: e.style.to_string(),
                geometry: e.geometry.clone(),
                source: end(&e.source),
                target: end(&e.target),
                visible: e.visible,
                connectable: e.connectable,
                collapsed: e.collapsed,
                properties: e.metadata.clone(),
                passthrough: e.passthrough.clone(),
            }),
        });
    }
    Outcome {
        select: (!select.is_empty()).then_some(select),
        ops,
    }
}

/// What a command does besides its operations: the selection afterwards.
pub struct Outcome {
    pub ops: Vec<Op>,
    pub select: Option<Vec<String>>,
}

/// draw.io's group action: several cells go into a new group; one shape alone
/// becomes a container.
pub fn group_ops(m: &Model, page: &str, selection: &[String]) -> Outcome {
    let ordered = in_page_order(m, &topmost(m, selection));
    // getCellsForGroup: the cells that share the first cell's parent.
    let parent = ordered.first().and_then(|id| m.get(id)?.parent.clone());
    let cells: Vec<String> = ordered
        .into_iter()
        .filter(|id| {
            m.get(id)
                .is_some_and(|e| e.parent == parent && e.kind != ElementKind::Structural)
                && !m.is_locked(id)
        })
        .collect();
    let shape = |id: &String| m.get(id).is_some_and(|e| e.kind == ElementKind::Shape);
    if cells.len() == 1 && shape(&cells[0]) {
        let already = m
            .get(&cells[0])
            .is_some_and(|e| e.style.get("container") == Some("1"));
        let ops = if already {
            Vec::new()
        } else {
            vec![Op::SetStyle {
                page: page.to_owned(),
                id: cells[0].clone(),
                key: "container".into(),
                value: StyleValue::Value("1".into()),
            }]
        };
        return Outcome { ops, select: None };
    }
    if cells.len() < 2 || !cells.iter().any(shape) {
        return Outcome {
            ops: Vec::new(),
            select: None,
        };
    }
    let group = fresh_id(m.page, &HashSet::new());
    Outcome {
        ops: vec![Op::Group {
            page: page.to_owned(),
            ids: cells,
            group_id: Some(group.clone()),
            style: "group".into(),
        }],
        select: Some(vec![group]),
    }
}

/// draw.io's ungroup action: groups are dissolved and their children selected;
/// a selected container without children stops being one.
pub fn ungroup_ops(m: &Model, page: &str, selection: &[String]) -> Outcome {
    let mut ops = Vec::new();
    let mut select = Vec::new();
    for id in in_page_order(m, selection) {
        let Some(e) = m.get(&id).filter(|e| e.kind == ElementKind::Shape) else {
            continue;
        };
        if m.is_locked(&id) {
            continue;
        }
        let children = m.index.children(&id);
        if !children.is_empty() {
            select.extend(children.iter().cloned());
            ops.push(Op::Ungroup {
                page: page.to_owned(),
                id,
            });
        } else if e.style.get("container") == Some("1") {
            ops.push(Op::SetStyle {
                page: page.to_owned(),
                id,
                key: "container".into(),
                value: StyleValue::Value("0".into()),
            });
        }
    }
    Outcome {
        ops,
        select: (!select.is_empty()).then_some(select),
    }
}

/// draw.io's duplicate action: copies of the selected cells (with everything below
/// them) one grid step down and to the right, in front of their siblings. An edge
/// whose terminal is not copied keeps that end where it was; `ends` gives the routed
/// end points of an edge for that.
pub fn duplicate_ops(
    m: &Model,
    page: &str,
    selection: &[String],
    ends: &dyn Fn(&str) -> Option<(Point, Point)>,
) -> Outcome {
    let tops = in_page_order(m, &topmost(m, selection));
    let tops: Vec<String> = tops
        .into_iter()
        .filter(|id| m.get(id).is_some_and(|e| e.kind != ElementKind::Structural))
        .collect();
    // The subtrees, parents before children.
    let mut order: Vec<&Element> = Vec::new();
    for id in &tops {
        let mut stack = vec![id.as_str()];
        while let Some(id) = stack.pop() {
            if let Some(e) = m.get(id) {
                order.push(e);
            }
            stack.extend(m.index.children(id).iter().rev().map(String::as_str));
        }
    }
    let mut taken = HashSet::new();
    let mut map: HashMap<&str, String> = HashMap::new();
    for e in &order {
        let id = fresh_id(m.page, &taken);
        taken.insert(id.clone());
        map.insert(e.id.as_str(), id);
    }
    let top: HashSet<&str> = tops.iter().map(String::as_str).collect();
    let mut ops = Vec::new();
    for e in &order {
        let Some(parent) = e.parent.as_deref() else {
            continue;
        };
        let is_top = top.contains(e.id.as_str());
        let mut geometry = e.geometry.clone();
        let mut source = e.source.as_deref().and_then(|s| map.get(s).cloned());
        let mut target = e.target.as_deref().and_then(|s| map.get(s).cloned());
        if e.kind == ElementKind::Edge {
            if let (Some(g), Some((first, last))) = (geometry.as_mut(), ends(&e.id)) {
                if e.source.is_some() && source.is_none() {
                    g.source_point = Some(first);
                }
                if e.target.is_some() && target.is_none() {
                    g.target_point = Some(last);
                }
            }
        } else {
            source = None;
            target = None;
        }
        if let (true, Some(g)) = (is_top, geometry.as_mut()) {
            if e.kind == ElementKind::Shape && !g.relative {
                g.x += GRID;
                g.y += GRID;
            }
            for p in g
                .source_point
                .iter_mut()
                .chain(g.target_point.iter_mut())
                .chain(g.points.iter_mut())
            {
                p.x += GRID;
                p.y += GRID;
            }
        }
        ops.push(Op::CreateElement {
            page: page.to_owned(),
            id: map.get(e.id.as_str()).cloned(),
            parent: map
                .get(parent)
                .cloned()
                .unwrap_or_else(|| parent.to_owned()),
            place: Place::Top,
            init: Box::new(ElementInit {
                kind: e.kind,
                label: e.label.clone(),
                style: e.style.to_string(),
                geometry,
                source,
                target,
                visible: e.visible,
                connectable: e.connectable,
                collapsed: e.collapsed,
                properties: e.metadata.clone(),
                passthrough: e.passthrough.clone(),
            }),
        });
    }
    let select: Vec<String> = tops
        .iter()
        .filter_map(|id| map.get(id.as_str()).cloned())
        .collect();
    Outcome {
        select: (!select.is_empty()).then_some(select),
        ops,
    }
}
