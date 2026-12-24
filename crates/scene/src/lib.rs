// Export bounds, cell bounding boxes, the half-pixel screen offset and the edge
// style options read from cell styles follow jgraph/drawio js/export.js,
// mxgraph/src/shape/mxShape.js, mxConnector.js and mxgraph/src/view/mxGraphView.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: reimplemented in Rust for Diagrove.

//! Turns a page of the document model into a display list
//! (docs/specs/02-architecture.md, "Render pipeline").
//!
//! The display list is plain data: paths with fills and strokes, in paint order.
//! Building it is deterministic. Anything the builder cannot draw faithfully yet is
//! recorded as a [`Note`] so parity reports can separate "wrong" from "not built yet".

mod label;
mod paint;
mod placeholders;

pub use paint::{Gradient, GradientKind, LineCap, LineJoin, Shadow};

use paint::Paint;

use std::collections::HashMap;

use diagrove_geom::{Affine, Path, Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_routing::{
    edge_style, marker, polyline, port_constraint_mask, route, Direction, Edge, EdgeStyle, End,
    FixedPoint, Perimeter, Terminal,
};
use diagrove_shapes::ShapeKind;
use diagrove_style::{Color, Style};
use diagrove_text::Fonts;

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f64,
    /// Dash lengths in user units; empty for a solid line.
    pub dash: Vec<f64>,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f64,
    /// How much longer the reference rasteriser measures this stroke's width than
    /// it is, because the shape is drawn under a rotation: 1 for an unturned shape
    /// and for edges, up to about 1.12 (see [`hairline_factor`]). It decides
    /// whether a stroke of about a pixel is drawn as a hairline.
    pub hairline_factor: f64,
}

impl Default for Stroke {
    /// A solid black line one unit wide with draw.io's defaults: butt caps, miter
    /// joins, miter limit 10.
    fn default() -> Self {
        Self {
            color: Color::BLACK,
            width: 1.0,
            dash: Vec::new(),
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            hairline_factor: 1.0,
        }
    }
}

/// One paint operation. Build with `..Item::default()` so that new paint
/// attributes do not break the caller.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub path: Path,
    pub fill: Option<Color>,
    pub stroke: Option<Stroke>,
    /// ID of the element this item belongs to.
    pub element: String,
    /// A gradient that replaces the plain `fill`.
    pub gradient: Option<Gradient>,
    /// The outline a stroke wider than a hairline follows, when it is not `path`
    /// (`diagrove_geom::Path::stroke_outline`). Backends that do not rasterise
    /// may ignore it.
    pub stroke_path: Option<Path>,
    /// The drop shadow this item casts together with its neighbours.
    pub shadow: Option<Shadow>,
}

/// draw.io's bounding box of one painted cell part (its shape or its label), in page
/// coordinates, with the half-pixel offset its stroke is drawn with at scale 1
/// (`mxImageExport.getSvgShapeOffset`; 0 for labels and unstroked shapes). Export
/// uses these to crop to a selection and to size the image as draw.io's export
/// dialogs do.
#[derive(Clone, Debug, PartialEq)]
pub struct CellBounds {
    pub element: String,
    pub rect: Rect,
    pub offset: f64,
}

/// Something the builder could not render faithfully.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub element: String,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Area to export, in page coordinates. Empty pages have a zero-size rectangle.
    pub bounds: Rect,
    pub items: Vec<Item>,
    pub notes: Vec<Note>,
    /// Indices into `items` of the items that are label glyphs, in paint order.
    /// Measurement uses this to score text apart from shapes (docs/specs/12-evals.md).
    pub label_items: Vec<usize>,
    /// draw.io's graph bounds (`getGraphBounds`): the union of `cells`. `None` for
    /// a page with nothing drawn. `bounds` is derived from it.
    pub graph_bounds: Option<Rect>,
    /// Bounding boxes of the painted cells, in paint order; a cell can appear twice
    /// (shape and label).
    pub cells: Vec<CellBounds>,
}

impl Scene {
    /// A scene with the same bounds holding only the label glyphs.
    pub fn labels_only(&self) -> Scene {
        Scene {
            bounds: self.bounds,
            items: self
                .label_items
                .iter()
                .filter_map(|&i| self.items.get(i).cloned())
                .collect(),
            notes: Vec::new(),
            label_items: Vec::new(),
            graph_bounds: self.graph_bounds,
            cells: self.cells.clone(),
        }
    }
}

/// Builds the display list for `page`.
pub fn build(page: &Page, fonts: &Fonts) -> Scene {
    let mut builder = Builder {
        page,
        fonts: Some(fonts),
        scene: Scene::default(),
        children: HashMap::new(),
        graph_bounds: None,
    };
    for element in page.elements() {
        if let Some(parent) = element.parent.as_deref() {
            builder.children.entry(parent).or_default().push(element);
        }
    }
    if let Some(root) = page.root.as_deref().and_then(|id| page.get(id)) {
        builder.visit(root, 0);
    }
    builder.scene.bounds = export_bounds(builder.graph_bounds);
    builder.scene.graph_bounds = builder.graph_bounds;
    builder.scene
}

/// The route of an edge as draw.io's view computes it (`mxCellState.absolutePoints`):
/// page coordinates, from the point where it leaves its source (on the outline for a
/// shape) to the point where it meets its target, through its waypoints. `None` when
/// the edge is not drawn: it is hidden, or an end is neither connected nor placed.
pub fn edge_route(page: &Page, id: &str) -> Option<Vec<Point>> {
    let element = page.get(id).filter(|e| e.kind == ElementKind::Edge)?;
    if !page.is_effectively_visible(element) {
        return None;
    }
    let mut builder = Builder {
        page,
        fonts: None,
        scene: Scene::default(),
        children: HashMap::new(),
        graph_bounds: None,
    };
    builder.route_of(element)
}

/// The exported area for a page whose cells have the bounding box `graph_bounds`.
///
/// Follows draw.io's export page (js/export.js): the diagram is translated by the
/// floored origin of its bounds so that strokes stay crisp, the drawing itself sits
/// and the size is the ceiled bounds plus one pixel of room.
fn export_bounds(graph_bounds: Option<Rect>) -> Rect {
    let Some(b) = graph_bounds else {
        return Rect::default();
    };
    let (x0, y0) = (b.x.floor(), b.y.floor());
    let width = (b.width.ceil() + 1.0 + (b.x - x0)).ceil();
    let height = (b.height.ceil() + 1.0 + (b.y - y0)).ceil();
    Rect::new(x0, y0, width, height)
}

/// draw.io shifts a shape by half a pixel when its stroke width rounds to an odd
/// number, so that such strokes cover whole pixels (mxShape.getSvgScreenOffset).
/// Text is never shifted.
fn screen_offset(stroke_width: f64) -> f64 {
    if (stroke_width.round().max(1.0) as i64) % 2 == 1 {
        0.5
    } else {
        0.0
    }
}

struct Builder<'a> {
    page: &'a Page,
    /// `None` when only geometry is wanted (see `edge_route`): labels are skipped.
    fonts: Option<&'a Fonts>,
    scene: Scene,
    children: HashMap<&'a str, Vec<&'a Element>>,
    graph_bounds: Option<Rect>,
}

impl<'a> Builder<'a> {
    fn note(&mut self, element: &Element, message: impl Into<String>) {
        self.scene.notes.push(Note {
            element: element.id.clone(),
            message: message.into(),
        });
    }

    fn grow_bounds(&mut self, element: &Element, rect: Rect, offset: f64) {
        self.graph_bounds = Some(self.graph_bounds.map_or(rect, |b| b.union(&rect)));
        self.scene.cells.push(CellBounds {
            element: element.id.clone(),
            rect,
            offset,
        });
    }

    fn visit(&mut self, element: &'a Element, depth: usize) {
        // Cycles in parent links cannot occur through `children`, but a hostile file
        // could still nest absurdly deep.
        if depth > 256 || !element.visible {
            return;
        }
        match element.kind {
            ElementKind::Shape => self.shape(element),
            ElementKind::Edge => self.edge(element),
            ElementKind::Structural => {}
        }
        if element.collapsed {
            return;
        }
        let kids = self
            .children
            .get(element.id.as_str())
            .cloned()
            .unwrap_or_default();
        for child in kids {
            self.visit(child, depth + 1);
        }
    }

    /// Absolute, unrotated bounds of a shape element.
    fn absolute_rect(&self, element: &Element) -> Option<Rect> {
        self.absolute_rect_depth(element, 0)
    }

    fn absolute_rect_depth(&self, element: &Element, depth: usize) -> Option<Rect> {
        let g = element.geometry.as_ref()?;
        if depth > 256 {
            return None;
        }
        let parent = element.parent.as_deref().and_then(|id| self.page.get(id));
        let parent_rect = match parent {
            Some(p) if p.kind == ElementKind::Shape => self.absolute_rect_depth(p, depth + 1),
            _ => None,
        };
        let origin = parent_rect.map_or(Point::ZERO, |r| r.origin());
        let offset = g.offset.unwrap_or(Point::ZERO);
        let (x, y) = match (g.relative, parent_rect) {
            (true, Some(pr)) => (g.x * pr.width + offset.x, g.y * pr.height + offset.y),
            _ => (g.x, g.y),
        };
        Some(Rect::new(origin.x + x, origin.y + y, g.width, g.height))
    }

    /// Offset applied to an edge's own points: the origin of its nearest shape ancestor.
    fn edge_origin(&self, element: &Element) -> Point {
        element
            .parent
            .as_deref()
            .and_then(|id| self.page.get(id))
            .filter(|p| p.kind == ElementKind::Shape)
            .and_then(|p| self.absolute_rect(p))
            .map_or(Point::ZERO, |r| r.origin())
    }

    fn paint(
        &mut self,
        element: &Element,
        default_fill: Option<Color>,
        default_stroke: Option<Color>,
    ) -> Paint {
        let style = &element.style;
        let sketch = style.get("sketch").is_some_and(|v| v != "0" && v != "none");
        if sketch {
            self.note(element, "sketch style is not rendered yet");
        }
        Paint::resolve(style, default_fill, default_stroke)
    }

    fn shape(&mut self, element: &'a Element) {
        let Some(rect) = self.absolute_rect(element) else {
            return;
        };
        let style = &element.style;

        // Children of edges (edge labels) are positioned along the edge path.
        let parent_is_edge = element
            .parent
            .as_deref()
            .and_then(|id| self.page.get(id))
            .is_some_and(|p| p.kind == ElementKind::Edge);
        if parent_is_edge {
            self.note(
                element,
                "label cell attached to an edge is not rendered yet",
            );
            return;
        }

        let kind = ShapeKind::from_style(style);
        let (default_fill, default_stroke) = match kind {
            ShapeKind::None => (None, None),
            _ => (Some(Color::WHITE), Some(Color::BLACK)),
        };
        let mut paint = self.paint(element, default_fill, default_stroke);

        if let ShapeKind::Unknown(name) = &kind {
            self.note(
                element,
                format!("shape {name:?} is not implemented; drew a placeholder"),
            );
            paint.fill = Some(Color::rgb(0xf5, 0xf5, 0xf5));
            paint.gradient = None;
            paint.glass = false;
            paint.stroke = Some(Stroke {
                color: Color::rgb(0x99, 0x99, 0x99),
                width: 1.0,
                dash: vec![4.0, 4.0],
                ..Stroke::default()
            });
        }
        if style.get("direction").is_some_and(|d| d != "east") {
            self.note(element, "shape direction is not applied yet");
        }

        let rotation = style.f64_or("rotation", 0.0);
        let center = rect.center();
        let mut transform = Affine::IDENTITY;
        let flip_h = style.flag("flipH", false);
        let flip_v = style.flag("flipV", false);
        if flip_h || flip_v {
            let (sx, sy) = (
                if flip_h { -1.0 } else { 1.0 },
                if flip_v { -1.0 } else { 1.0 },
            );
            transform = Affine::translate(-center.x, -center.y)
                .then(&Affine::scale(sx, sy))
                .then(&Affine::translate(center.x, center.y));
        }
        if rotation != 0.0 {
            transform = transform.then(&Affine::rotate_around(rotation, center));
        }
        let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
        let offset = screen_offset(sw);
        transform = transform.then(&Affine::translate(offset, offset));
        if let Some(stroke) = &mut paint.stroke {
            stroke.hairline_factor = paint::hairline_factor(rotation);
            // The reference draws these two as `rect` and `ellipse` elements, and
            // gives caps, joins and the miter limit to `path` elements only
            // (mxSvgCanvas2D.updateStroke).
            if matches!(kind, ShapeKind::Rectangle | ShapeKind::Ellipse) {
                let plain = Stroke::default();
                stroke.cap = plain.cap;
                stroke.join = plain.join;
                stroke.miter_limit = plain.miter_limit;
            }
        }
        let identity = transform == Affine::IDENTITY;

        for part in diagrove_shapes::build(&kind, rect, style) {
            let (fill, gradient) = if part.fill {
                paint.fill_of(&part.path, &transform)
            } else {
                (None, None)
            };
            let stroke = if part.stroke {
                paint.stroke.clone()
            } else {
                None
            };
            if fill.is_none() && stroke.is_none() {
                continue;
            }
            let stroke_path = stroke
                .as_ref()
                .and_then(|_| part.path.stroke_outline())
                .map(|outline| outline.transformed(&transform));
            let path = if identity {
                part.path
            } else {
                part.path.transformed(&transform)
            };
            self.scene.items.push(Item {
                path,
                fill,
                stroke,
                element: element.id.clone(),
                gradient,
                stroke_path,
                shadow: paint.shadow,
            });
        }
        // The highlight of `glass=1`, over a filled shape.
        if paint.glass && paint.fill.is_some() {
            let glass = diagrove_shapes::rounding::glass(&kind, rect, style);
            let fill = glass
                .as_ref()
                .and_then(|outline| paint.glass_fill(outline, &transform));
            if let (Some(outline), Some(gradient)) = (glass, fill) {
                self.scene.items.push(Item {
                    path: outline.transformed(&transform),
                    fill: Some(gradient.start),
                    stroke: None,
                    element: element.id.clone(),
                    gradient: Some(gradient),
                    shadow: paint.shadow,
                    ..Item::default()
                });
            }
        }

        // draw.io's bounding box of a cell: its bounds grown by half the stroke width
        // when it has a stroke, then rotated.
        let grow = if paint.stroke.is_some() {
            sw / 2.0
        } else {
            0.0
        };
        let stroke_offset = if paint.stroke.is_some() && sw > 0.0 {
            offset
        } else {
            0.0
        };
        let shadowed = paint
            .shadow_extent
            .map_or(rect, |extent| extent.augment(rect));
        self.grow_bounds(
            element,
            shadowed.grow(grow).rotated_bounds(rotation),
            stroke_offset,
        );

        let shown = self.displayed(element);
        if let Some(outcome) = label::vertex(self, &shown, rect) {
            self.push_label(element, outcome);
        }
    }

    /// The element as its label is shown: placeholders replaced (see
    /// [`placeholders`]); borrowed unchanged when there are none.
    fn displayed<'e>(&mut self, element: &'e Element) -> std::borrow::Cow<'e, Element> {
        if !placeholders::wanted(element) {
            return std::borrow::Cow::Borrowed(element);
        }
        let mut unresolved = Vec::new();
        let label = placeholders::replace(self.page, element, &mut unresolved).into_owned();
        for name in unresolved {
            self.note(
                element,
                format!("placeholder {name} depends on the clock; shown as written"),
            );
        }
        let mut shown = element.clone();
        shown.label = label;
        std::borrow::Cow::Owned(shown)
    }

    fn push_label(&mut self, element: &Element, outcome: label::Outcome) {
        self.grow_bounds(element, outcome.bounds, 0.0);
        for (path, color) in outcome.pieces {
            // Every label piece (glyphs, decorations, label background and border) is
            // registered so measurement scores labels apart from shapes.
            self.scene.label_items.push(self.scene.items.len());
            self.scene.items.push(Item {
                path,
                fill: Some(color),
                stroke: None,
                element: element.id.clone(),
                ..Item::default()
            });
        }
    }

    fn terminal(&mut self, edge: &Element, id: Option<&str>) -> Option<Terminal> {
        let target = self.page.get(id?)?;
        if target.kind != ElementKind::Shape {
            self.note(edge, "edge connected to another edge is not supported yet");
            return None;
        }
        let bounds = self.absolute_rect(target)?;
        let style = &target.style;
        let kind = ShapeKind::from_style(style);
        let perimeter_name = style
            .get("perimeter")
            .unwrap_or_else(|| kind.default_perimeter());
        let center_perimeter = perimeter_name == "centerPerimeter";
        let perimeter = if perimeter_name == "none" || center_perimeter {
            None
        } else {
            Some(Perimeter::from_style(perimeter_name).unwrap_or_else(|| {
                self.note(
                    edge,
                    format!(
                        "perimeter {perimeter_name:?} is not implemented; used the rectangle perimeter"
                    ),
                );
                Perimeter::Rectangle
            }))
        };

        Some(Terminal {
            bounds,
            rotation: style.f64_or("rotation", 0.0),
            perimeter,
            spacing: style.f64_or("perimeterSpacing", 0.0),
            flip_h: style.flag("flipH", false),
            flip_v: style.flag("flipV", false),
            direction: style.get("direction").and_then(Direction::from_style),
            anchor_point_direction: style.flag("anchorPointDirection", true),
            port_constraint: style.get("portConstraint").map(port_constraint_mask),
            port_constraint_rotation: style.flag("portConstraintRotation", false),
            routing_center: Point::new(
                style.f64_or("routingCenterX", 0.0),
                style.f64_or("routingCenterY", 0.0),
            ),
            relative_x: target.geometry.as_ref().filter(|g| g.relative).map(|g| g.x),
            center_perimeter,
        })
    }

    /// The routing-related part of an edge's style.
    fn edge_options(&self, element: &Element, is_loop: bool) -> Edge {
        let es = &element.style;
        // Style values are numbers where they parse as numbers, so `0` is false
        // and any other value is true.
        let truthy = |key: &str| {
            es.get(key).map(|v| match v.trim().parse::<f64>() {
                Ok(n) => n != 0.0,
                Err(_) => !v.is_empty(),
            })
        };
        let fixed =
            |kx: &str, ky: &str, kdx: &str, kdy: &str, kper: &str| match (es.f64(kx), es.f64(ky)) {
                (Some(x), Some(y)) => Some(FixedPoint {
                    x,
                    y,
                    dx: es.f64_or(kdx, 0.0),
                    dy: es.f64_or(kdy, 0.0),
                    on_perimeter: truthy(kper).unwrap_or(true),
                }),
                _ => None,
            };
        let jetty = |key: &str, arrow_key: &str, arrow_default: &str, size_key: &str| {
            edge_style::jetty_size(
                es.get(key).or(es.get("jettySize")),
                es.get(arrow_key).unwrap_or(arrow_default),
                es.f64_or(size_key, 6.0),
            )
        };
        let grid_size = self
            .page
            .passthrough
            .iter()
            .find(|(k, _)| k == "gridSize")
            .and_then(|(_, v)| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(10.0);

        Edge {
            style: if truthy("noEdgeStyle").unwrap_or(false) {
                None
            } else {
                es.get("edgeStyle").and_then(EdgeStyle::from_style)
            },
            loop_style: match es.get("loopStyle") {
                Some(name) => EdgeStyle::from_style(name),
                None => Some(EdgeStyle::Loop),
            },
            orthogonal: truthy("orthogonal"),
            orthogonal_loop: truthy("orthogonalLoop").unwrap_or(false),
            is_loop,
            exit: fixed("exitX", "exitY", "exitDx", "exitDy", "exitPerimeter"),
            entry: fixed("entryX", "entryY", "entryDx", "entryDy", "entryPerimeter"),
            perimeter_spacing: es.f64_or("perimeterSpacing", 0.0),
            source_perimeter_spacing: es.f64_or("sourcePerimeterSpacing", 0.0),
            target_perimeter_spacing: es.f64_or("targetPerimeterSpacing", 0.0),
            fixed_point_spacing: es.flag("fixedPointSpacing", false),
            source_jetty: jetty("sourceJettySize", "startArrow", "none", "startSize"),
            target_jetty: jetty("targetJettySize", "endArrow", "classic", "endSize"),
            source_port_constraint: es.get("sourcePortConstraint").map(port_constraint_mask),
            target_port_constraint: es.get("targetPortConstraint").map(port_constraint_mask),
            segment: es.f64("segment"),
            elbow_vertical: es.get("elbow") == Some("vertical"),
            loop_direction: es
                .get("direction")
                .and_then(Direction::from_style)
                .unwrap_or(Direction::West),
            inner_loop_waypoints: es.get("innerLoopWaypoints") == Some("1"),
            grid_size,
        }
    }

    /// The edge's route in page coordinates, unshortened by markers.
    fn route_of(&mut self, element: &Element) -> Option<Vec<Point>> {
        let origin = self.edge_origin(element);
        let geometry = element.geometry.clone().unwrap_or_default();
        let shift = |p: Point| p + origin;

        let source_terminal = self.terminal(element, element.source.as_deref());
        let target_terminal = self.terminal(element, element.target.as_deref());
        let is_loop = source_terminal.is_some()
            && target_terminal.is_some()
            && element.source == element.target;
        let source = match source_terminal {
            Some(t) => End::Terminal(t),
            None => End::Point(shift(geometry.source_point?)),
        };
        let target = match target_terminal {
            Some(t) => End::Terminal(t),
            None => End::Point(shift(geometry.target_point?)),
        };
        let waypoints: Vec<Point> = geometry.points.iter().map(|p| shift(*p)).collect();
        let options = self.edge_options(element, is_loop);
        Some(route(&options, &source, &target, &waypoints))
    }

    fn edge(&mut self, element: &'a Element) {
        let style = &element.style;
        let geometry = element.geometry.clone().unwrap_or_default();
        // The label and the bounds use the route as computed; the line and the
        // markers use it without points that coincide with their predecessor.
        let Some(route) = self.route_of(element) else {
            return;
        };

        if let Some(router) = style.get("edgeStyle").filter(|v| *v != "none") {
            if EdgeStyle::from_style(router).is_none() {
                self.note(
                    element,
                    format!("edge router {router:?} is not implemented; drew straight segments"),
                );
            }
        }
        let curved = style.flag("curved", false);
        if curved {
            self.note(element, "curved edges are not rendered yet");
        }
        if style.get("shape").is_some_and(|s| s != "connector") {
            self.note(
                element,
                "edge shapes other than the plain connector are not rendered yet",
            );
        }
        if style.get("sourcePort").is_some() || style.get("targetPort").is_some() {
            self.note(element, "source and target ports are not supported yet");
        }

        let mut points = polyline::waypoints(&route);
        if points.len() < 2 {
            return;
        }

        let paint = self.paint(element, None, Some(Color::BLACK));
        let Some(stroke) = paint.stroke.clone() else {
            return;
        };
        let sw = stroke.width;

        // Markers shorten the line; the label is placed on the unshortened route.
        let mut markers = Vec::new();
        for is_source in [true, false] {
            let (key, default_kind, fill_key, size_key) = if is_source {
                ("startArrow", "none", "startFill", "startSize")
            } else {
                ("endArrow", "classic", "endFill", "endSize")
            };
            let kind = style.get(key).unwrap_or(default_kind);
            if kind == "none" || kind.is_empty() {
                continue;
            }
            let n = points.len();
            let (p0, pe_index) = if is_source {
                (points[1], 0)
            } else {
                (points[n - 2], n - 1)
            };
            let mut pe = points[pe_index];
            let dist = p0.distance(pe);
            if dist == 0.0 {
                continue;
            }
            let (ux, uy) = ((pe.x - p0.x) / dist, (pe.y - p0.y) / dist);
            let size = style.f64_or(size_key, 6.0);
            let filled = style.get(fill_key) != Some("0");
            match marker::create(kind, &mut pe, ux, uy, size, sw, filled) {
                Some(m) => {
                    points[pe_index] = pe;
                    markers.push(m);
                }
                None => self.note(element, format!("arrowhead {kind:?} is not implemented")),
            }
        }

        // draw.io's bounding box of an edge: its route points, each counted as a
        // 1x1 box, grown by the marker allowance and half the stroke width
        // (mxShape.updateBoundsFromPoints, mxConnector.augmentBoundingBox).
        let mut edge_bounds = Rect::new(route[0].x, route[0].y, 1.0, 1.0);
        for p in &route[1..] {
            edge_bounds = edge_bounds.union(&Rect::new(p.x, p.y, 1.0, 1.0));
        }
        let has = |key: &str, default: &str| {
            let v = style.get(key).unwrap_or(default);
            v != "none" && !v.is_empty()
        };
        let mut allowance = 0.0_f64;
        if has("startArrow", "none") {
            allowance = style.f64_or("startSize", 6.0) + 1.0;
        }
        if has("endArrow", "classic") {
            allowance = allowance.max(style.f64_or("endSize", 6.0)) + 1.0;
        }
        let stroke_offset = if sw > 0.0 { screen_offset(sw) } else { 0.0 };
        let shadowed = paint
            .shadow_extent
            .map_or(edge_bounds, |extent| extent.augment(edge_bounds));
        self.grow_bounds(
            element,
            shadowed.grow(allowance).grow(sw / 2.0),
            stroke_offset,
        );

        let offset = Affine::translate(screen_offset(sw), screen_offset(sw));
        let arc_size = style.f64_or("arcSize", polyline::LINE_ARC_SIZE) / 2.0;
        // draw.io's default edge style (styles/default.xml) has rounded=1.
        let rounded = style.flag("rounded", true) && !curved;
        let line = polyline::line_path(&points, rounded, arc_size).transformed(&offset);
        self.scene.items.push(Item {
            path: line,
            fill: None,
            stroke: Some(stroke.clone()),
            element: element.id.clone(),
            shadow: paint.shadow,
            ..Item::default()
        });
        let marker_stroke = Stroke {
            dash: Vec::new(),
            ..stroke.clone()
        };
        for m in markers {
            self.scene.items.push(Item {
                path: m.path.transformed(&offset),
                fill: m.fill.then_some(stroke.color),
                stroke: Some(marker_stroke.clone()),
                element: element.id.clone(),
                stroke_path: m
                    .path
                    .stroke_outline()
                    .map(|outline| outline.transformed(&offset)),
                shadow: paint.shadow,
                ..Item::default()
            });
        }

        let shown = self.displayed(element);
        if let Some(outcome) = label::edge(self, &shown, &route, &geometry) {
            self.push_label(element, outcome);
        }
    }
}

/// Convenience for callers that only need to know how a style resolves.
pub fn shape_kind(style: &Style) -> ShapeKind {
    ShapeKind::from_style(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_model::Geometry;

    fn element(id: &str, parent: Option<&str>, kind: ElementKind, style: &str) -> Element {
        Element {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            kind,
            label: String::new(),
            style: Style::parse(style),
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

    fn page_with(elements: Vec<Element>) -> Page {
        let mut page = Page::new("p".into(), "P".into());
        page.root = Some("0".into());
        page.push(element("0", None, ElementKind::Structural, ""));
        page.push(element("1", Some("0"), ElementKind::Structural, ""));
        for e in elements {
            page.push(e);
        }
        page
    }

    fn boxed(id: &str, x: f64, y: f64, style: &str) -> Element {
        let mut e = element(id, Some("1"), ElementKind::Shape, style);
        e.geometry = Some(Geometry {
            x,
            y,
            width: 100.0,
            height: 50.0,
            ..Geometry::default()
        });
        e
    }

    #[test]
    fn empty_page_has_no_items() {
        let scene = build(&page_with(vec![]), &Fonts::bundled());
        assert!(scene.items.is_empty());
        assert_eq!(scene.bounds, Rect::default());
    }

    #[test]
    fn rectangle_and_export_bounds() {
        let scene = build(
            &page_with(vec![boxed("a", 10.0, 20.0, "")]),
            &Fonts::bundled(),
        );
        assert_eq!(scene.items.len(), 1);
        assert_eq!(scene.items[0].fill, Some(Color::WHITE));
        assert_eq!(scene.items[0].stroke.as_ref().unwrap().width, 1.0);
        assert_eq!(scene.bounds, Rect::new(9.0, 19.0, 103.0, 53.0));
    }

    #[test]
    fn edge_between_shapes_has_line_and_arrow() {
        let mut e = element("e", Some("1"), ElementKind::Edge, "");
        e.source = Some("a".into());
        e.target = Some("b".into());
        e.geometry = Some(Geometry {
            relative: true,
            ..Geometry::default()
        });
        let scene = build(
            &page_with(vec![
                boxed("a", 0.0, 0.0, ""),
                boxed("b", 300.0, 0.0, ""),
                e,
            ]),
            &Fonts::bundled(),
        );
        let edge_items: Vec<_> = scene.items.iter().filter(|i| i.element == "e").collect();
        assert_eq!(edge_items.len(), 2);
        assert!(edge_items[0].fill.is_none());
        assert_eq!(edge_items[1].fill, Some(Color::BLACK));
        assert!(scene.notes.is_empty());
    }

    #[test]
    fn unsupported_features_produce_notes_not_panics() {
        let mut e = element(
            "e",
            Some("1"),
            ElementKind::Edge,
            "edgeStyle=sequenceEdgeStyle;endArrow=ERmany;",
        );
        e.source = Some("a".into());
        e.target = Some("b".into());
        let scene = build(
            &page_with(vec![
                boxed("a", 0.0, 0.0, "shape=mxgraph.aws4.lambda;sketch=1;"),
                boxed("b", 300.0, 200.0, "triangle;"),
                e,
            ]),
            &Fonts::bundled(),
        );
        let messages: Vec<_> = scene.notes.iter().map(|n| n.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("placeholder")));
        assert!(messages.iter().any(|m| m.contains("sketch")));
        assert!(messages.iter().any(|m| m.contains("router")));
        assert!(messages.iter().any(|m| m.contains("arrowhead")));
        assert!(messages.iter().any(|m| m.contains("perimeter")));
    }

    fn edge_line(style: &str, target: (f64, f64)) -> (Vec<diagrove_geom::PathEl>, Vec<Note>) {
        let mut e = element("e", Some("1"), ElementKind::Edge, style);
        e.source = Some("a".into());
        e.target = Some("b".into());
        let scene = build(
            &page_with(vec![
                boxed("a", 0.0, 0.0, ""),
                boxed("b", target.0, target.1, ""),
                e,
            ]),
            &Fonts::bundled(),
        );
        let line = scene.items.iter().find(|i| i.element == "e").unwrap();
        (line.path.els.clone(), scene.notes)
    }

    #[test]
    fn orthogonal_edge_is_routed_without_notes() {
        use diagrove_geom::PathEl::{LineTo, MoveTo};
        let (els, notes) = edge_line(
            "edgeStyle=orthogonalEdgeStyle;rounded=0;endArrow=none;",
            (300.0, 200.0),
        );
        assert!(notes.is_empty());
        // Right out of the source, then down into the top of the target, shifted
        // by the half-pixel screen offset.
        assert_eq!(
            els,
            vec![
                MoveTo(Point::new(100.5, 25.5)),
                LineTo(Point::new(350.5, 25.5)),
                LineTo(Point::new(350.5, 200.5)),
            ]
        );
    }

    #[test]
    fn edge_corners_are_rounded_unless_switched_off() {
        use diagrove_geom::PathEl::QuadTo;
        let rounded = |style: &str| {
            edge_line(style, (300.0, 200.0))
                .0
                .iter()
                .any(|el| matches!(el, QuadTo(..)))
        };
        assert!(rounded("edgeStyle=orthogonalEdgeStyle;"));
        assert!(rounded("edgeStyle=orthogonalEdgeStyle;rounded=1;"));
        assert!(!rounded("edgeStyle=orthogonalEdgeStyle;rounded=0;"));
    }

    #[test]
    fn hidden_and_child_cells() {
        let mut hidden = boxed("h", 0.0, 0.0, "");
        hidden.visible = false;
        let mut child = boxed("c", 5.0, 5.0, "");
        child.parent = Some("g".into());
        let group = boxed("g", 100.0, 100.0, "group");
        let scene = build(&page_with(vec![hidden, group, child]), &Fonts::bundled());
        assert_eq!(scene.items.len(), 1);
        // Child is offset by its parent's origin.
        assert_eq!(
            scene.items[0].path.bounds().unwrap().origin(),
            Point::new(105.5, 105.5)
        );
    }

    #[test]
    fn building_twice_is_identical() {
        let mut a = boxed("a", 0.0, 0.0, "rounded=1;dashed=1;rotation=30;");
        a.label = "Hello world".into();
        let page = page_with(vec![a]);
        let fonts = Fonts::bundled();
        assert_eq!(build(&page, &fonts).items, build(&page, &fonts).items);
    }
}
