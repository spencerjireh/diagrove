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
mod placeholders;
mod table;
mod vertex;
#[cfg(test)]
mod vertex_tests;

use std::collections::HashMap;

use diagrove_geom::{Affine, Path, Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_routing::{
    edge_style, marker, polyline, port_constraint_mask, route, Direction, Edge, EdgeStyle, End,
    FixedPoint, Terminal,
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: Path,
    pub fill: Option<Color>,
    pub stroke: Option<Stroke>,
    /// ID of the element this item belongs to.
    pub element: String,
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

/// An embedded image of a cell. It is painted just before the item with the index
/// `before` (after every item when there is none), so it keeps its place between
/// the paths.
#[derive(Clone, Debug)]
pub struct ImageItem {
    pub image: diagrove_image::Image,
    /// The box the image is fitted into, before `transform`.
    pub rect: Rect,
    /// Keep the image's proportions and centre it in `rect`, instead of stretching.
    pub aspect: bool,
    pub opacity: f64,
    pub transform: Affine,
    pub before: usize,
    /// ID of the element this image belongs to.
    pub element: String,
    /// The data URI the image was read from.
    pub uri: std::sync::Arc<str>,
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
    /// Embedded images, in paint order.
    pub images: Vec<ImageItem>,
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
            images: Vec::new(),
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
        images: HashMap::new(),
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
        images: HashMap::new(),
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
    /// Decoded images by data URI, so a repeated image is decoded once.
    images: HashMap<String, Result<diagrove_image::Image, diagrove_image::Error>>,
}

/// Shared paint attributes of a cell.
struct Paint {
    fill: Option<Color>,
    stroke: Option<Stroke>,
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
        let opacity = style.f64_or("opacity", 100.0) / 100.0;
        let fill_opacity = opacity * style.f64_or("fillOpacity", 100.0) / 100.0;
        let stroke_opacity = opacity * style.f64_or("strokeOpacity", 100.0) / 100.0;

        let fill = style
            .color("fillColor")
            .map_or(default_fill, |c| c.resolve(default_fill))
            .map(|c| c.with_opacity(fill_opacity));
        let stroke_color = style
            .color("strokeColor")
            .map_or(default_stroke, |c| c.resolve(default_stroke))
            .map(|c| c.with_opacity(stroke_opacity));

        let width = style.f64_or("strokeWidth", 1.0).max(0.0);
        let dash = if style.flag("dashed", false) {
            let factor = if style.flag("fixDash", false) {
                1.0
            } else {
                width.max(1.0)
            };
            let pattern: Vec<f64> = style
                .get("dashPattern")
                .unwrap_or("3 3")
                .split_whitespace()
                .filter_map(|v| v.parse::<f64>().ok())
                .map(|v| v * factor)
                .collect();
            if pattern.is_empty() || pattern.iter().all(|v| *v <= 0.0) {
                Vec::new()
            } else {
                pattern
            }
        } else {
            Vec::new()
        };

        for (key, what) in [
            ("gradientColor", "gradient fill"),
            ("shadow", "shadow"),
            ("sketch", "sketch style"),
            ("glass", "glass effect"),
        ] {
            let active = match style.get(key) {
                Some(v) => v != "0" && v != "none",
                None => false,
            };
            if active {
                self.note(element, format!("{what} is not rendered yet"));
            }
        }

        Paint {
            fill,
            stroke: stroke_color.map(|color| Stroke { color, width, dash }),
        }
    }

    fn shape(&mut self, element: &'a Element) {
        let Some(rect) = self.absolute_rect(element) else {
            return;
        };
        let resolved = vertex::resolved(self.page, element);
        let element: &Element = &resolved;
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
            ShapeKind::None | ShapeKind::Image => (None, None),
            _ => (Some(Color::WHITE), Some(Color::BLACK)),
        };
        let mut paint = self.paint(element, default_fill, default_stroke);
        if kind == ShapeKind::Image {
            // An image cell has no outline of its own (mxImageShape.apply).
            paint = Paint {
                fill: None,
                stroke: None,
            };
        }

        if let ShapeKind::Unknown(name) = &kind {
            self.note(
                element,
                format!("shape {name:?} is not implemented; drew a placeholder"),
            );
            paint.fill = Some(Color::rgb(0xf5, 0xf5, 0xf5));
            paint.stroke = Some(Stroke {
                color: Color::rgb(0x99, 0x99, 0x99),
                width: 1.0,
                dash: vec![4.0, 4.0],
            });
        }
        if style.flag("rounded", false)
            && !kind.supports_rounding()
            && !matches!(kind, ShapeKind::Ellipse | ShapeKind::None)
        {
            self.note(
                element,
                "rounded corners are not rendered for this shape yet",
            );
        }

        // A shape facing north or south is painted in bounds turned about their
        // centre, with its flips exchanged (mxShape.apply, mxShape.paint).
        let (paint_rect, turn) = vertex::directed(style, rect);
        let rotation = style.f64_or("rotation", 0.0);
        let center = rect.center();
        let mut transform = Affine::IDENTITY;
        let (mut flip_h, mut flip_v) = (style.flag("flipH", false), style.flag("flipV", false));
        if paint_rect != rect {
            std::mem::swap(&mut flip_h, &mut flip_v);
        }
        if flip_h || flip_v {
            let (sx, sy) = (
                if flip_h { -1.0 } else { 1.0 },
                if flip_v { -1.0 } else { 1.0 },
            );
            transform = Affine::translate(-center.x, -center.y)
                .then(&Affine::scale(sx, sy))
                .then(&Affine::translate(center.x, center.y));
        }
        if rotation + turn != 0.0 {
            transform = transform.then(&Affine::rotate_around(rotation + turn, center));
        }
        let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
        // Image cells are not shifted (mxImageShape.getSvgScreenOffset).
        let offset = if kind == ShapeKind::Image {
            0.0
        } else {
            screen_offset(sw)
        };
        transform = transform.then(&Affine::translate(offset, offset));
        let identity = transform == Affine::IDENTITY;

        let outlined = paint.stroke.is_some();
        for part in diagrove_shapes::build(&kind, paint_rect, style) {
            if let Some(slot) = part.image {
                vertex::push_image(self, element, slot, &transform);
                continue;
            }
            let (fill, stroke) = vertex::part_paint(&part, &paint, style);
            if fill.is_none() && stroke.is_none() {
                continue;
            }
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
            });
        }
        if kind == ShapeKind::Table {
            table::push_lines(self, element, rect, paint.stroke.as_ref(), offset);
        }
        let filled_lane = kind.is_swimlane()
            && (paint.fill.is_some() || vertex::paints_color(style.color("swimlaneFillColor")));
        if filled_lane || (kind == ShapeKind::PartialRectangle && paint.fill.is_some()) {
            table::push_cell_lines(self, element, paint_rect, paint.stroke.as_ref(), &transform);
        }

        // draw.io's bounding box of a cell: its paint bounds grown by half the stroke
        // width when it has a stroke, then rotated (mxShape.updateBoundingBox). The
        // turned bounds of a shape with a direction are turned back here, with the
        // rounding that brings.
        let grow = if outlined { sw / 2.0 } else { 0.0 } + vertex::edge_shape_reach(style, sw);
        let stroke_offset = if outlined && sw > 0.0 { offset } else { 0.0 };
        let bounding = if turn == 0.0 {
            rect.grow(grow).rotated_bounds(rotation)
        } else {
            vertex::turned_bounds(paint_rect.grow(grow), rotation + turn)
        };
        self.grow_bounds(element, bounding, stroke_offset);

        let shown = self.displayed(element);
        let label_rect = vertex::label_rect(&kind, rect, style);
        if let Some(outcome) = label::vertex(self, &shown, label_rect) {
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
        let resolved = vertex::resolved_style(self.page, target);
        let style: &Style = &resolved;
        let center_perimeter = style.get("perimeter") == Some("centerPerimeter");
        let perimeter = if center_perimeter {
            None
        } else {
            vertex::perimeter_of(self, edge, style)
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
        let Some(stroke) = paint.stroke else { return };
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
        self.grow_bounds(
            element,
            edge_bounds.grow(allowance).grow(sw / 2.0),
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
                boxed("a", 0.0, 0.0, "shape=mxgraph.aws4.lambda;shadow=1;"),
                boxed("b", 300.0, 200.0, "triangle;perimeter=outlinePerimeter;"),
                e,
            ]),
            &Fonts::bundled(),
        );
        let messages: Vec<_> = scene.notes.iter().map(|n| n.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("placeholder")));
        assert!(messages.iter().any(|m| m.contains("shadow")));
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
