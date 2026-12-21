// Ported from jgraph/drawio src/main/webapp/mxgraph/src/handler/mxVertexHandler.js
// (union, resizeVertex, rotateVertex, rotateCell, moveChildren, resizeCell, mouseUp),
// mxgraph/src/view/mxGraph.js (snap, snapDelta, moveCells, cellsMoved, translateCell,
// cellsResized, cellResized, resizeChildCells, scaleCell, extendParent,
// getChildExtent), mxgraph/src/model/mxGeometry.js (rotate, translate, scale),
// mxgraph/src/util/mxUtils.js (normalizeAngle, getRotatedPoint, getBoundingBox,
// parsePadding) and js/grapheditor/Graph.js (isRecursiveVertexResize, isExtendParent,
// isCellMovable, isCellResizable, translateCell for transparentBounds) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: rewritten in Rust as pure functions over the Diagrove document model;
// the view scale is always 1 and the view translate 0.

//! Geometry of direct manipulation: what move, resize and rotate do to the
//! geometries of the cells involved, following draw.io.
//!
//! Nothing here changes a document. The functions write the geometries and
//! rotations they would set into a [`Draft`], an overlay over a page; the caller
//! previews the draft and turns it into operations (`crate::edit`).

use std::collections::HashMap;

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};

/// draw.io's default grid size.
pub const GRID: f64 = 10.0;

/// JavaScript's `Math.round`: halves go up, also for negative numbers.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `mxGraphHandler.roundLength` and `mxVertexHandler.roundLength`: two decimals.
pub fn round_length(v: f64) -> f64 {
    js_round(v * 100.0) / 100.0
}

/// `mxGraph.snap` with the grid on.
pub fn snap(value: f64, grid: f64) -> f64 {
    js_round(value / grid) * grid
}

/// `mxUtils.normalizeAngle`: the same turn in `[0, 360)`, rounded to 10 decimals.
pub fn normalize_angle(angle: f64) -> f64 {
    let m = ((angle % 360.0) + 360.0) % 360.0;
    let result = js_round(m * 1e10) / 1e10;
    if result >= 360.0 || result == 0.0 {
        0.0
    } else {
        result
    }
}

fn rotated_point(p: Point, cos: f64, sin: f64, c: Point) -> Point {
    let (x, y) = (p.x - c.x, p.y - c.y);
    Point::new(x * cos - y * sin + c.x, y * cos + x * sin + c.y)
}

/// `mxGraph.snapDelta`: snaps a move of `bounds` by `delta` so that the moved
/// corner lands on the grid (or on whole units with `grid: None`). An axis in
/// `ignore` is left alone.
pub fn snap_delta(delta: Point, bounds: Rect, grid: Option<f64>, ignore: (bool, bool)) -> Point {
    let mut out = delta;
    let (step, tol) = match grid {
        Some(g) => (g, g * 0.5),
        None => (1.0, 0.5),
    };
    let axis = |d: f64, origin: f64| {
        let t = origin - snap(origin, step);
        if (d - t).abs() < tol {
            0.0
        } else {
            snap(d, step) - t
        }
    };
    if !ignore.0 {
        out.x = axis(delta.x, bounds.x);
    }
    if !ignore.1 {
        out.y = axis(delta.y, bounds.y);
    }
    out
}

/// The eight resize handles, numbered as upstream numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft = 0,
    Top = 1,
    TopRight = 2,
    Left = 3,
    Right = 4,
    BottomLeft = 5,
    Bottom = 6,
    BottomRight = 7,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Left,
        Handle::Right,
        Handle::BottomLeft,
        Handle::Bottom,
        Handle::BottomRight,
    ];

    /// Where the handle sits on a unit square.
    pub fn anchor(self) -> (f64, f64) {
        match self {
            Handle::TopLeft => (0.0, 0.0),
            Handle::Top => (0.5, 0.0),
            Handle::TopRight => (1.0, 0.0),
            Handle::Left => (0.0, 0.5),
            Handle::Right => (1.0, 0.5),
            Handle::BottomLeft => (0.0, 1.0),
            Handle::Bottom => (0.5, 1.0),
            Handle::BottomRight => (1.0, 1.0),
        }
    }

    fn index(self) -> u8 {
        self as u8
    }
}

/// Modifiers and limits of one resize.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResizeOptions {
    /// Grid size when snapping is on.
    pub grid: Option<f64>,
    /// Keep the aspect ratio (Shift, or `aspect=fixed`).
    pub constrained: bool,
    /// Keep the centre (Ctrl/Cmd, or `resizeCentered=1`, each inverting the other).
    pub centered: bool,
    /// The cell's rotation in degrees.
    pub rotation: f64,
    /// Bounds of the children relative to the cell, with the cell's position, when
    /// the children limit how small the cell may become (`updateMinBounds`).
    pub min_bounds: Option<(Rect, Point)>,
}

/// `mxVertexHandler.union`: the bounds after dragging `handle` by `(dx, dy)` in the
/// cell's own (unrotated) axes.
pub fn resize_bounds(bounds: Rect, dx: f64, dy: f64, handle: Handle, o: &ResizeOptions) -> Rect {
    let index = handle.index();
    let (w0, h0) = (bounds.width, bounds.height);
    let mut left = bounds.x;
    let mut right = left + w0;
    let mut top = bounds.y;
    let mut bottom = top + h0;
    let (cx, cy) = (left + w0 / 2.0, top + h0 / 2.0);

    // Rotated cells snap their size, not their position (see upstream's comment).
    let rot = if o.grid.is_some() {
        ((o.rotation % 360.0) + 360.0) % 360.0
    } else {
        0.0
    };
    let relative = rot != 0.0 && !rot.is_nan();
    let snap_edge = |moving: f64, fixed: f64, sign: f64| match o.grid {
        Some(g) if relative => fixed + sign * snap((moving - fixed) * sign, g),
        Some(g) => snap(moving, g),
        None => js_round(moving),
    };

    if index > 4 {
        bottom = snap_edge(bottom + dy, top, 1.0);
    } else if index < 3 {
        top = snap_edge(top + dy, bottom, -1.0);
    }
    if matches!(index, 0 | 3 | 5) {
        left = snap_edge(left + dx, right, -1.0);
    } else if matches!(index, 2 | 4 | 7) {
        right = snap_edge(right + dx, left, 1.0);
    }

    let mut width = right - left;
    let mut height = bottom - top;

    if o.constrained {
        let aspect = bounds.width / bounds.height;
        if matches!(index, 1 | 2 | 7 | 6) {
            width = height * aspect;
        } else {
            height = width / aspect;
        }
        if index == 0 {
            left = right - width;
            top = bottom - height;
        }
    }

    if o.centered {
        width += width - w0;
        height += height - h0;
        if relative {
            if let Some(g) = o.grid {
                if matches!(index, 0 | 3 | 5 | 2 | 4 | 7) {
                    width = snap(width, g);
                }
                if !(3..=4).contains(&index) {
                    height = snap(height, g);
                }
            }
        }
        let cdx = cx - (left + width / 2.0);
        let cdy = cy - (top + height / 2.0);
        left += cdx;
        top += cdy;
    }

    if width < 0.0 {
        left += width;
        width = width.abs();
    }
    if height < 0.0 {
        top += height;
        height = height.abs();
    }

    let mut result = Rect::new(left, top, width, height);
    if let Some((min, origin)) = o.min_bounds {
        result.width = result
            .width
            .max(min.x + min.width + (origin.x - result.x).max(0.0));
        result.height = result
            .height
            .max(min.y + min.height + (origin.y - result.y).max(0.0));
    }
    result
}

/// What a resize gesture has arrived at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resized {
    /// The new geometry rectangle, in the cell's parent's coordinates.
    pub bounds: Rect,
    /// How far the children have to move to stay where they are while the
    /// (rotated) cell is re-centred; zero for an unrotated cell.
    pub child_offset: Point,
}

/// `mxVertexHandler.resizeVertex`: the new bounds of a cell whose geometry rectangle
/// is `geo` after the pointer has moved by `pointer` (page units, page axes) on
/// `handle`. For a rotated cell the unrotated bounds are moved so that the corner
/// opposite the handle stays where it is on the page.
pub fn resize_vertex(
    geo: Rect,
    pointer: Point,
    handle: Handle,
    collapsed: bool,
    o: &ResizeOptions,
) -> Resized {
    let ct = geo.center();
    let alpha = if o.rotation.is_finite() {
        o.rotation.to_radians()
    } else {
        0.0
    };
    let (cos, sin) = ((-alpha).cos(), (-alpha).sin());
    // The pointer's move in the cell's own axes.
    let dx = cos * pointer.x - sin * pointer.y;
    let dy = sin * pointer.x + cos * pointer.y;
    let mut unscaled = resize_bounds(geo, dx, dy, handle, o);
    let mut bounds = unscaled;

    let (cos, sin) = (alpha.cos(), alpha.sin());
    let c2 = bounds.center();
    let (dx, dy) = (c2.x - ct.x, c2.y - ct.y);
    let dx2 = cos * dx - sin * dy;
    let dy2 = sin * dx + cos * dy;
    let (dx3, dy3) = (dx2 - dx, dy2 - dy);
    let (dx4, dy4) = (bounds.x - geo.x, bounds.y - geo.y);
    let dx5 = cos * dx4 - sin * dy4;
    let dy5 = sin * dx4 + cos * dy4;
    bounds.x += dx3;
    bounds.y += dy3;

    unscaled.x = round_length(unscaled.x + dx3);
    unscaled.y = round_length(unscaled.y + dy3);
    unscaled.width = round_length(unscaled.width);
    unscaled.height = round_length(unscaled.height);

    let child_offset = if !collapsed && (dx3 != 0.0 || dy3 != 0.0) {
        Point::new(geo.x - bounds.x + dx5, geo.y - bounds.y + dy5)
    } else {
        Point::ZERO
    };
    Resized {
        bounds: unscaled,
        child_offset,
    }
}

/// Where the rotation handle sits relative to the unrotated bounds: outside the
/// top right corner, as draw.io places it.
pub fn rotation_handle(bounds: Rect, spacing: f64) -> Point {
    Point::new(bounds.right() + spacing, bounds.y - spacing)
}

/// State kept from the start of a rotation drag (`mxVertexHandler.start`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotationStart {
    pub angle: f64,
    pub dist: f64,
}

impl RotationStart {
    /// `handle` is the handle's unrotated position, `center` the cell's centre.
    pub fn new(handle: Point, center: Point) -> Self {
        let (dx, dy) = (handle.x - center.x, handle.y - center.y);
        Self {
            angle: if dx != 0.0 {
                (dy / dx).atan().to_degrees() + 90.0
            } else {
                0.0
            },
            dist: (dx * dx + dy * dy).sqrt(),
        }
    }
}

/// `mxVertexHandler.rotateVertex`: the cell's rotation with the pointer at `point`.
/// With `raster` (snapping on) the angle snaps to 15, 5 or 1 degree depending on how
/// far the pointer is from the centre, measured in screen pixels (`zoom`).
pub fn rotation_at(
    center: Point,
    point: Point,
    start: RotationStart,
    raster: bool,
    zoom: f64,
) -> f64 {
    let dx = center.x - point.x;
    let dy = center.y - point.y;
    let mut alpha = if dx != 0.0 {
        (dy / dx).atan().to_degrees() + 90.0
    } else if dy < 0.0 {
        180.0
    } else {
        0.0
    };
    if dx > 0.0 {
        alpha -= 180.0;
    }
    alpha -= start.angle;
    if raster {
        let dist = (dx * dx + dy * dy).sqrt();
        let beyond = (dist - start.dist) * zoom;
        let step = if beyond < 2.0 {
            15.0
        } else if beyond < 25.0 {
            5.0
        } else {
            1.0
        };
        alpha = js_round(alpha / step) * step;
    } else {
        alpha = js_round(alpha * 10.0) / 10.0;
    }
    normalize_angle(alpha)
}

/// The turn to apply to go from rotation `current` to `target`, the shorter way
/// (`mxVertexHandler.mouseUp`).
pub fn rotation_delta(current: f64, target: f64) -> f64 {
    let current = if current.to_radians().is_finite() {
        current
    } else {
        0.0
    };
    let mut delta = target - normalize_angle(current);
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta <= -180.0 {
        delta += 360.0;
    }
    delta
}

// ---- the page as the functions below see it ------------------------------------

/// Children of every element, in document order. Built once per page state;
/// `Page::children` scans the whole page on every call.
#[derive(Clone, Debug, Default)]
pub struct PageIndex {
    children: HashMap<String, Vec<String>>,
    edges: HashMap<String, Vec<String>>,
}

impl PageIndex {
    pub fn build(page: &Page) -> Self {
        let mut index = Self::default();
        for e in page.elements() {
            if let Some(parent) = &e.parent {
                index
                    .children
                    .entry(parent.clone())
                    .or_default()
                    .push(e.id.clone());
            }
            if e.kind == ElementKind::Edge {
                for end in [&e.source, &e.target].into_iter().flatten() {
                    let list = index.edges.entry(end.clone()).or_default();
                    if list.last() != Some(&e.id) {
                        list.push(e.id.clone());
                    }
                }
            }
        }
        index
    }

    pub fn children(&self, id: &str) -> &[String] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    /// Edges that have `id` as a terminal.
    pub fn edges(&self, id: &str) -> &[String] {
        self.edges.get(id).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Copy)]
pub struct Model<'a> {
    pub page: &'a Page,
    pub index: &'a PageIndex,
}

impl<'a> Model<'a> {
    pub fn get(&self, id: &str) -> Option<&'a Element> {
        self.page.get(id)
    }

    fn parent(&self, id: &str) -> Option<&'a Element> {
        self.get(id)?.parent.as_deref().and_then(|p| self.get(p))
    }

    /// True when `id` or one of its ancestors is in `set`.
    pub fn in_or_under(&self, id: &str, set: &dyn Fn(&str) -> bool) -> bool {
        let mut current = self.get(id);
        for _ in 0..256 {
            let Some(e) = current else { return false };
            if set(&e.id) {
                return true;
            }
            current = e.parent.as_deref().and_then(|p| self.get(p));
        }
        false
    }

    /// draw.io's `isCellLocked`: the cell or an ancestor (its layer) has `locked=1`.
    pub fn is_locked(&self, id: &str) -> bool {
        self.in_or_under(id, &|c| {
            self.get(c).is_some_and(|e| e.style.flag("locked", false))
        })
    }

    pub fn is_movable(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| {
            e.kind != ElementKind::Structural && style_allows(e, "movable") && !self.is_locked(id)
        })
    }

    pub fn is_resizable(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| {
            e.kind == ElementKind::Shape
                && style_allows(e, "resizable")
                && !e.style.flag("transparentBounds", false)
                && !is_table_part(e)
                && !self.is_locked(id)
        })
    }

    pub fn is_rotatable(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| {
            e.kind == ElementKind::Shape
                && style_allows(e, "rotatable")
                && !is_table(e)
                && !is_table_part(e)
                && !e.style.flag("transparentBounds", false)
                && !e.style.flag("labelAutoRotate", false)
                && !self.is_locked(id)
        })
    }

    pub fn is_deletable(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| {
            e.kind != ElementKind::Structural && style_allows(e, "deletable") && !self.is_locked(id)
        })
    }
}

/// A style switch that is on unless the style says `0`.
fn style_allows(e: &Element, key: &str) -> bool {
    e.style.get(key).is_none_or(|v| v.trim() != "0")
}

fn shape_name(e: &Element) -> Option<&str> {
    e.style.get("shape")
}

pub fn is_swimlane(e: &Element) -> bool {
    e.kind == ElementKind::Shape
        && (e.style.has_token("swimlane") || shape_name(e) == Some("swimlane"))
}

fn is_table(e: &Element) -> bool {
    e.style.has_token("table") || shape_name(e) == Some("table")
}

/// A table row or a table cell.
fn is_table_part(e: &Element) -> bool {
    shape_name(e) == Some("tableRow")
        || shape_name(e) == Some("partialRectangle") && e.style.get("connectable") == Some("0")
}

fn rotation_of(e: &Element) -> f64 {
    let r = e.style.f64_or("rotation", 0.0);
    if r.to_radians().is_finite() {
        r
    } else {
        0.0
    }
}

/// Geometries and rotations that an edit in progress would set, over a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    geo: HashMap<String, Geometry>,
    rot: HashMap<String, f64>,
    /// Whole elements that replace the page's, or that are new (edges being
    /// drawn or reconnected). New ones are drawn on top.
    elements: HashMap<String, Element>,
    /// IDs in the order they were first changed, for a stable order of operations.
    touched: Vec<String>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.touched.is_empty()
    }

    pub fn touched(&self) -> &[String] {
        &self.touched
    }

    pub fn changed_geometry(&self, id: &str) -> Option<&Geometry> {
        self.geo.get(id)
    }

    pub fn changed_rotation(&self, id: &str) -> Option<f64> {
        self.rot.get(id).copied()
    }

    pub fn geometry<'a>(&'a self, m: &Model<'a>, id: &str) -> Option<&'a Geometry> {
        self.geo
            .get(id)
            .or_else(|| self.elements.get(id).and_then(|e| e.geometry.as_ref()))
            .or_else(|| m.get(id).and_then(|e| e.geometry.as_ref()))
    }

    /// The element that replaces or adds to the page's `id`, if there is one.
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements.get(id)
    }

    pub fn set_element(&mut self, element: Element) {
        let id = element.id.clone();
        if !self.geo.contains_key(&id)
            && !self.rot.contains_key(&id)
            && !self.elements.contains_key(&id)
        {
            self.touched.push(id.clone());
        }
        self.elements.insert(id, element);
    }

    pub fn rotation(&self, m: &Model, id: &str) -> f64 {
        self.rot
            .get(id)
            .copied()
            .unwrap_or_else(|| m.get(id).map_or(0.0, rotation_of))
    }

    fn touch(&mut self, id: &str) {
        if !self.geo.contains_key(id)
            && !self.rot.contains_key(id)
            && !self.elements.contains_key(id)
        {
            self.touched.push(id.to_owned());
        }
    }

    pub fn set_geometry(&mut self, id: &str, geometry: Geometry) {
        self.touch(id);
        self.geo.insert(id.to_owned(), geometry);
    }

    pub fn set_rotation(&mut self, id: &str, degrees: f64) {
        self.touch(id);
        self.rot.insert(id.to_owned(), degrees);
    }
}

// ---- move ----------------------------------------------------------------------

/// `mxGraph.translateCell` with draw.io's handling of `transparentBounds` groups.
pub fn translate_cell(m: &Model, d: &mut Draft, id: &str, dx: f64, dy: f64) {
    translate_depth(m, d, id, dx, dy, 0);
}

fn translate_depth(m: &Model, d: &mut Draft, id: &str, dx: f64, dy: f64, depth: usize) {
    let Some(e) = m.get(id) else { return };
    if depth > 256 {
        return;
    }
    if e.kind == ElementKind::Shape && e.style.flag("transparentBounds", false) {
        for child in m.index.children(id) {
            translate_depth(m, d, child, dx, dy, depth + 1);
        }
        return;
    }
    let Some(mut geo) = d.geometry(m, id).cloned() else {
        return;
    };
    let edge = e.kind == ElementKind::Edge;
    // mxGeometry.translate
    if !geo.relative && !edge {
        geo.x += dx;
        geo.y += dy;
    }
    for p in geo
        .source_point
        .iter_mut()
        .chain(geo.target_point.iter_mut())
        .chain(geo.points.iter_mut())
    {
        p.x += dx;
        p.y += dy;
    }
    if geo.relative && !edge {
        let (mut dx, mut dy) = (dx, dy);
        let angle = m
            .parent(id)
            .filter(|p| p.kind == ElementKind::Shape)
            .map_or(0.0, |p| d.rotation(m, &p.id));
        if angle != 0.0 {
            let rad = (-angle).to_radians();
            let p = rotated_point(Point::new(dx, dy), rad.cos(), rad.sin(), Point::ZERO);
            dx = p.x;
            dy = p.y;
        }
        let offset = geo.offset.unwrap_or(Point::ZERO);
        geo.offset = Some(Point::new(js_round(offset.x + dx), js_round(offset.y + dy)));
    }
    d.set_geometry(id, geo);
}

/// The cells of `ids` that have no ancestor in `ids` (`mxGraphModel.getTopmostCells`),
/// in the given order and without repeats.
pub fn topmost(m: &Model, ids: &[String]) -> Vec<String> {
    let set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .filter(|id| {
            let above = m
                .get(id)
                .and_then(|e| e.parent.as_deref())
                .is_some_and(|p| m.in_or_under(p, &|c| set.contains(c)));
            !above && seen.insert(id.as_str())
        })
        .cloned()
        .collect()
}

/// `mxGraph.moveCells` without cloning or a drop target: moves the topmost of
/// `ids` by `(dx, dy)`. Children move with their parents because their geometry
/// is relative to them; connected edges follow because they are routed from the
/// model. Label cells of edges whose terminals move are left out, as upstream.
pub fn move_cells(m: &Model, d: &mut Draft, ids: &[String], dx: f64, dy: f64) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let cells = topmost(m, ids);
    let set: std::collections::HashSet<&str> = cells.iter().map(String::as_str).collect();
    let selected = |id: Option<&str>| id.is_some_and(|id| m.in_or_under(id, &|c| set.contains(c)));
    for id in &cells {
        let Some(e) = m.get(id) else { continue };
        let relative = e.geometry.as_ref().is_some_and(|g| g.relative);
        let parent_edge = m.parent(id).filter(|p| p.kind == ElementKind::Edge);
        if let (true, Some(edge)) = (relative, parent_edge) {
            if selected(edge.source.as_deref()) || selected(edge.target.as_deref()) {
                continue;
            }
        }
        translate_cell(m, d, id, dx, dy);
    }
}

// ---- resize --------------------------------------------------------------------

/// draw.io's `Graph.isRecursiveVertexResize`: resizing this cell scales its children.
pub fn is_recursive_resize(m: &Model, id: &str) -> bool {
    m.get(id).is_some_and(|e| {
        !is_swimlane(e)
            && !m.index.children(id).is_empty()
            && !e.collapsed
            && e.style.get("recursiveResize").is_none_or(|v| v == "1")
            && e.style.get("childLayout").is_none()
    })
}

/// `mxGraph.getChildExtent`: right and bottom reach of a child in its parent.
fn child_extent(rotation: f64, geo: &Geometry) -> Point {
    if rotation.is_finite() && rotation % 360.0 != 0.0 {
        let b = geo.rect().rotated_bounds(rotation);
        return Point::new(round_length(b.right()), round_length(b.bottom()));
    }
    Point::new(geo.x + geo.width, geo.y + geo.height)
}

/// `mxUtils.parsePadding`: east and south of a CSS-order padding value.
fn padding_east_south(value: Option<&str>) -> (f64, f64) {
    let nums: Vec<f64> = value
        .unwrap_or("0")
        .split_whitespace()
        .map(|p| p.parse::<f64>().ok().filter(|n| !n.is_nan()).unwrap_or(0.0))
        .collect();
    match nums.as_slice() {
        [] => (0.0, 0.0),
        [a] => (*a, *a),
        [n, e] => (*e, *n),
        [_, e, s, ..] => (*e, *s),
    }
}

/// draw.io's `isExtendParent`.
fn is_extend_parent(m: &Model, id: &str) -> bool {
    let Some(e) = m.get(id) else { return false };
    if let Some(parent) = m.parent(id) {
        if parent.style.flag("transparentBounds", false) {
            return false;
        }
        if let Some(expand) = parent.style.get("expand") {
            return expand != "0";
        }
        if is_table(parent) {
            return false;
        }
    }
    e.kind != ElementKind::Edge
}

/// `mxGraph.extendParent`: grows the parent to the right and bottom so that it
/// still holds `id`.
fn extend_parent(m: &Model, d: &mut Draft, id: &str, depth: usize) {
    let Some(parent) = m.parent(id) else { return };
    if parent.collapsed {
        return;
    }
    let (Some(p), Some(geo)) = (d.geometry(m, &parent.id), d.geometry(m, id)) else {
        return;
    };
    if geo.relative {
        return;
    }
    let (east, south) = padding_east_south(parent.style.get("groupPadding"));
    let extent = child_extent(d.rotation(m, id), geo);
    if p.width < extent.x + east || p.height < extent.y + south {
        let bounds = Rect::new(
            p.x,
            p.y,
            p.width.max(extent.x + east),
            p.height.max(extent.y + south),
        );
        let parent_id = parent.id.clone();
        cells_resized(m, d, &parent_id, bounds, false, depth + 1);
    }
}

/// `mxGraph.cellsResized` for one cell.
fn cells_resized(m: &Model, d: &mut Draft, id: &str, bounds: Rect, recurse: bool, depth: usize) {
    if depth > 256 {
        return;
    }
    cell_resized(m, d, id, bounds, false, recurse, depth);
    if is_extend_parent(m, id) {
        extend_parent(m, d, id, depth);
    }
}

/// `mxGraph.cellResized`.
fn cell_resized(
    m: &Model,
    d: &mut Draft,
    id: &str,
    bounds: Rect,
    ignore_relative: bool,
    recurse: bool,
    depth: usize,
) {
    let Some(prev) = d.geometry(m, id).cloned() else {
        return;
    };
    if prev.rect() == bounds {
        return;
    }
    let mut geo = prev.clone();
    if !ignore_relative && geo.relative {
        if let Some(offset) = geo.offset.as_mut() {
            offset.x += bounds.x - prev.x;
            offset.y += bounds.y - prev.y;
        }
    } else {
        geo.x = bounds.x;
        geo.y = bounds.y;
    }
    geo.width = bounds.width;
    geo.height = bounds.height;
    if recurse {
        resize_child_cells(m, d, id, &prev, &geo, depth);
    }
    d.set_geometry(id, geo);
}

/// `mxGraph.resizeChildCells`: scales the children by the cell's change of size.
fn resize_child_cells(
    m: &Model,
    d: &mut Draft,
    id: &str,
    old: &Geometry,
    new: &Geometry,
    depth: usize,
) {
    let sx = if old.width != 0.0 {
        new.width / old.width
    } else {
        1.0
    };
    let sy = if old.height != 0.0 {
        new.height / old.height
    } else {
        1.0
    };
    for child in m.index.children(id) {
        scale_cell(m, d, child, sx, sy, depth + 1);
    }
}

/// `mxGraph.scaleCell` with `recurse` set.
fn scale_cell(m: &Model, d: &mut Draft, id: &str, sx: f64, sy: f64, depth: usize) {
    let (Some(e), Some(prev)) = (m.get(id), d.geometry(m, id).cloned()) else {
        return;
    };
    if depth > 256 {
        return;
    }
    let mut geo = prev.clone();
    // mxGeometry.scale
    for p in geo
        .source_point
        .iter_mut()
        .chain(geo.target_point.iter_mut())
        .chain(geo.points.iter_mut())
    {
        p.x *= sx;
        p.y *= sy;
    }
    if !geo.relative {
        geo.x *= sx;
        geo.y *= sy;
        let (mut wx, mut wy) = (sx, sy);
        if e.style.get("aspect") == Some("fixed") {
            wx = sx.min(sy);
            wy = wx;
        }
        geo.width *= wx;
        geo.height *= wy;
    }
    match e.style.get("resizeWidth") {
        Some("1") => geo.width = prev.width * sx,
        Some("0") => geo.width = prev.width,
        _ => {}
    }
    match e.style.get("resizeHeight") {
        Some("1") => geo.height = prev.height * sy,
        Some("0") => geo.height = prev.height,
        _ => {}
    }
    if !m.is_movable(id) {
        geo.x = prev.x;
        geo.y = prev.y;
    }
    if e.kind == ElementKind::Shape && !m.is_resizable(id) {
        geo.width = prev.width;
        geo.height = prev.height;
    }
    if e.kind == ElementKind::Shape {
        cell_resized(m, d, id, geo.rect(), true, true, depth);
    } else {
        d.set_geometry(id, geo);
    }
}

/// `mxVertexHandler.resizeCell` followed by `mxGraph.resizeCell`: applies the
/// outcome of a resize gesture. `recurse` scales the children with the cell.
pub fn resize_cell(m: &Model, d: &mut Draft, id: &str, resized: &Resized, recurse: bool) {
    let (ox, oy) = (
        js_round(resized.child_offset.x),
        js_round(resized.child_offset.y),
    );
    if ox != 0.0 || oy != 0.0 {
        // moveChildren
        for child in m.index.children(id) {
            let Some(mut geo) = d.geometry(m, child).cloned() else {
                continue;
            };
            let edge = m.get(child).is_some_and(|e| e.kind == ElementKind::Edge);
            if !geo.relative && !edge {
                geo.x += ox;
                geo.y += oy;
            }
            for p in geo
                .source_point
                .iter_mut()
                .chain(geo.target_point.iter_mut())
                .chain(geo.points.iter_mut())
            {
                p.x += ox;
                p.y += oy;
            }
            d.set_geometry(child, geo);
        }
    }
    cells_resized(m, d, id, resized.bounds, recurse, 0);
}

// ---- rotate --------------------------------------------------------------------

/// `mxGeometry.rotate`: turns a child's geometry around `center`, in the parent's
/// coordinates, rounding to whole units.
fn rotate_geometry(geo: &mut Geometry, angle: f64, center: Point) {
    let rad = angle.to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    if !geo.relative {
        let ct = geo.rect().center();
        let p = rotated_point(ct, cos, sin, center);
        geo.x = js_round(p.x - geo.width / 2.0);
        geo.y = js_round(p.y - geo.height / 2.0);
    }
    for p in geo
        .source_point
        .iter_mut()
        .chain(geo.target_point.iter_mut())
        .chain(geo.points.iter_mut())
    {
        let r = rotated_point(*p, cos, sin, center);
        *p = Point::new(js_round(r.x), js_round(r.y));
    }
}

/// `mxVertexHandler.rotateCell`: turns `id` by `angle` degrees and carries its
/// children round its centre.
pub fn rotate_cell(m: &Model, d: &mut Draft, id: &str, angle: f64) {
    rotate_depth(m, d, id, angle, None, 0);
}

fn rotate_depth(
    m: &Model,
    d: &mut Draft,
    id: &str,
    angle: f64,
    parent: Option<&str>,
    depth: usize,
) {
    let Some(e) = m.get(id) else { return };
    if angle == 0.0 || depth > 256 || e.kind == ElementKind::Structural {
        return;
    }
    let edge = e.kind == ElementKind::Edge;
    if !edge {
        let total = normalize_angle(d.rotation(m, id) + angle);
        d.set_rotation(id, total);
    }
    let Some(mut geo) = d.geometry(m, id).cloned() else {
        return;
    };
    let pgeo = parent
        .filter(|p| m.get(p).is_some_and(|p| p.kind != ElementKind::Edge))
        .and_then(|p| d.geometry(m, p));
    if let Some(pgeo) = pgeo {
        let center = Point::new(pgeo.width / 2.0, pgeo.height / 2.0);
        rotate_geometry(&mut geo, angle, center);
        d.set_geometry(id, geo.clone());
    }
    if edge || !geo.relative {
        for child in m.index.children(id) {
            rotate_depth(m, d, child, angle, Some(id), depth + 1);
        }
    }
}

/// Absolute, unrotated rectangle of a shape with the draft applied; `None` for
/// elements without geometry. Follows the scene builder (and `mxGraphView`).
pub fn absolute_rect(m: &Model, d: &Draft, id: &str) -> Option<Rect> {
    absolute_depth(m, d, id, 0)
}

fn absolute_depth(m: &Model, d: &Draft, id: &str, depth: usize) -> Option<Rect> {
    let g = d.geometry(m, id)?;
    if depth > 256 {
        return None;
    }
    let parent_rect = m
        .parent(id)
        .filter(|p| p.kind == ElementKind::Shape)
        .and_then(|p| absolute_depth(m, d, &p.id, depth + 1));
    let origin = parent_rect.map_or(Point::ZERO, |r| r.origin());
    let offset = g.offset.unwrap_or(Point::ZERO);
    let (x, y) = match (g.relative, parent_rect) {
        (true, Some(pr)) => (g.x * pr.width + offset.x, g.y * pr.height + offset.y),
        _ => (g.x, g.y),
    };
    Some(Rect::new(origin.x + x, origin.y + y, g.width, g.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_style::Style;

    fn shape(id: &str, parent: &str, rect: Rect, style: &str) -> Element {
        Element {
            id: id.into(),
            parent: Some(parent.into()),
            kind: ElementKind::Shape,
            label: String::new(),
            style: Style::parse(style),
            geometry: Some(Geometry {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                ..Geometry::default()
            }),
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            metadata: Vec::new(),
            passthrough: Vec::new(),
        }
    }

    fn structural(id: &str, parent: Option<&str>) -> Element {
        Element {
            parent: parent.map(str::to_owned),
            kind: ElementKind::Structural,
            geometry: None,
            ..shape(id, "", Rect::default(), "")
        }
    }

    fn page(elements: Vec<Element>) -> Page {
        let mut page = Page::new("p".into(), "Page-1".into());
        page.root = Some("0".into());
        page.push(structural("0", None));
        page.push(structural("1", Some("0")));
        for e in elements {
            page.push(e);
        }
        page
    }

    fn rect_of(d: &Draft, m: &Model, id: &str) -> Rect {
        d.geometry(m, id).unwrap().rect()
    }

    const GRID_ON: ResizeOptions = ResizeOptions {
        grid: Some(GRID),
        constrained: false,
        centered: false,
        rotation: 0.0,
        min_bounds: None,
    };

    #[test]
    fn js_rounding_and_angles() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(snap(14.9, 10.0), 10.0);
        assert_eq!(snap(15.0, 10.0), 20.0);
        assert_eq!(snap(-15.0, 10.0), -10.0);
        assert_eq!(normalize_angle(-215.0), 145.0);
        assert_eq!(normalize_angle(360.0), 0.0);
        assert_eq!(normalize_angle(-241.3 + 360.0), 118.7);
        assert_eq!(rotation_delta(-30.0, 330.0), 0.0);
        assert_eq!(rotation_delta(0.0, 330.0), -30.0);
        assert_eq!(rotation_delta(350.0, 10.0), 20.0);
    }

    // The expected values in these tests were produced by running the upstream
    // functions themselves (mxVertexHandler.union, resizeVertex and rotateVertex,
    // mxGraph.snapDelta, mxGeometry.rotate, mxUtils.normalizeAngle) from the pinned
    // commit in Node with the same inputs, at scale 1, translate 0 and grid 10.

    #[test]
    fn snap_delta_lands_the_corner_on_the_grid() {
        let on_grid = Rect::new(40.0, 80.0, 120.0, 60.0);
        let d = snap_delta(Point::new(13.0, -7.0), on_grid, Some(GRID), (false, false));
        assert_eq!((d.x, d.y), (10.0, -10.0));
        // A cell at x = 43 is first pulled onto the grid, then moves in grid steps.
        let off = Rect::new(43.0, 80.0, 120.0, 60.0);
        let d = snap_delta(Point::new(13.0, 4.0), off, Some(GRID), (false, false));
        assert_eq!((d.x, d.y), (7.0, 0.0));
        // Within half a grid step of the offset the cell does not move at all.
        let d = snap_delta(Point::new(1.0, 0.0), off, Some(GRID), (false, false));
        assert_eq!(d.x, 0.0);
        let d = snap_delta(Point::new(6.0, 0.0), off, Some(GRID), (false, false));
        assert_eq!(d.x, 0.0);
        let d = snap_delta(Point::new(9.0, 0.0), off, Some(GRID), (false, false));
        assert_eq!(d.x, 7.0);
        // Grid off (Alt): whole units.
        let frac = Rect::new(43.4, 80.0, 120.0, 60.0);
        let d = snap_delta(Point::new(13.2, 4.4), frac, None, (false, false));
        assert!((d.x - 12.6).abs() < 1e-9 && d.y == 4.0);
        // Ignored axes pass through.
        let d = snap_delta(Point::new(13.0, 4.0), off, Some(GRID), (true, true));
        assert_eq!((d.x, d.y), (13.0, 4.0));
    }

    #[test]
    fn resize_each_handle_with_grid() {
        let b = Rect::new(40.0, 80.0, 120.0, 60.0);
        let cases = [
            (Handle::TopLeft, (-13.0, -8.0), (30.0, 70.0, 130.0, 70.0)),
            (Handle::Top, (50.0, 14.0), (40.0, 90.0, 120.0, 50.0)),
            (Handle::TopRight, (26.0, -26.0), (40.0, 50.0, 150.0, 90.0)),
            (Handle::Left, (16.0, 99.0), (60.0, 80.0, 100.0, 60.0)),
            (Handle::Right, (-44.0, 99.0), (40.0, 80.0, 80.0, 60.0)),
            (Handle::BottomLeft, (4.0, 4.0), (40.0, 80.0, 120.0, 60.0)),
            (Handle::Bottom, (0.0, 37.0), (40.0, 80.0, 120.0, 100.0)),
            (Handle::BottomRight, (35.0, 15.0), (40.0, 80.0, 160.0, 80.0)),
        ];
        for (handle, (dx, dy), (x, y, w, h)) in cases {
            let r = resize_bounds(b, dx, dy, handle, &GRID_ON);
            assert_eq!((r.x, r.y, r.width, r.height), (x, y, w, h), "{handle:?}");
        }
    }

    #[test]
    fn resize_without_grid_rounds_to_units() {
        let b = Rect::new(40.0, 80.0, 120.0, 60.0);
        let o = ResizeOptions {
            grid: None,
            ..GRID_ON
        };
        let r = resize_bounds(b, 13.4, 7.5, Handle::BottomRight, &o);
        assert_eq!((r.x, r.y, r.width, r.height), (40.0, 80.0, 133.0, 68.0));
    }

    #[test]
    fn resize_flips_over_the_fixed_side() {
        let b = Rect::new(40.0, 80.0, 120.0, 60.0);
        let r = resize_bounds(b, -150.0, 0.0, Handle::Right, &GRID_ON);
        assert_eq!((r.x, r.width), (10.0, 30.0));
        let r = resize_bounds(b, 0.0, 100.0, Handle::Top, &GRID_ON);
        assert_eq!((r.y, r.height), (140.0, 40.0));
    }

    #[test]
    fn resize_constrained_keeps_the_aspect() {
        let b = Rect::new(40.0, 80.0, 120.0, 60.0);
        let o = ResizeOptions {
            constrained: true,
            ..GRID_ON
        };
        // Bottom right: the width follows the height.
        let r = resize_bounds(b, 5.0, 20.0, Handle::BottomRight, &o);
        assert_eq!((r.x, r.y, r.width, r.height), (40.0, 80.0, 160.0, 80.0));
        // Left: the height follows the width.
        let r = resize_bounds(b, -40.0, 0.0, Handle::Left, &o);
        assert_eq!((r.x, r.y, r.width, r.height), (0.0, 80.0, 160.0, 80.0));
        // Top left keeps the bottom right corner.
        let r = resize_bounds(b, -40.0, 0.0, Handle::TopLeft, &o);
        assert_eq!((r.x, r.y, r.width, r.height), (0.0, 60.0, 160.0, 80.0));
    }

    #[test]
    fn resize_centered_keeps_the_centre() {
        let b = Rect::new(40.0, 80.0, 120.0, 60.0);
        let o = ResizeOptions {
            centered: true,
            ..GRID_ON
        };
        let r = resize_bounds(b, 20.0, 10.0, Handle::BottomRight, &o);
        assert_eq!((r.x, r.y, r.width, r.height), (20.0, 70.0, 160.0, 80.0));
        assert_eq!(r.center(), b.center());
    }

    #[test]
    fn resize_respects_the_children() {
        let b = Rect::new(100.0, 100.0, 200.0, 100.0);
        let o = ResizeOptions {
            min_bounds: Some((Rect::new(20.0, 10.0, 150.0, 60.0), Point::new(100.0, 100.0))),
            ..GRID_ON
        };
        // Shrinking from the right stops at the children's right edge.
        let r = resize_bounds(b, -150.0, -80.0, Handle::BottomRight, &o);
        assert_eq!((r.width, r.height), (170.0, 70.0));
    }

    /// A cell turned by 90 degrees: dragging its right handle (which is at the
    /// bottom on screen) down by 20 makes it 20 wider and keeps its left side
    /// (the top on screen) where it is.
    #[test]
    fn resize_rotated_keeps_the_opposite_side_on_the_page() {
        let geo = Rect::new(100.0, 100.0, 120.0, 60.0);
        let o = ResizeOptions {
            rotation: 90.0,
            ..GRID_ON
        };
        let top_before = Point::new(geo.x, geo.center().y).rotate_around(90.0, geo.center());
        let out = resize_vertex(geo, Point::new(0.0, 20.0), Handle::Right, false, &o);
        let b = out.bounds;
        assert_eq!((b.width, b.height), (140.0, 60.0));
        assert_eq!((b.x, b.y), (90.0, 110.0));
        let top_after = Point::new(b.x, b.center().y).rotate_around(90.0, b.center());
        assert!((top_before.x - top_after.x).abs() < 1e-9);
        assert!((top_before.y - top_after.y).abs() < 1e-9);
        // The cell was re-centred by (-10, 10); the children are shifted back.
        assert!((out.child_offset.x - 10.0).abs() < 1e-9);
        assert!((out.child_offset.y + 10.0).abs() < 1e-9);
    }

    #[test]
    fn resize_rotated_snaps_the_size_not_the_position() {
        let geo = Rect::new(103.0, 100.0, 120.0, 60.0);
        let o = ResizeOptions {
            rotation: 30.0,
            ..GRID_ON
        };
        let out = resize_vertex(geo, Point::new(17.0, 10.0), Handle::Right, false, &o);
        assert_eq!(out.bounds.width % 10.0, 0.0);
        assert_eq!(out.bounds.height, 60.0);
        // Unrotated cells have no child offset.
        let plain = resize_vertex(geo, Point::new(17.0, 10.0), Handle::Right, false, &GRID_ON);
        assert_eq!(plain.child_offset, Point::ZERO);
        assert_eq!(plain.bounds, Rect::new(103.0, 100.0, 137.0, 60.0));
    }

    #[test]
    fn resize_rotated_matches_upstream_numbers() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let check = |out: Resized, b: (f64, f64, f64, f64), co: (f64, f64)| {
            let r = out.bounds;
            assert_eq!((r.x, r.y, r.width, r.height), b);
            assert!(
                close(out.child_offset.x, co.0) && close(out.child_offset.y, co.1),
                "{:?}",
                out.child_offset
            );
        };
        let geo = Rect::new(103.0, 100.0, 120.0, 60.0);
        let o = ResizeOptions {
            rotation: 30.0,
            ..GRID_ON
        };
        check(
            resize_vertex(geo, Point::new(17.0, 10.0), Handle::Right, false, &o),
            (101.66, 105.0, 140.0, 60.0),
            (1.339745962155618, -5.0),
        );
        check(
            resize_vertex(geo, Point::new(-17.0, -22.0), Handle::TopLeft, false, &o),
            (77.51, 83.17, 150.0, 70.0),
            (4.50961894323342, -6.830127018922187),
        );
        let o = ResizeOptions {
            rotation: 45.0,
            grid: None,
            ..GRID_ON
        };
        check(
            resize_vertex(
                Rect::new(100.0, 100.0, 120.0, 60.0),
                Point::new(13.0, 9.0),
                Handle::BottomRight,
                false,
                &o,
            ),
            (98.72, 106.1, 136.0, 57.0),
            (1.2824855787278011, -6.096194077712553),
        );
    }

    #[test]
    fn rotating_a_child_geometry_rounds_as_upstream() {
        let mut g = Geometry {
            x: 30.5,
            y: 10.0,
            width: 41.0,
            height: 21.0,
            ..Geometry::default()
        };
        rotate_geometry(&mut g, -30.0, Point::new(100.0, 50.0));
        assert_eq!((g.x, g.y), (22.0, 38.0));
    }

    #[test]
    fn rotation_follows_the_pointer_with_raster() {
        let bounds = Rect::new(100.0, 100.0, 120.0, 60.0);
        let center = bounds.center();
        let handle = rotation_handle(bounds, 12.0);
        let start = RotationStart::new(handle, center);
        // The pointer on the handle itself: no turn.
        assert_eq!(rotation_at(center, handle, start, true, 1.0), 0.0);
        // A quarter turn of the handle around the centre.
        let quarter = handle.rotate_around(90.0, center);
        assert_eq!(rotation_at(center, quarter, start, true, 1.0), 90.0);
        let back = handle.rotate_around(-90.0, center);
        assert_eq!(rotation_at(center, back, start, true, 1.0), 270.0);
        // 37 degrees: close to the centre snaps to 15s, further out to 5s, far to 1s.
        let near = handle.rotate_around(37.0, center);
        assert_eq!(rotation_at(center, near, start, true, 1.0), 30.0);
        let scale = |p: Point, f: f64| {
            Point::new(
                center.x + (p.x - center.x) * f,
                center.y + (p.y - center.y) * f,
            )
        };
        let d = start.dist;
        assert_eq!(
            rotation_at(center, scale(near, (d + 10.0) / d), start, true, 1.0),
            35.0
        );
        assert_eq!(
            rotation_at(center, scale(near, (d + 40.0) / d), start, true, 1.0),
            37.0
        );
        // Without the raster (Alt): tenths of a degree.
        let odd = handle.rotate_around(37.26, center);
        assert_eq!(rotation_at(center, odd, start, false, 1.0), 37.3);
    }

    #[test]
    fn move_translates_topmost_cells_only() {
        let page = page(vec![
            shape("g", "1", Rect::new(100.0, 100.0, 200.0, 100.0), "group"),
            shape("c", "g", Rect::new(10.0, 10.0, 50.0, 30.0), ""),
            shape("a", "1", Rect::new(0.0, 0.0, 80.0, 40.0), ""),
        ]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        let mut d = Draft::default();
        move_cells(
            &m,
            &mut d,
            &["g".into(), "c".into(), "a".into()],
            30.0,
            -20.0,
        );
        assert_eq!(rect_of(&d, &m, "g"), Rect::new(130.0, 80.0, 200.0, 100.0));
        assert_eq!(rect_of(&d, &m, "a"), Rect::new(30.0, -20.0, 80.0, 40.0));
        // The child keeps its geometry: it moves with its parent.
        assert!(d.changed_geometry("c").is_none());
        assert_eq!(
            absolute_rect(&m, &d, "c"),
            Some(Rect::new(140.0, 90.0, 50.0, 30.0))
        );
    }

    #[test]
    fn move_of_a_relative_child_changes_its_offset_in_the_parents_axes() {
        let mut port = shape("p", "a", Rect::new(1.0, 0.5, 10.0, 10.0), "");
        port.geometry.as_mut().unwrap().relative = true;
        port.geometry.as_mut().unwrap().offset = Some(Point::new(-5.0, -5.0));
        let page = page(vec![
            shape("a", "1", Rect::new(0.0, 0.0, 80.0, 40.0), "rotation=90;"),
            port,
        ]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        let mut d = Draft::default();
        move_cells(&m, &mut d, &["p".into()], 10.0, 0.0);
        let g = d.changed_geometry("p").unwrap();
        // Turned back by the parent's 90 degrees, (10, 0) is (0, -10).
        assert_eq!((g.x, g.y), (1.0, 0.5));
        assert_eq!(g.offset, Some(Point::new(-5.0, -15.0)));
    }

    #[test]
    fn move_carries_an_edges_points() {
        let mut edge = shape("e", "1", Rect::default(), "");
        edge.kind = ElementKind::Edge;
        edge.geometry = Some(Geometry {
            relative: true,
            source_point: Some(Point::new(10.0, 10.0)),
            target_point: Some(Point::new(90.0, 50.0)),
            points: vec![Point::new(50.0, 10.0)],
            ..Geometry::default()
        });
        let page = page(vec![edge]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        let mut d = Draft::default();
        move_cells(&m, &mut d, &["e".into()], 5.0, 7.0);
        let g = d.changed_geometry("e").unwrap();
        assert_eq!(g.source_point, Some(Point::new(15.0, 17.0)));
        assert_eq!(g.target_point, Some(Point::new(95.0, 57.0)));
        assert_eq!(g.points, vec![Point::new(55.0, 17.0)]);
        assert_eq!((g.x, g.y), (0.0, 0.0));
    }

    #[test]
    fn resizing_a_group_scales_its_children() {
        let page = page(vec![
            shape("g", "1", Rect::new(100.0, 100.0, 200.0, 100.0), "group"),
            shape("c", "g", Rect::new(20.0, 10.0, 50.0, 30.0), ""),
            shape(
                "f",
                "g",
                Rect::new(100.0, 50.0, 40.0, 40.0),
                "aspect=fixed;",
            ),
            shape("s", "1", Rect::new(0.0, 0.0, 200.0, 100.0), "swimlane"),
            shape("sc", "s", Rect::new(20.0, 30.0, 50.0, 30.0), ""),
        ]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        assert!(is_recursive_resize(&m, "g"));
        assert!(!is_recursive_resize(&m, "s"));
        assert!(!is_recursive_resize(&m, "c"));
        let mut d = Draft::default();
        let resized = Resized {
            bounds: Rect::new(100.0, 100.0, 400.0, 150.0),
            child_offset: Point::ZERO,
        };
        resize_cell(&m, &mut d, "g", &resized, true);
        assert_eq!(rect_of(&d, &m, "g"), Rect::new(100.0, 100.0, 400.0, 150.0));
        assert_eq!(rect_of(&d, &m, "c"), Rect::new(40.0, 15.0, 100.0, 45.0));
        // Fixed aspect: position scales, the size by the smaller factor.
        assert_eq!(rect_of(&d, &m, "f"), Rect::new(200.0, 75.0, 60.0, 60.0));
        // Without recursion (Alt, or a swimlane) the children stay.
        let mut d = Draft::default();
        resize_cell(&m, &mut d, "s", &resized, false);
        assert!(d.changed_geometry("sc").is_none());
    }

    #[test]
    fn resizing_a_child_extends_its_parent() {
        let page = page(vec![
            shape("g", "1", Rect::new(100.0, 100.0, 200.0, 100.0), "group"),
            shape("c", "g", Rect::new(20.0, 10.0, 50.0, 30.0), ""),
            shape("n", "1", Rect::new(0.0, 0.0, 200.0, 100.0), "expand=0;"),
            shape("nc", "n", Rect::new(20.0, 10.0, 50.0, 30.0), ""),
        ]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        let mut d = Draft::default();
        let grow = |x| Resized {
            bounds: Rect::new(x, 10.0, 230.0, 30.0),
            child_offset: Point::ZERO,
        };
        resize_cell(&m, &mut d, "c", &grow(20.0), false);
        assert_eq!(rect_of(&d, &m, "g"), Rect::new(100.0, 100.0, 250.0, 100.0));
        resize_cell(&m, &mut d, "nc", &grow(20.0), false);
        assert!(d.changed_geometry("n").is_none());
    }

    #[test]
    fn rotating_a_group_carries_its_children_round_its_centre() {
        let page = page(vec![
            shape("g", "1", Rect::new(100.0, 100.0, 200.0, 100.0), "group"),
            shape("c", "g", Rect::new(0.0, 0.0, 50.0, 30.0), "rotation=10;"),
        ]);
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        let mut d = Draft::default();
        rotate_cell(&m, &mut d, "g", 90.0);
        assert_eq!(d.changed_rotation("g"), Some(90.0));
        assert_eq!(d.changed_rotation("c"), Some(100.0));
        // The group itself stays; the child's centre (25, 15) turns round (100, 50)
        // to (135, -25), so its corner is at (110, -40).
        assert!(d.changed_geometry("g").is_none());
        assert_eq!(rect_of(&d, &m, "c"), Rect::new(110.0, -40.0, 50.0, 30.0));
        // Turning back restores the child exactly.
        rotate_cell(&m, &mut d, "g", -90.0);
        assert_eq!(d.changed_rotation("g"), Some(0.0));
        assert_eq!(rect_of(&d, &m, "c"), Rect::new(0.0, 0.0, 50.0, 30.0));
    }

    #[test]
    fn permissions_follow_styles_and_locked_layers() {
        let mut page = page(vec![
            shape(
                "a",
                "1",
                Rect::new(0.0, 0.0, 10.0, 10.0),
                "movable=0;rotatable=0;",
            ),
            shape(
                "b",
                "1",
                Rect::new(0.0, 0.0, 10.0, 10.0),
                "resizable=0;deletable=0;",
            ),
        ]);
        page.push(Element {
            style: Style::parse("locked=1;"),
            ..structural("L", Some("0"))
        });
        page.push(shape("c", "L", Rect::new(0.0, 0.0, 10.0, 10.0), ""));
        let index = PageIndex::build(&page);
        let m = Model {
            page: &page,
            index: &index,
        };
        assert!(!m.is_movable("a") && m.is_resizable("a") && !m.is_rotatable("a"));
        assert!(m.is_movable("b") && !m.is_resizable("b") && !m.is_deletable("b"));
        assert!(!m.is_movable("c") && !m.is_resizable("c") && !m.is_deletable("c"));
        assert!(!m.is_movable("1"));
    }
}
