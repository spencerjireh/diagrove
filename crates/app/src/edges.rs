// Ported from jgraph/drawio mxgraph/src/handler/mxConnectionHandler.js,
// mxgraph/src/handler/mxEdgeHandler.js, mxgraph/src/handler/mxElbowEdgeHandler.js,
// mxgraph/src/handler/mxEdgeSegmentHandler.js, mxgraph/src/handler/mxConstraintHandler.js,
// mxgraph/src/view/mxGraph.js and js/grapheditor/Graph.js (HoverIcons,
// keepEdgeLabelPositions) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Drawing and editing edges.
//!
//! [`hover`] works out what the pointer offers when no button is down: the
//! connection points of the shape under it ([`Focus`]) and the hover arrows.
//! [`handles`] lists the handles of a selected edge. [`EdgeDrag`] is a drag that
//! draws a new edge from a shape, or moves an end, a waypoint, a segment or the
//! label of an edge; it keeps the edge as it would be for the preview, and turns
//! into operations when the button is released ([`EdgeDrag::finish`]).

use std::collections::HashSet;

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry};
use diagrove_replica::{ElementInit, End, Op, Place, StyleValue};

use crate::connect::{self, Arrow, Constraint, TOLERANCE};
use crate::edit::Mods;
use crate::editor::Viewport;
use crate::geometry::{absolute_rect, js_round, snap, Draft, Model, GRID};
use crate::hit::HitIndex;
use crate::view::partial_page;

/// How far, in screen points, a press moves before it is a drag (`mxGraph.tolerance`).
pub const DRAG_TOLERANCE: f64 = TOLERANCE;

/// `HoverIcons.prototype.mainHandle`: waypoint and segment handles.
pub const HANDLE: f64 = 18.0;
/// `HoverIcons.prototype.terminalHandle`: the end of an edge that is connected.
pub const TERMINAL_HANDLE: f64 = 22.0;
/// `HoverIcons.prototype.secondaryHandle`: the label handle.
pub const LABEL_HANDLE: f64 = 16.0;
/// `mxEdgeHandler.getSnapToTerminalTolerance`, in screen points.
const SNAP_TO_TERMINAL: f64 = 2.0;
/// How close to the outline of a shape, in screen points, the pointer connects
/// to the outline (the stroke of draw.io's highlight, which takes the events).
const OUTLINE_REACH: f64 = 3.0;
/// The style of a new edge: draw.io's default edge style
/// (`Graph.createCurrentEdgeStyle`) and the keys every new cell gets
/// (`pasteNewCellStyles`).
pub const NEW_EDGE_STYLE: &str =
    "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;";
const NEW_CELL_STYLE: &str = "defaultLabelBackgroundColor=page;labelPadding=0 4;";

fn screen(vp: &Viewport, p: Point) -> Point {
    let (x, y) = vp.to_screen(p);
    Point::new(x, y)
}

/// `mxUtils.intersects`: true when two rectangles overlap with positive area.
fn intersects(a: Rect, b: Rect) -> bool {
    if a.width <= 0.0 || a.height <= 0.0 || b.width <= 0.0 || b.height <= 0.0 {
        return false;
    }
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// A number written into a style the way JavaScript prints it.
pub fn js_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn is_connectable(m: &Model, id: &str) -> bool {
    m.get(id).is_some_and(|e| {
        e.kind == ElementKind::Shape
            && e.connectable
            && e.style.get("connectable") != Some("0")
            && !m.is_locked(id)
    })
}

/// The route of an edge with the draft applied, as the view computes it.
pub fn route(m: &Model, d: &Draft, id: &str) -> Option<Vec<Point>> {
    let ids: HashSet<String> = [id.to_owned()].into();
    let page = partial_page(m, &ids, Some(d), false);
    diagrove_scene::edge_route(&page, id)
}

/// The edge as the draft has it, or as the page has it.
fn edge_of<'a>(m: &Model<'a>, d: &'a Draft, id: &str) -> Option<&'a Element> {
    d.element(id).or_else(|| m.get(id))
}

/// The origin that waypoints and terminal points of a child of `parent` are
/// relative to: the parent's position when it is a shape.
fn parent_origin(m: &Model, d: &Draft, parent: Option<&str>) -> Point {
    parent
        .filter(|p| m.get(p).is_some_and(|e| e.kind == ElementKind::Shape))
        .and_then(|p| absolute_rect(m, d, p))
        .map_or(Point::ZERO, |r| r.origin())
}

// ---- connection points under the pointer (mxConstraintHandler) ---------------

/// The shape whose connection points are shown, and the point under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub id: String,
    /// The connection points, with where they are on the page.
    pub points: Vec<(Constraint, Point)>,
    /// The point under the pointer, as an index into `points`.
    pub current: Option<usize>,
    /// Screen area in which the focus stays on this shape.
    area: Rect,
}

impl Focus {
    pub fn constraint(&self) -> Option<(Constraint, Point)> {
        self.current.map(|i| self.points[i])
    }
}

/// The 5 x 5 box of a connection point image, in screen points.
fn point_box(vp: &Viewport, p: Point) -> Rect {
    let s = screen(vp, p);
    let half = connect::POINT_SIZE / 2.0;
    Rect::new(
        js_round(s.x - half),
        js_round(s.y - half),
        connect::POINT_SIZE,
        connect::POINT_SIZE,
    )
}

/// What [`update_focus`] needs to know about the page.
pub struct Probe<'a, 'b> {
    pub m: &'a Model<'b>,
    pub d: &'a Draft,
    pub hit: &'a HitIndex,
    pub vp: &'a Viewport,
    /// Hit tolerance in page units.
    pub hit_tolerance: f64,
    /// Elements the pointer looks through (the edge being changed).
    pub skip: &'a dyn Fn(&str) -> bool,
}

impl Probe<'_, '_> {
    /// `mxConstraintHandler.getCellForEvent`: the connectable shape under `p`.
    fn shape_at(&self, p: Point) -> Option<String> {
        let id = self
            .hit
            .hit_where(p, self.hit_tolerance, &|id| !(self.skip)(id))?;
        let e = self.m.get(id)?;
        if e.kind != ElementKind::Shape {
            return None;
        }
        if is_connectable(self.m, id) {
            return Some(id.to_owned());
        }
        e.parent
            .as_deref()
            .filter(|p| is_connectable(self.m, p))
            .map(str::to_owned)
    }

    fn terminal(&self, id: &str) -> Option<diagrove_routing::Terminal> {
        connect::terminal(self.m, self.d, id)
    }
}

/// `mxConstraintHandler.update`: the shape whose points show at the raw pointer
/// position `p`, keeping `prev` while the pointer stays near it.
pub fn update_focus(
    probe: &Probe,
    prev: Option<Focus>,
    p: Point,
    ignore: &dyn Fn(&str) -> bool,
) -> Option<Focus> {
    let s = screen(probe.vp, p);
    let mouse = Rect::new(
        s.x - TOLERANCE,
        s.y - TOLERANCE,
        2.0 * TOLERANCE,
        2.0 * TOLERANCE,
    );
    let under = probe.shape_at(p).filter(|id| !ignore(id));
    let nearest = |f: &Focus| {
        let mut best: Option<(usize, f64)> = None;
        for (i, (_, cp)) in f.points.iter().enumerate() {
            let b = point_box(probe.vp, *cp);
            if intersects(b, mouse) {
                let c = b.center();
                let d = (c.x - s.x).powi(2) + (c.y - s.y).powi(2);
                if best.is_none_or(|(_, m)| d < m) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|(i, _)| i)
    };
    let keep = prev.as_ref().is_some_and(|f| {
        intersects(f.area, mouse)
            && (under.is_none() || under.as_deref() == Some(f.id.as_str()) || nearest(f).is_some())
            && probe.m.get(&f.id).is_some()
    });
    let mut focus = if keep {
        prev?
    } else {
        let id = under?;
        let e = probe.m.get(&id)?;
        let t = probe.terminal(&id)?;
        let points: Vec<(Constraint, Point)> = connect::constraints(e)
            .into_iter()
            .map(|c| (c, connect::connection_point(&t, c, true)))
            .collect();
        let bbox = connect::vertex_bbox(e, t.bounds, t.rotation);
        let lo = screen(probe.vp, bbox.origin());
        let mut area = Rect::new(
            lo.x,
            lo.y,
            bbox.width * probe.vp.zoom,
            bbox.height * probe.vp.zoom,
        );
        for (_, cp) in &points {
            area = area.union(&point_box(probe.vp, *cp));
        }
        Focus {
            id,
            points,
            current: None,
            area: area.grow(TOLERANCE),
        }
    };
    focus.current = nearest(&focus);
    Some(focus)
}

// ---- hover arrows (HoverIcons) -----------------------------------------------

/// What the pointer offers with no button down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hover {
    pub focus: Option<Focus>,
    /// The shape that shows hover arrows, and the arrows (page rectangles).
    pub arrows: Option<(String, Vec<(Arrow, Rect)>)>,
}

impl Hover {
    /// The hover arrow under `p`: its image grown by the tolerance padding.
    pub fn arrow_at(&self, p: Point, vp: &Viewport) -> Option<(String, Arrow)> {
        let (id, arrows) = self.arrows.as_ref()?;
        let pad = TOLERANCE / vp.zoom;
        arrows
            .iter()
            .find(|(_, r)| r.grow(pad).contains(p))
            .map(|(a, _)| (id.clone(), *a))
    }
}

fn arrows_for(probe: &Probe, id: &str) -> Option<Vec<(Arrow, Rect)>> {
    let m = probe.m;
    let e = m.get(id)?;
    if !is_connectable(m, id) || e.style.get("allowArrows") == Some("0") {
        return None;
    }
    if e.geometry.as_ref().is_some_and(|g| g.relative)
        && e.parent
            .as_deref()
            .and_then(|p| m.get(p))
            .is_some_and(|p| p.kind == ElementKind::Edge)
    {
        return None;
    }
    let t = probe.terminal(id)?;
    let bbox = connect::vertex_bbox(e, t.bounds, t.rotation);
    let sides_only = e.style.get("portConstraint") == Some("eastwest");
    let arrows = connect::hover_arrows(
        bbox,
        t.bounds.center(),
        probe.vp.origin,
        probe.vp.zoom,
        sides_only,
    );
    // checkCollisions: an arrow over another, not much larger shape is hidden,
    // unless one large shape is behind every side.
    let z = probe.vp.zoom;
    let grow = (TOLERANCE + 2.0) / z;
    let bds = bbox.grow(grow);
    let c = t.bounds.center();
    let at = |x: f64, y: f64| probe.hit.hit(Point::new(x, y), 0.0).map(str::to_owned);
    let right = at(bds.right() + connect::ARROW_RIGHT.0 / 2.0 / z, c.y);
    let left = at(bds.x - connect::ARROW_LEFT.0 / 2.0 / z, c.y);
    let top = at(c.x, bds.y - connect::ARROW_UP.1 / 2.0 / z);
    let bottom = at(c.x, bds.bottom() + connect::ARROW_DOWN.1 / 2.0 / z);
    if right.is_some() && right == left && left == top && top == bottom {
        return Some(arrows);
    }
    let size = |id: &str| {
        m.get(id)
            .and_then(|e| e.geometry.as_ref())
            .map(|g| (g.width, g.height))
    };
    let own = size(id);
    let hidden = |cell: &Option<String>| {
        let Some(cell) = cell else { return false };
        let is_vertex = m.get(cell).is_some_and(|e| e.kind == ElementKind::Shape);
        let ancestor = m.in_or_under(id, &|a| a == cell);
        let swimlane = m.get(cell).is_some_and(crate::geometry::is_swimlane);
        // Only shapes hide arrows: upstream's test reads `false.height` for an
        // edge, which is never smaller.
        if !is_vertex {
            return false;
        }
        let small = match (size(cell), own) {
            (Some((w, h)), Some((ow, oh))) => h < 3.0 * oh && w < 3.0 * ow,
            _ => true,
        };
        !ancestor && !swimlane && small
    };
    Some(
        arrows
            .into_iter()
            .filter(|(a, _)| {
                !hidden(match a {
                    Arrow::Up => &top,
                    Arrow::Right => &right,
                    Arrow::Down => &bottom,
                    Arrow::Left => &left,
                })
            })
            .collect(),
    )
}

/// The hover state at the raw pointer position `p` with no button down.
pub fn hover(
    probe: &Probe,
    prev: &Hover,
    p: Point,
    mods: Mods,
    selected: &dyn Fn(&str) -> bool,
) -> Hover {
    // HoverIcons.isResetEvent and the constraint handler's Alt reset.
    if mods.alt && !mods.shift {
        return Hover::default();
    }
    let focus = update_focus(probe, prev.focus.clone(), p, selected);
    if mods.shift {
        return Hover {
            focus,
            arrows: None,
        };
    }
    let under = probe
        .hit
        .hit(p, probe.hit_tolerance)
        .filter(|id| {
            probe
                .m
                .get(id)
                .is_some_and(|e| e.kind == ElementKind::Shape)
        })
        .map(str::to_owned);
    // The arrow images lie above the diagram: over one, nothing else changes.
    if prev.arrow_at(p, probe.vp).is_some() {
        return Hover {
            focus,
            arrows: prev.arrows.clone(),
        };
    }
    // The arrows stay while the pointer is near the shape.
    let stays = prev.arrows.as_ref().is_some_and(|(id, arrows)| {
        let Some(t) = probe.terminal(id) else {
            return false;
        };
        let pad = 10.0 / probe.vp.zoom;
        let mut area = t.bounds.rotated_bounds(t.rotation);
        for (_, r) in arrows {
            area = area.union(&r.grow(TOLERANCE / probe.vp.zoom));
        }
        area.grow(pad).contains(p) && (under.is_none() || under.as_deref() == Some(id.as_str()))
    });
    let arrows = if stays {
        prev.arrows.clone()
    } else {
        under.and_then(|id| arrows_for(probe, &id).map(|a| (id, a)))
    };
    Hover { focus, arrows }
}

// ---- handles of a selected edge ------------------------------------------------

/// Which draw.io handler edits an edge (`Graph.createEdgeHandler`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// `mxEdgeHandler`: a handle at each waypoint.
    Plain,
    /// `mxElbowEdgeHandler`: one handle in the middle.
    Elbow,
    /// `mxEdgeSegmentHandler`: one handle per segment.
    Segment,
}

fn has_fixed(e: &Element, source: bool) -> bool {
    let (x, y) = if source {
        ("exitX", "exitY")
    } else {
        ("entryX", "entryY")
    };
    e.style.f64(x).is_some() && e.style.f64(y).is_some()
}

/// `mxGraphView.getEdgeStyle` reduced to the handler it selects.
pub fn handler_kind(e: &Element) -> Handler {
    let points = e.geometry.as_ref().map_or(0, |g| g.points.len());
    let is_loop = e.source.is_some() && e.source == e.target;
    let loop_style = is_loop
        && points < 2
        && (!e.style.flag("orthogonalLoop", false)
            || (!has_fixed(e, true) && !has_fixed(e, false)));
    let style = if loop_style {
        Some(e.style.get("loop").unwrap_or("loopEdgeStyle"))
    } else if e.style.flag("noEdgeStyle", false) {
        None
    } else {
        e.style.get("edgeStyle")
    };
    match style {
        Some(
            "elbowEdgeStyle" | "sideToSideEdgeStyle" | "topToBottomEdgeStyle" | "loopEdgeStyle",
        ) => Handler::Elbow,
        Some("orthogonalEdgeStyle" | "segmentEdgeStyle") => Handler::Segment,
        _ => Handler::Plain,
    }
}

/// `mxEdgeHandler.isVirtualBendsEnabled`.
fn virtual_bends_enabled(e: &Element) -> bool {
    let style = e.style.get("edgeStyle");
    (style.is_none() || style == Some("none") || e.style.flag("noEdgeStyle", false))
        && e.style.get("shape") != Some("arrow")
}

/// The handles of a selected edge, in page units.
#[derive(Clone, Debug, PartialEq)]
pub struct Handles {
    pub kind: Handler,
    pub route: Vec<Point>,
    /// Centre and size (screen points) of each bend: the source end first, the
    /// target end last, waypoints or segment handles between.
    pub bends: Vec<(Point, f64)>,
    /// Handles in the middle of segments that add a waypoint.
    pub virtuals: Vec<Point>,
    /// Where the label is anchored, when the edge has a label to move.
    pub label: Option<Point>,
    pub label_boxes: Vec<Rect>,
}

/// `mxEdgeSegmentHandler.getCurrentPoints`, with the tolerance in page units.
fn segment_points(route: &[Point], zoom: f64) -> Vec<Point> {
    let tol = 1.0_f64.max(zoom) / zoom;
    let n = route.len();
    let straight = n == 2
        || (n == 3
            && (((route[0].x - route[1].x).abs() < tol && (route[1].x - route[2].x).abs() < tol)
                || ((route[0].y - route[1].y).abs() < tol
                    && (route[1].y - route[2].y).abs() < tol)));
    if straight {
        let c = Point::new(
            route[0].x + (route[n - 1].x - route[0].x) / 2.0,
            route[0].y + (route[n - 1].y - route[0].y) / 2.0,
        );
        vec![route[0], c, c, route[n - 1]]
    } else {
        route.to_vec()
    }
}

fn label_anchor(e: &Element, route: &[Point]) -> Point {
    let geo = e.geometry.clone().unwrap_or_default();
    let offset = geo.offset.unwrap_or(Point::ZERO);
    if geo.relative {
        connect::label_point(route, geo.x, geo.y, offset)
    } else {
        let (p0, pe) = (route[0], route[route.len() - 1]);
        Point::new(
            p0.x + (pe.x - p0.x) / 2.0 + offset.x,
            p0.y + (pe.y - p0.y) / 2.0 + offset.y,
        )
    }
}

/// The handles draw.io shows for the selected edge `id`.
pub fn handles(m: &Model, d: &Draft, hit: &HitIndex, id: &str, vp: &Viewport) -> Option<Handles> {
    let e = edge_of(m, d, id).filter(|e| e.kind == ElementKind::Edge)?;
    if m.is_locked(id) {
        return None;
    }
    let route = route(m, d, id)?;
    if route.len() < 2 {
        return None;
    }
    let kind = handler_kind(e);
    let bendable = e.style.get("bendable") != Some("0");
    let n = route.len();
    let end_size = |source: bool| {
        let connected = if source { &e.source } else { &e.target };
        if connected.is_some() {
            TERMINAL_HANDLE
        } else {
            HANDLE
        }
    };
    let mut bends = vec![(route[0], end_size(true))];
    let mut virtuals = Vec::new();
    match kind {
        Handler::Plain => {
            if bendable {
                let entity = e.style.get("edgeStyle") == Some("entityRelationEdgeStyle");
                if !entity {
                    for p in &route[1..n - 1] {
                        bends.push((*p, HANDLE));
                    }
                }
                if virtual_bends_enabled(e) {
                    for w in route.windows(2) {
                        virtuals.push(Point::new(
                            w[0].x + (w[1].x - w[0].x) / 2.0,
                            w[0].y + (w[1].y - w[0].y) / 2.0,
                        ));
                    }
                }
            }
        }
        Handler::Elbow => {
            if bendable {
                let (p0, pe) = (route[1], route[n - 2]);
                bends.push((
                    Point::new(p0.x + (pe.x - p0.x) / 2.0, p0.y + (pe.y - p0.y) / 2.0),
                    HANDLE,
                ));
            }
        }
        Handler::Segment => {
            if bendable {
                let mut pts = segment_points(&route, vp.zoom);
                let r = |v: f64| js_round(v * vp.zoom);
                if pts.len() == 4 && r(pts[1].x - pts[2].x) == 0.0 && r(pts[1].y - pts[2].y) == 0.0
                {
                    let last = pts[3];
                    if r(pts[0].y - last.y) == 0.0 {
                        let cx = pts[0].x + (last.x - pts[0].x) / 2.0;
                        pts[1].x = cx;
                        pts[2].x = cx;
                    } else {
                        let cy = pts[0].y + (last.y - pts[0].y) / 2.0;
                        pts[1].y = cy;
                        pts[2].y = cy;
                    }
                }
                for w in pts.windows(2) {
                    bends.push((
                        Point::new(
                            w[0].x + (w[1].x - w[0].x) / 2.0,
                            w[0].y + (w[1].y - w[0].y) / 2.0,
                        ),
                        HANDLE,
                    ));
                }
            }
        }
    }
    bends.push((route[n - 1], end_size(false)));
    let movable = !e.label.is_empty() && e.style.get("movableLabel") != Some("0");
    let label = movable.then(|| label_anchor(e, &route));
    let label_boxes = if movable {
        hit.label_boxes(id)
    } else {
        Vec::new()
    };
    Some(Handles {
        kind,
        route,
        bends,
        virtuals,
        label,
        label_boxes,
    })
}

/// A handle of a selected edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Label,
    /// Index into [`Handles::bends`].
    Bend(usize),
    /// Index into [`Handles::virtuals`].
    Virtual(usize),
}

/// The screen box of a handle, placed as upstream places it.
pub fn handle_box(vp: &Viewport, c: Point, size: f64) -> Rect {
    let s = screen(vp, c);
    Rect::new(
        (s.x - size / 2.0).floor(),
        (s.y - size / 2.0).floor(),
        size,
        size,
    )
}

/// `mxEdgeHandler.getHandleForEvent`: the handle under `p`, nearest centre
/// winning and later handles winning ties.
pub fn grab_at(h: &Handles, vp: &Viewport, p: Point) -> Option<Grab> {
    let s = screen(vp, p);
    let mut min: Option<f64> = None;
    let mut check = |b: Rect| {
        if !b.contains(s) {
            return false;
        }
        let c = b.center();
        let d = (s.x - c.x).powi(2) + (s.y - c.y).powi(2);
        if min.is_none_or(|m| d <= m) {
            min = Some(d);
            true
        } else {
            false
        }
    };
    let mut result = None;
    if let Some(l) = h.label {
        let b = Rect::new(
            js_round(screen(vp, l).x - LABEL_HANDLE / 2.0),
            js_round(screen(vp, l).y - LABEL_HANDLE / 2.0),
            LABEL_HANDLE,
            LABEL_HANDLE,
        );
        if h.label_boxes.iter().any(|r| r.contains(p)) || check(b) {
            result = Some(Grab::Label);
        }
    }
    for (i, (c, size)) in h.bends.iter().enumerate() {
        if check(handle_box(vp, *c, *size)) {
            result = Some(Grab::Bend(i));
        }
    }
    for (i, c) in h.virtuals.iter().enumerate() {
        if check(handle_box(vp, *c, HANDLE)) {
            result = Some(Grab::Virtual(i));
        }
    }
    result
}

// ---- drags -----------------------------------------------------------------------

/// What a drag does.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// A new edge from `source`, at a connection point or floating.
    Connect {
        source: String,
        constraint: Option<Constraint>,
        /// The press point, or the connection point pressed.
        first: Point,
        parent_hint: Option<String>,
    },
    /// An end of an existing edge.
    Terminal {
        source: bool,
    },
    /// A waypoint of a straight edge or the middle of an elbow edge (bend index).
    Bend(usize),
    /// A new waypoint in the middle of segment `i`.
    Virtual(usize),
    /// A segment of an orthogonal edge (bend index).
    Segment(usize),
    Label {
        offset: Point,
    },
}

/// Where a dragged end ends up.
#[derive(Clone, Debug, PartialEq)]
pub enum End_ {
    /// On a shape, at a fixed point or floating (`None`).
    Shape(String, Option<Constraint>),
    /// Not connected, at this point relative to the edge's parent.
    Loose(Point),
}

/// An edge being drawn or changed.
#[derive(Clone, Debug)]
pub struct EdgeDrag {
    pub edge: String,
    pub mode: Mode,
    /// Whether the pointer has moved enough for the drag to count.
    pub started: bool,
    start: Point,
    original: Element,
    handles: Option<Handles>,
    /// Connection points shown under the pointer.
    pub focus: Option<Focus>,
    /// The shape the dragged end would connect to, for the highlight.
    pub target: Option<String>,
    /// The page point of the dragged end or handle.
    pub current: Point,
    /// The edge as it would be.
    pub preview: Element,
    end: Option<End_>,
    points: Option<Vec<Point>>,
    label: Option<Point>,
    is_new: bool,
}

/// Where an end of `e` is attached, with its fixed point.
fn end_constraint(e: &Element, source: bool) -> Option<Constraint> {
    let p = if source { "exit" } else { "entry" };
    let x = e.style.f64(&format!("{p}X"))?;
    let y = e.style.f64(&format!("{p}Y"))?;
    Some(Constraint {
        x,
        y,
        perimeter: e.style.get(&format!("{p}Perimeter")) != Some("0"),
        dx: e.style.f64_or(&format!("{p}Dx"), 0.0),
        dy: e.style.f64_or(&format!("{p}Dy"), 0.0),
    })
}

/// `mxGraph.setConnectionConstraint` as style keys: `None` removes them.
fn constraint_keys(c: Option<&Constraint>, source: bool) -> Vec<(String, Option<String>)> {
    let p = if source { "exit" } else { "entry" };
    let k = |s: &str| format!("{p}{s}");
    match c {
        None => ["X", "Y", "Dx", "Dy", "Perimeter"]
            .iter()
            .map(|s| (k(s), None))
            .collect(),
        Some(c) => vec![
            (k("X"), Some(js_num(c.x))),
            (k("Y"), Some(js_num(c.y))),
            (k("Dx"), Some(js_num(c.dx))),
            (k("Dy"), Some(js_num(c.dy))),
            (k("Perimeter"), (!c.perimeter).then(|| "0".to_owned())),
        ],
    }
}

fn apply_keys(e: &mut Element, keys: &[(String, Option<String>)]) {
    for (k, v) in keys {
        match v {
            Some(v) => e.style.set(k, v),
            None => e.style.remove(k),
        }
    }
}

/// `mxGraphModel.getNearestCommonAncestor`.
fn common_ancestor(m: &Model, a: &str, b: &str) -> Option<String> {
    let parent = |id: &str| m.get(id).and_then(|e| e.parent.clone());
    let depth = |id: &str| {
        let mut n: usize = 0;
        let mut p = parent(id);
        while let Some(id) = p {
            n += 1;
            p = parent(&id);
            if n > 256 {
                break;
            }
        }
        n
    };
    let (da, db) = (depth(a), depth(b));
    let (mut cell, mut deeper) = if da > db {
        (b.to_owned(), a.to_owned())
    } else {
        (a.to_owned(), b.to_owned())
    };
    for _ in 0..da.abs_diff(db) {
        deeper = parent(&deeper)?;
    }
    if da == db {
        cell = parent(&cell)?;
        deeper = parent(&deeper)?;
    }
    for _ in 0..256 {
        if cell == deeper {
            return Some(cell);
        }
        cell = parent(&cell)?;
        deeper = parent(&deeper)?;
    }
    None
}

impl EdgeDrag {
    /// A new edge from `source` (`mxConnectionHandler.start` or a press on a
    /// connection point). `id` is the ID the new edge will get.
    pub fn connect(
        m: &Model,
        source: &str,
        constraint: Option<Constraint>,
        first: Point,
        id: String,
    ) -> Option<Self> {
        let s = m.get(source)?;
        let mut init = Element {
            id: id.clone(),
            parent: s.parent.clone(),
            kind: ElementKind::Edge,
            label: String::new(),
            style: diagrove_style::Style::parse(NEW_EDGE_STYLE),
            geometry: Some(Geometry {
                relative: true,
                ..Geometry::default()
            }),
            source: Some(source.to_owned()),
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            metadata: Vec::new(),
            passthrough: Default::default(),
        };
        if let Some(c) = constraint {
            apply_keys(&mut init, &constraint_keys(Some(&c), true));
        }
        Some(Self {
            edge: id,
            mode: Mode::Connect {
                source: source.to_owned(),
                constraint,
                first,
                parent_hint: s.parent.clone(),
            },
            started: false,
            start: first,
            preview: init.clone(),
            original: init,
            handles: None,
            focus: None,
            target: None,
            current: first,
            end: None,
            points: None,
            label: None,
            is_new: true,
        })
    }

    /// A drag of a handle of the selected edge.
    pub fn handle(
        m: &Model,
        d: &Draft,
        edge: &str,
        handles: Handles,
        grab: Grab,
        at: Point,
    ) -> Option<Self> {
        let e = edge_of(m, d, edge)?.clone();
        let last = handles.bends.len() - 1;
        let mode = match grab {
            Grab::Label => {
                let l = handles.label?;
                Mode::Label {
                    offset: Point::new(l.x - at.x, l.y - at.y),
                }
            }
            Grab::Bend(0) => Mode::Terminal { source: true },
            Grab::Bend(i) if i == last => Mode::Terminal { source: false },
            Grab::Bend(i) => match handles.kind {
                Handler::Segment => Mode::Segment(i),
                _ => Mode::Bend(i),
            },
            Grab::Virtual(i) => Mode::Virtual(i),
        };
        Some(Self {
            edge: edge.to_owned(),
            mode,
            started: false,
            start: at,
            preview: e.clone(),
            original: e,
            handles: Some(handles),
            focus: None,
            target: None,
            current: at,
            end: None,
            points: None,
            label: None,
            is_new: false,
        })
    }

    pub fn is_new(&self) -> bool {
        self.is_new
    }

    fn origin(&self, m: &Model, d: &Draft) -> Point {
        parent_origin(m, d, self.original.parent.as_deref())
    }

    /// `mxEdgeHandler.convertPoint` without the grid: rounded, relative to the
    /// edge's parent.
    fn convert(&self, origin: Point, p: Point) -> Point {
        Point::new(js_round(p.x) - origin.x, js_round(p.y) - origin.y)
    }

    /// `mxEdgeHandler.getPointForEvent`: the pointer rounded to hundredths,
    /// snapped to the terminals and fixed route points, then to the grid.
    fn point_for(
        &self,
        m: &Model,
        d: &Draft,
        raw: Point,
        mods: Mods,
        grid: bool,
        vp: &Viewport,
    ) -> Point {
        let round = |v: f64| js_round(v * 100.0) / 100.0;
        let mut p = Point::new(round(raw.x), round(raw.y));
        let (mut ox, mut oy) = (false, false);
        if !mods.alt {
            let tt = SNAP_TO_TERMINAL / vp.zoom;
            let mut snap_to = |q: Point| {
                if (p.x - q.x).abs() < tt {
                    p.x = q.x;
                    ox = true;
                }
                if (p.y - q.y).abs() < tt {
                    p.y = q.y;
                    oy = true;
                }
            };
            let e = &self.original;
            for t in [&e.source, &e.target].into_iter().flatten() {
                if let Some(t) = connect::terminal(m, d, t) {
                    snap_to(connect::routing_center(&t));
                }
            }
            if let Some(h) = &self.handles {
                let n = h.route.len();
                for (i, q) in h.route.iter().enumerate() {
                    let floating_source = i == 0 && e.source.is_some() && !has_fixed(e, true);
                    let floating_target = i == n - 1 && e.target.is_some() && !has_fixed(e, false);
                    if !floating_source && !floating_target {
                        snap_to(*q);
                    }
                }
            }
        }
        let terminal = matches!(self.mode, Mode::Terminal { .. });
        let grid_ignore = terminal && mods.alt && !mods.shift && mods.ctrl;
        if grid && (!mods.alt || grid_ignore) {
            if !ox || grid_ignore {
                p.x = snap(p.x, GRID);
            }
            if !oy || grid_ignore {
                p.y = snap(p.y, GRID);
            }
        }
        p
    }

    /// Finds what a dragged end at the raw pointer `raw` (grid point `pt`)
    /// connects to: a connection point, the outline, a whole shape or nothing.
    fn find_end(
        &mut self,
        probe: &Probe,
        raw: Point,
        pt: Point,
        mods: Mods,
    ) -> (Option<End_>, Point) {
        let ignore_terminal = mods.alt && mods.shift;
        let grid_ignore =
            matches!(self.mode, Mode::Terminal { .. }) && mods.alt && !mods.shift && mods.ctrl;
        if ignore_terminal || grid_ignore {
            self.focus = None;
            return (None, pt);
        }
        // Alt without Shift turns the connection points off.
        self.focus = if mods.alt {
            None
        } else {
            update_focus(probe, self.focus.take(), raw, &|_| false)
        };
        if let Some(f) = &self.focus {
            if let Some((c, p)) = f.constraint() {
                return (Some(End_::Shape(f.id.clone(), Some(c))), p);
            }
        }
        let Some(id) = probe.shape_at(raw) else {
            return (None, pt);
        };
        let Some(t) = probe.terminal(&id) else {
            return (None, pt);
        };
        let near_outline = connect::outline_distance(&t, raw) * probe.vp.zoom <= OUTLINE_REACH;
        let inside = t.bounds.contains(raw);
        let outline =
            (mods.shift && !mods.alt) || (mods.alt && !mods.shift && inside) || near_outline;
        if outline {
            let p = if near_outline { raw } else { pt };
            let c = connect::outline_constraint(&t, p);
            return (Some(End_::Shape(id, Some(c))), p);
        }
        (Some(End_::Shape(id, None)), pt)
    }

    /// The drag continues at the raw page point `raw`.
    pub fn drag(&mut self, probe: &Probe, raw: Point, mods: Mods, grid: bool) {
        let (m, d, vp) = (probe.m, probe.d, probe.vp);
        let tol = TOLERANCE / vp.zoom;
        if !self.started {
            let moved = match self.mode {
                Mode::Connect { first, .. } => {
                    (raw.x - first.x).abs() > tol || (raw.y - first.y).abs() > tol
                }
                _ => raw != self.start,
            };
            if !moved {
                return;
            }
            self.started = true;
        }
        let origin = self.origin(m, d);
        let mut preview = self.original.clone();
        match self.mode.clone() {
            Mode::Connect {
                source,
                constraint,
                first,
                ..
            } => {
                let mut pt = if grid && !mods.alt {
                    Point::new(snap(raw.x, GRID), snap(raw.y, GRID))
                } else {
                    raw
                };
                let src = connect::terminal(m, d, &source);
                // snapToPreview
                if !mods.alt {
                    if let Some(t) = &src {
                        let half = GRID / 2.0;
                        let anchor = if constraint.is_some() {
                            first
                        } else {
                            t.bounds.center()
                        };
                        if (anchor.x - raw.x).abs() < half {
                            pt.x = anchor.x;
                        }
                        if (anchor.y - raw.y).abs() < half {
                            pt.y = anchor.y;
                        }
                    }
                }
                let (end, mut p) = self.find_end(probe, raw, pt, mods);
                if end.is_none() && mods.shift && !(mods.alt && mods.shift) {
                    if let Some(t) = &src {
                        let c = t.bounds.center();
                        if (c.x - p.x).abs() < (c.y - p.y).abs() {
                            p.x = c.x;
                        } else {
                            p.y = c.y;
                        }
                    }
                }
                self.current = p;
                let end = end.unwrap_or(End_::Loose(Point::new(p.x - origin.x, p.y - origin.y)));
                self.end = Some(end);
            }
            Mode::Terminal { .. } => {
                let pt = self.point_for(m, d, raw, mods, grid, vp);
                let (end, p) = self.find_end(probe, raw, pt, mods);
                self.current = p;
                let round = |v: f64| js_round(v * 100.0) / 100.0;
                self.end = Some(end.unwrap_or(End_::Loose(Point::new(
                    round(p.x) - origin.x,
                    round(p.y) - origin.y,
                ))));
            }
            Mode::Label { offset } => {
                let p = self.point_for(
                    m,
                    d,
                    Point::new(raw.x + offset.x, raw.y + offset.y),
                    mods,
                    grid,
                    vp,
                );
                self.current = p;
                self.label = Some(p);
            }
            Mode::Bend(i) => {
                let pt = self.point_for(m, d, raw, mods, grid, vp);
                self.current = pt;
                self.points = Some(self.plain_points(probe, Some(i), None, pt, mods));
            }
            Mode::Virtual(i) => {
                let pt = self.point_for(m, d, raw, mods, grid, vp);
                self.current = pt;
                self.points = Some(self.plain_points(probe, None, Some(i), pt, mods));
            }
            Mode::Segment(i) => {
                let pt = self.point_for(m, d, raw, mods, grid, vp);
                self.current = pt;
                self.points = Some(self.segment_points(probe, i, pt));
            }
        }
        self.target = match &self.end {
            Some(End_::Shape(id, _)) => Some(id.clone()),
            _ => None,
        };
        self.apply_to(&mut preview, origin);
        self.preview = preview;
    }

    /// The edge with the drag's result applied.
    fn apply_to(&self, e: &mut Element, _origin: Point) {
        let source_end = match self.mode {
            Mode::Connect { .. } => Some(false),
            Mode::Terminal { source } => Some(source),
            _ => None,
        };
        if let (Some(source), Some(end)) = (source_end, &self.end) {
            let geo = e.geometry.get_or_insert_with(|| Geometry {
                relative: true,
                ..Geometry::default()
            });
            match end {
                End_::Shape(id, c) => {
                    apply_keys(e, &constraint_keys(c.as_ref(), source));
                    if source {
                        e.source = Some(id.clone());
                    } else {
                        e.target = Some(id.clone());
                    }
                }
                End_::Loose(p) => {
                    if source {
                        geo.source_point = Some(*p);
                    } else {
                        geo.target_point = Some(*p);
                    }
                    apply_keys(e, &constraint_keys(None, source));
                    if source {
                        e.source = None;
                    } else {
                        e.target = None;
                    }
                }
            }
        }
        if let Some(points) = &self.points {
            e.geometry.get_or_insert_with(Geometry::default).points = points.clone();
        }
        if let (Some(l), Some(h)) = (self.label, &self.handles) {
            if let Some(geo) = e.geometry.as_mut() {
                move_label(geo, &h.route, l);
            }
        }
    }

    /// `mxEdgeHandler.getPreviewPoints` for a waypoint (`bend`) or a new one
    /// (`virtual`).
    fn plain_points(
        &self,
        probe: &Probe,
        bend: Option<usize>,
        virtual_: Option<usize>,
        pt: Point,
        mods: Mods,
    ) -> Vec<Point> {
        let (m, d, vp) = (probe.m, probe.d, probe.vp);
        let Some(h) = &self.handles else {
            return Vec::new();
        };
        let origin = self.origin(m, d);
        let e = &self.original;
        let point = self.convert(origin, pt);
        let mut points = e
            .geometry
            .as_ref()
            .map(|g| g.points.clone())
            .unwrap_or_default();
        if points.is_empty() {
            return vec![point];
        }
        if let Some(i) = virtual_ {
            points.insert(i.min(points.len()), point);
        }
        let screen_pt = screen(vp, pt);
        // Dropped on another handle: the waypoint goes.
        let index = bend.unwrap_or(usize::MAX);
        for (j, (c, size)) in h.bends.iter().enumerate() {
            if Some(j) == bend {
                continue;
            }
            if handle_box(vp, *c, *size).contains(screen_pt) {
                match (virtual_, bend) {
                    (Some(i), _) => {
                        points.remove(i.min(points.len() - 1));
                    }
                    (None, Some(b)) if b >= 1 && b - 1 < points.len() => {
                        points.remove(b - 1);
                    }
                    _ => {}
                }
                return points;
            }
        }
        // Straightening a segment removes the waypoint (not with Alt).
        if let Some(b) = bend {
            if !mods.alt && b >= 1 && b - 1 < points.len() {
                let mut abs = h.route.clone();
                if b < abs.len() {
                    abs[b] = pt;
                }
                let n = abs.len();
                if let Some(s) = e.source.as_deref().and_then(|s| connect::terminal(m, d, s)) {
                    if !has_fixed(e, true) {
                        abs[0] = connect::routing_center(&s);
                    }
                }
                if let Some(t) = e.target.as_deref().and_then(|t| connect::terminal(m, d, t)) {
                    if !has_fixed(e, false) {
                        abs[n - 1] = connect::routing_center(&t);
                    }
                }
                let tol = (TOLERANCE / vp.zoom).powi(2);
                if index > 0
                    && index < n - 1
                    && connect::pt_seg_dist_sq(abs[index - 1], abs[index + 1], pt) < tol
                {
                    points.remove(b - 1);
                    return points;
                }
            }
            if b >= 1 && b - 1 < points.len() {
                points[b - 1] = point;
            }
        }
        points
    }

    /// `mxEdgeSegmentHandler.getPreviewPoints` and `updatePreviewState`: the
    /// waypoints after moving segment handle `index` to `point`.
    fn segment_points(&self, probe: &Probe, index: usize, point: Point) -> Vec<Point> {
        let (m, d, vp) = (probe.m, probe.d, probe.vp);
        let Some(h) = &self.handles else {
            return Vec::new();
        };
        let origin = self.origin(m, d);
        let e = &self.original;
        let pts = segment_points(&h.route, vp.zoom);
        let pointc = Point::new(point.x - origin.x, point.y - origin.y);
        let conv = |p: Point| self.convert(origin, p);
        let mut moved: Vec<Point> = pts.iter().map(|p| conv(*p)).collect();
        for i in 1..moved.len() {
            if i == index {
                if (moved[i - 1].x - moved[i].x).abs() < 1.0 {
                    moved[i - 1].x = pointc.x;
                    moved[i].x = pointc.x;
                }
                if (moved[i - 1].y - moved[i].y).abs() < 1.0 {
                    moved[i - 1].y = pointc.y;
                    moved[i].y = pointc.y;
                }
            }
        }
        let mut result: Vec<Point> = moved[1..moved.len() - 1].to_vec();
        if result.len() == 1 {
            let abs = Point::new(result[0].x + origin.x, result[0].y + origin.y);
            let inside = |t: &Option<String>| {
                t.as_deref()
                    .and_then(|t| connect::terminal(m, d, t))
                    .is_some_and(|t| t.bounds.contains(abs))
            };
            if inside(&e.source) || inside(&e.target) {
                result = vec![pointc, pointc];
            }
        }
        // Route the edge with those points and keep its corners.
        let mut tmp = self.original.clone();
        tmp.geometry.get_or_insert_with(Geometry::default).points = result.clone();
        let mut dd = d.clone();
        dd.set_element(tmp);
        let Some(routed) = route(m, &dd, &self.edge) else {
            return result;
        };
        let mut result: Vec<Point> = Vec::new();
        for w in routed.windows(3) {
            let (p0, p1, p2) = (w[0], w[1], w[2]);
            if (js_round(p0.x - p1.x) != 0.0 || js_round(p1.x - p2.x) != 0.0)
                && (js_round(p0.y - p1.y) != 0.0 || js_round(p1.y - p2.y) != 0.0)
            {
                result.push(conv(p1));
            }
        }
        let rpts = &h.route;
        let (first, last) = (routed[0], routed[routed.len() - 1]);
        if result.is_empty()
            && (js_round(first.x - last.x) == 0.0 || js_round(first.y - last.y) == 0.0)
        {
            result = vec![pointc, pointc];
        } else if routed.len() == 5
            && result.len() == 2
            && e.source.is_some()
            && e.target.is_some()
            && js_round(rpts[0].x - rpts[rpts.len() - 1].x) == 0.0
        {
            let y_of = |id: &Option<String>, source: bool| -> Option<f64> {
                let t = connect::terminal(m, d, id.as_deref()?)?;
                let y = match end_constraint(e, source) {
                    Some(c) => conv(connect::connection_point(&t, c, true)).y,
                    None => connect::routing_center(&t).y - origin.y,
                };
                Some(y)
            };
            if let (Some(y0), Some(ye)) = (y_of(&e.source, true), y_of(&e.target, false)) {
                result = vec![Point::new(pointc.x, y0), Point::new(pointc.x, ye)];
            }
        }
        // Waypoints that route the edge as it routes without them go.
        if !result.is_empty() {
            let mut with = self.original.clone();
            with.geometry.get_or_insert_with(Geometry::default).points = result.clone();
            let mut without = self.original.clone();
            without
                .geometry
                .get_or_insert_with(Geometry::default)
                .points = Vec::new();
            let mut d1 = d.clone();
            d1.set_element(with);
            let mut d2 = d.clone();
            d2.set_element(without);
            if let (Some(a), Some(b)) = (route(m, &d1, &self.edge), route(m, &d2, &self.edge)) {
                let (a, b) = (route_points(&a, origin), route_points(&b, origin));
                if a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| same_point(*p, *q)) {
                    result.clear();
                }
            }
        }
        result
    }

    /// The operations the drag makes, and what to select afterwards.
    pub fn finish(&self, m: &Model, d: &Draft, page: &str) -> (Vec<Op>, Option<Vec<String>>) {
        if !self.started {
            return (Vec::new(), None);
        }
        let mut ops = Vec::new();
        let e = &self.original;
        match &self.mode {
            Mode::Connect {
                source,
                constraint,
                parent_hint,
                ..
            } => {
                let target = match &self.end {
                    Some(End_::Shape(id, c)) => Some((id.clone(), *c)),
                    _ => None,
                };
                if let Some((t, c)) = &target {
                    if t == source && c == constraint {
                        return (Vec::new(), None);
                    }
                }
                let layer = m.page.layers().first().map(|l| l.id.clone());
                let ref_parent = match &target {
                    Some((t, _)) => common_ancestor(m, source, t),
                    None => parent_hint.clone(),
                };
                let root = m.page.root.clone();
                let parent = ref_parent
                    .filter(|p| {
                        m.get(p).is_some_and(|e| e.kind != ElementKind::Edge)
                            && Some(p) != root.as_ref()
                    })
                    .or(layer);
                let Some(parent) = parent else {
                    return (Vec::new(), None);
                };
                let mut style = NEW_EDGE_STYLE.to_owned();
                let mut add = |keys: Vec<(String, Option<String>)>| {
                    for (k, v) in keys {
                        if let Some(v) = v {
                            style.push_str(&format!("{k}={v};"));
                        }
                    }
                };
                add(constraint_keys(constraint.as_ref(), true));
                if let Some((_, c)) = &target {
                    add(constraint_keys(c.as_ref(), false));
                }
                style.push_str(NEW_CELL_STYLE);
                let mut geo = Geometry {
                    relative: true,
                    ..Geometry::default()
                };
                if let Some(End_::Loose(p)) = &self.end {
                    geo.target_point = Some(*p);
                }
                let insert_before = target
                    .as_ref()
                    .is_none_or(|(t, c)| t != source && c.is_none_or(|c| c.perimeter))
                    && m.get(source).and_then(|s| s.parent.as_deref()) == Some(parent.as_str());
                let place = if insert_before {
                    Place::Below(source.clone())
                } else {
                    Place::Top
                };
                let mut init = ElementInit::edge(
                    &style,
                    Some(source),
                    target.as_ref().map(|(t, _)| t.as_str()),
                );
                init.geometry = Some(geo);
                ops.push(Op::CreateElement {
                    page: page.to_owned(),
                    id: Some(self.edge.clone()),
                    parent,
                    place,
                    init: Box::new(init),
                });
                return (ops, Some(vec![self.edge.clone()]));
            }
            Mode::Terminal { source } => {
                let end = if *source { End::Source } else { End::Target };
                match &self.end {
                    Some(End_::Shape(id, c)) => {
                        if self
                            .handles
                            .as_ref()
                            .is_some_and(|h| h.kind == Handler::Segment)
                            && e.geometry.as_ref().is_some_and(|g| !g.points.is_empty())
                        {
                            // mxEdgeSegmentHandler.connect keeps the corners of
                            // the route as it is shown.
                            let mut dd = d.clone();
                            dd.set_element(self.preview.clone());
                            if let Some(r) = route(m, &dd, &self.edge) {
                                let origin = self.origin(m, d);
                                let mut pts = Vec::new();
                                for w in r.windows(3) {
                                    let (p0, p1, p2) = (w[0], w[1], w[2]);
                                    if (js_round(p0.x - p1.x) != 0.0
                                        || js_round(p1.x - p2.x) != 0.0)
                                        && (js_round(p0.y - p1.y) != 0.0
                                            || js_round(p1.y - p2.y) != 0.0)
                                    {
                                        pts.push(self.convert(origin, p1));
                                    }
                                }
                                ops.push(Op::SetWaypoints {
                                    page: page.to_owned(),
                                    edge: self.edge.clone(),
                                    points: pts,
                                });
                            }
                        }
                        ops.extend(style_ops(
                            e,
                            page,
                            &self.edge,
                            &constraint_keys(c.as_ref(), *source),
                        ));
                        ops.push(Op::SetTerminal {
                            page: page.to_owned(),
                            edge: self.edge.clone(),
                            end,
                            terminal: Some(id.clone()),
                            point: None,
                        });
                    }
                    Some(End_::Loose(p)) => {
                        ops.push(Op::SetTerminal {
                            page: page.to_owned(),
                            edge: self.edge.clone(),
                            end,
                            terminal: None,
                            point: Some(*p),
                        });
                        ops.extend(style_ops(
                            e,
                            page,
                            &self.edge,
                            &constraint_keys(None, *source),
                        ));
                    }
                    None => {}
                }
            }
            Mode::Label { .. } => {
                if let (Some(l), Some(h)) = (self.label, &self.handles) {
                    let mut geo = e.geometry.clone().unwrap_or_default();
                    move_label(&mut geo, &h.route, l);
                    ops.push(Op::Move {
                        page: page.to_owned(),
                        id: self.edge.clone(),
                        to: Point::new(geo.x, geo.y),
                    });
                    ops.push(Op::SetOffset {
                        page: page.to_owned(),
                        id: self.edge.clone(),
                        offset: geo.offset,
                    });
                }
                return (ops, None);
            }
            Mode::Bend(_) | Mode::Virtual(_) | Mode::Segment(_) => {
                if let Some(points) = &self.points {
                    let had = e.geometry.as_ref().map_or(0, |g| g.points.len());
                    if !(points.is_empty() && had == 0) {
                        ops.push(Op::SetWaypoints {
                            page: page.to_owned(),
                            edge: self.edge.clone(),
                            points: points.clone(),
                        });
                    }
                }
            }
        }
        if !ops.is_empty() {
            ops.extend(self.kept_labels(m, d, page));
        }
        (ops, None)
    }

    /// `Graph.keepEdgeLabelPositions`: labels of the edge (and its relative
    /// children) whose point stays on the new route keep where they are shown.
    fn kept_labels(&self, m: &Model, d: &Draft, page: &str) -> Vec<Op> {
        let Some(h) = &self.handles else {
            return Vec::new();
        };
        let old = &h.route;
        let mut dd = d.clone();
        dd.set_element(self.preview.clone());
        let Some(new) = route(m, &dd, &self.edge) else {
            return Vec::new();
        };
        if new.len() < 2 {
            return Vec::new();
        }
        let mut cells = vec![self.original.clone()];
        for child in m.index.children(&self.edge) {
            if let Some(c) = m.get(child) {
                if c.kind == ElementKind::Shape && c.geometry.as_ref().is_some_and(|g| g.relative) {
                    cells.push(c.clone());
                }
            }
        }
        let mut ops = Vec::new();
        for cell in cells {
            let Some(geo) = cell.geometry.clone().filter(|g| g.relative) else {
                continue;
            };
            if !(geo.x != 0.0 || new.len() > 2) {
                continue;
            }
            let anchor = connect::label_point(old, geo.x, 0.0, Point::ZERO);
            let pt = connect::label_point(old, geo.x, geo.y, geo.offset.unwrap_or(Point::ZERO));
            let dist = new
                .windows(2)
                .map(|w| connect::pt_seg_dist_sq(w[0], w[1], anchor))
                .fold(f64::INFINITY, f64::min);
            if dist > 1.0 {
                continue;
            }
            let rel = connect::relative_point(&new, anchor);
            let x = js_round(rel.x * 10000.0) / 10000.0;
            if x == geo.x {
                continue;
            }
            let check = connect::label_point(&new, x, geo.y, geo.offset.unwrap_or(Point::ZERO));
            if (check.x - pt.x).abs() <= 1.0 && (check.y - pt.y).abs() <= 1.0 {
                ops.push(Op::Move {
                    page: page.to_owned(),
                    id: cell.id.clone(),
                    to: Point::new(x, geo.y),
                });
            }
        }
        ops
    }

    /// What a press on a terminal handle without moving selects: the terminal.
    pub fn clicked_terminal(&self) -> Option<String> {
        match self.mode {
            Mode::Terminal { source } if !self.started => {
                if source {
                    self.original.source.clone()
                } else {
                    self.original.target.clone()
                }
            }
            _ => None,
        }
    }
}

/// `mxEdgeHandler.moveLabel` for a label dragged to `p`.
fn move_label(geo: &mut Geometry, route: &[Point], p: Point) {
    if geo.relative {
        let rel = connect::relative_point(route, p);
        geo.x = js_round(rel.x * 10000.0) / 10000.0;
        geo.y = js_round(rel.y);
        let at = connect::label_point(route, geo.x, geo.y, Point::ZERO);
        geo.offset = Some(Point::new(js_round(p.x - at.x), js_round(p.y - at.y)));
    } else {
        let (p0, pe) = (route[0], route[route.len() - 1]);
        let (cx, cy) = (p0.x + (pe.x - p0.x) / 2.0, p0.y + (pe.y - p0.y) / 2.0);
        geo.offset = Some(Point::new(js_round(p.x - cx), js_round(p.y - cy)));
        geo.x = 0.0;
        geo.y = 0.0;
    }
}

fn style_ops(e: &Element, page: &str, id: &str, keys: &[(String, Option<String>)]) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut style = e.style.clone();
    for (k, v) in keys {
        let current = style.get(k).map(str::to_owned);
        match v {
            Some(v) if current.as_deref() != Some(v.as_str()) => {
                style.set(k, v);
                ops.push(Op::SetStyle {
                    page: page.to_owned(),
                    id: id.to_owned(),
                    key: k.clone(),
                    value: StyleValue::Value(v.clone()),
                });
            }
            None if current.is_some() => {
                style.remove(k);
                ops.push(Op::SetStyle {
                    page: page.to_owned(),
                    id: id.to_owned(),
                    key: k.clone(),
                    value: StyleValue::Unset,
                });
            }
            _ => {}
        }
    }
    ops
}

/// `mxEdgeSegmentHandler.isSameRoutePoint`.
fn same_point(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0
}

/// `mxEdgeSegmentHandler.getRoutePoints`: the route without repeated points and
/// points in the middle of straight runs.
fn route_points(pts: &[Point], origin: Point) -> Vec<Point> {
    let is_segment_point = |p0: Point, pt: Point, p1: Point| {
        ((p0.x - pt.x).abs() < 1.0
            && (pt.x - p1.x).abs() < 1.0
            && (pt.y - p0.y) * (p1.y - pt.y) >= 0.0)
            || ((p0.y - pt.y).abs() < 1.0
                && (pt.y - p1.y).abs() < 1.0
                && (pt.x - p0.x) * (p1.x - pt.x) >= 0.0)
    };
    let mut result: Vec<Point> = Vec::new();
    for p in pts {
        let pt = Point::new(js_round(p.x) - origin.x, js_round(p.y) - origin.y);
        if result.last().is_none_or(|l| !same_point(*l, pt)) {
            while result.len() > 1
                && is_segment_point(result[result.len() - 2], result[result.len() - 1], pt)
            {
                result.pop();
            }
            result.push(pt);
        }
    }
    result
}
