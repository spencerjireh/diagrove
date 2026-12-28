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

mod edge;
mod label;
mod paint;
mod placeholders;
mod sketch;
mod table;
mod vertex;
#[cfg(test)]
mod vertex_tests;

pub use paint::{Gradient, GradientKind, LineCap, LineJoin, Shadow};

use paint::Paint;

use std::collections::HashMap;

use diagrove_geom::{Affine, Path, Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_routing::{
    edge_style, port_constraint_mask, route, Direction, Edge, EdgeStyle, End, FixedPoint, Terminal,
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
///
/// Sketched cells are drawn as draw.io draws them in a view that is not moved
/// (view translate 0). Each cell's drawing then depends on that cell alone, which
/// the editor's partial rebuilds rely on. See [`build_for_export`].
pub fn build(page: &Page, fonts: &Fonts) -> Scene {
    // Live blocks are drawn as their generated shapes (06, "Live blocks").
    let expanded = diagrove_mermaid::live::expand(page);
    build_pass(&expanded.page, fonts, (0.0, 0.0)).scene
}

/// Builds the display list for `page` as draw.io's export server draws it.
///
/// The export page draws a diagram untranslated, measures it and draws it again
/// moved to the origin (js/export.js). Only the sketch style's output depends on
/// the move, and only the ends of hatch lines of some shapes
/// (docs/specs/05-rendering-and-text.md, "Sketch"); a page without a sketched cell
/// gives what [`build`] gives.
pub fn build_for_export(page: &Page, fonts: &Fonts) -> Scene {
    let expanded = diagrove_mermaid::live::expand(page);
    let page = &*expanded.page;
    let first = build_pass(page, fonts, (0.0, 0.0));
    let shift = sketch::view_shift(first.graph_bounds);
    if !first.sketched || shift == (0.0, 0.0) {
        return first.scene;
    }
    let mut second = build_pass(page, fonts, shift);
    // The exported area starts where the first pass put it and has the size of
    // what the second pass drew.
    if let (Some(a), Some(b)) = (first.graph_bounds, second.graph_bounds) {
        let (x0, y0) = (a.x.floor(), a.y.floor());
        second.scene.bounds = Rect::new(
            x0,
            y0,
            (b.width.ceil() + 1.0 + (b.x - x0)).ceil(),
            (b.height.ceil() + 1.0 + (b.y - y0)).ceil(),
        );
    }
    second.scene
}

fn build_pass<'a>(page: &'a Page, fonts: &'a Fonts, sketch_shift: (f64, f64)) -> Builder<'a> {
    let mut builder = Builder {
        page,
        fonts: Some(fonts),
        scene: Scene::default(),
        children: HashMap::new(),
        graph_bounds: None,
        images: HashMap::new(),
        edges: edge::Edges::default(),
        sketch_shift,
        sketched: false,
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
    builder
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
        edges: edge::Edges::default(),
        sketch_shift: (0.0, 0.0),
        sketched: false,
    };
    builder.route_of(element)
}

/// The box of a shape in page coordinates, from its own geometry and that of its
/// ancestors (relative geometry and cells on an edge included), whether or not it is
/// drawn. `None` for anything but a shape and for a shape without geometry. The agent
/// API reports it as an element's `bounds` (docs/specs/09-agent-api.md).
pub fn shape_rect(page: &Page, id: &str) -> Option<Rect> {
    let element = page.get(id).filter(|e| e.kind == ElementKind::Shape)?;
    bare_builder(page).absolute_rect(element)
}

/// What is added to an edge's own points (waypoints, free ends) to get page
/// coordinates: the origin of its nearest shape ancestor.
pub fn edge_origin(page: &Page, id: &str) -> Point {
    match page.get(id) {
        Some(element) => bare_builder(page).edge_origin(element),
        None => Point::ZERO,
    }
}

/// A builder that only answers geometry questions: no fonts, nothing painted.
fn bare_builder(page: &Page) -> Builder<'_> {
    Builder {
        page,
        fonts: None,
        scene: Scene::default(),
        children: HashMap::new(),
        graph_bounds: None,
        images: HashMap::new(),
        edges: edge::Edges::default(),
        sketch_shift: (0.0, 0.0),
        sketched: false,
    }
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
    /// Painted edges, see [`edge`].
    edges: edge::Edges,
    /// The export's view translate, which the sketch style's generator sees
    /// (`sketch::view_shift`).
    sketch_shift: (f64, f64),
    /// Whether a cell was drawn in the sketch style.
    sketched: bool,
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
        if let Some(edge) = parent.filter(|p| p.kind == ElementKind::Edge) {
            // A cell attached to an edge, such as a label cell, sits on its route.
            let origin = self.origin_on_edge(edge, g);
            return Some(Rect::new(origin.x, origin.y, g.width, g.height));
        }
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
        if sketch::wanted(style) && sketch::comic(style) {
            // draw.io draws this look with unseeded random numbers: no two of its
            // own renders agree, so there is nothing to match.
            self.note(
                element,
                "sketchStyle=comic is not rendered; drew clean lines",
            );
        }
        Paint::resolve(style, default_fill, default_stroke)
    }

    fn shape(&mut self, element: &'a Element) {
        let Some(rect) = self.absolute_rect(element) else {
            return;
        };
        let resolved = vertex::resolved(self.page, element);
        let element: &Element = &resolved;
        let style = &element.style;

        let kind = ShapeKind::from_style(style);
        let (default_fill, default_stroke) = match kind {
            ShapeKind::None | ShapeKind::Image => (None, None),
            _ => (Some(Color::WHITE), Some(Color::BLACK)),
        };
        let mut paint = self.paint(element, default_fill, default_stroke);
        if kind == ShapeKind::Image {
            // An image cell has no outline of its own (mxImageShape.apply).
            paint.fill = None;
            paint.gradient = None;
            paint.stroke = None;
            paint.glass = false;
        }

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
        // The shape's own transform, before the half-pixel shift.
        let unshifted = transform;
        transform = transform.then(&Affine::translate(offset, offset));
        // The placeholder of an unknown shape stays clean.
        let mut sketch = if matches!(kind, ShapeKind::Unknown(_)) {
            None
        } else {
            sketch::Sketch::new(&element.id, style, (rect.width, rect.height))
        };
        self.sketched |= sketch.is_some();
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

        let outlined = paint.stroke.is_some();
        for part in diagrove_shapes::build(&kind, paint_rect, style) {
            if let Some(slot) = part.image {
                vertex::push_image(self, element, slot, &transform);
                continue;
            }
            let (mut fill, stroke) = vertex::part_paint(&part, &paint, style);
            let mut gradient = None;
            if part.fill && part.fill_color.is_none() {
                (fill, gradient) = paint.fill_of(&part.path, &transform);
            }
            if fill.is_none() && stroke.is_none() {
                continue;
            }
            if let Some(sketch) = sketch.as_mut() {
                let own_fill = part.fill_color.is_none();
                let fill_paint = fill.map(|color| sketch::FillPaint {
                    color,
                    painted: true,
                    gradient: (own_fill && paint.gradient.is_some()).then_some(&paint),
                    background: match part.fill_color {
                        None => sketch::background_fill(style.get("fillColor")),
                        Some(diagrove_shapes::FillColor::Stroke) => {
                            sketch::background_fill(style.get("strokeColor").or(Some("#000000")))
                        }
                        Some(_) => (color.r, color.g, color.b) == (255, 255, 255),
                    },
                });
                // A stroked `rect` or `ellipse` of a filled cell (see `painted`).
                let unpainted = match (fill, part.prim, paint.fill) {
                    (
                        None,
                        Some(diagrove_shapes::Prim::Rect(_) | diagrove_shapes::Prim::Ellipse(_)),
                        Some(color),
                    ) => Some(sketch::FillPaint {
                        color,
                        painted: false,
                        gradient: paint.gradient.is_some().then_some(&paint),
                        background: sketch::background_fill(style.get("fillColor")),
                    }),
                    _ => None,
                };
                let fill_paint = fill_paint.or(unpainted);
                let figure = match part.prim {
                    Some(prim) => sketch::Figure::Prim(prim),
                    None => sketch::Figure::Path(&part.path),
                };
                sketch.set_local(
                    part.local
                        .then_some((Point::new(paint_rect.x, paint_rect.y), self.sketch_shift)),
                );
                sketch.draw(
                    &mut self.scene.items,
                    &element.id,
                    &figure,
                    fill_paint.as_ref(),
                    stroke.as_ref(),
                    &unshifted,
                    offset,
                    paint.shadow,
                );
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
        // The lines below are painted at page positions.
        if let Some(sketch) = sketch.as_mut() {
            sketch.set_local(None);
        }
        if kind == ShapeKind::Table {
            table::push_lines(
                self,
                element,
                rect,
                paint.stroke.as_ref(),
                offset,
                sketch.as_mut(),
            );
        }
        let filled_lane = kind.is_swimlane()
            && (paint.fill.is_some() || vertex::paints_color(style.color("swimlaneFillColor")));
        if filled_lane || (kind == ShapeKind::PartialRectangle && paint.fill.is_some()) {
            table::push_cell_lines(
                self,
                element,
                paint_rect,
                paint.stroke.as_ref(),
                &unshifted,
                offset,
                sketch.as_mut(),
            );
        }
        // The highlight of `glass=1`, over a filled shape.
        if paint.glass && paint.fill.is_some() {
            let glass = diagrove_shapes::rounding::glass(&kind, paint_rect, style);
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

        // draw.io's bounding box of a cell: its paint bounds grown by half the stroke
        // width when it has a stroke, then rotated (mxShape.updateBoundingBox). The
        // turned bounds of a shape with a direction are turned back here, with the
        // rounding that brings.
        let grow = if outlined { sw / 2.0 } else { 0.0 } + vertex::edge_shape_reach(style, sw);
        let stroke_offset = if outlined && sw > 0.0 { offset } else { 0.0 };
        // The shadow widens the box before the stroke and the rotation do.
        let shadowed = |r: Rect| paint.shadow_extent.map_or(r, |extent| extent.augment(r));
        let mut bounding = if turn == 0.0 {
            shadowed(rect).grow(grow).rotated_bounds(rotation)
        } else {
            vertex::turned_bounds(shadowed(paint_rect).grow(grow), rotation + turn)
        };
        // A sketched cell's box also holds what was painted, which overshoots the
        // cell's bounds (the mxShape.updateBoundingBox of the hand-drawn styles).
        if let Some(painted) = sketch.as_ref().and_then(|s| s.painted()) {
            bounding = bounding.union(&shadowed(painted.grow(grow)));
        }
        self.grow_bounds(element, bounding, stroke_offset);

        // A live block's label is its source, never drawn (06, "The block").
        if diagrove_mermaid::live::is_block(element) {
            return;
        }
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
                ..Item::default()
            });
        }
    }

    fn terminal(&mut self, edge: &Element, id: Option<&str>) -> Option<Terminal> {
        let target = self.page.get(id?)?;
        if target.kind != ElementKind::Shape {
            // An edge as terminal is built by `edge_terminal`.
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
            anchor: None,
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

        let mut source_terminal = self.terminal(element, element.source.as_deref());
        if source_terminal.is_none() {
            source_terminal = self.edge_terminal(element, element.source.as_deref());
        }
        let mut target_terminal = self.terminal(element, element.target.as_deref());
        if target_terminal.is_none() {
            target_terminal = self.edge_terminal(element, element.target.as_deref());
        }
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
                boxed("b", 300.0, 200.0, "triangle;perimeter=outlinePerimeter;"),
                e,
            ]),
            &Fonts::bundled(),
        );
        let messages: Vec<_> = scene.notes.iter().map(|n| n.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("placeholder")));
        // The sketch style is drawn, and not on the placeholder of an unknown shape.
        assert!(!messages.iter().any(|m| m.contains("sketch")));
        assert!(messages.iter().any(|m| m.contains("router")));
        // Every arrowhead draw.io has a painter for is drawn.
        assert!(!messages.iter().any(|m| m.contains("arrowhead")));
        assert!(messages.iter().any(|m| m.contains("perimeter")));
    }

    fn item_points(scene: &Scene) -> Vec<Vec<diagrove_geom::PathEl>> {
        scene.items.iter().map(|i| i.path.els.clone()).collect()
    }

    #[test]
    fn sketch_is_the_same_every_time_and_leaves_plain_cells_alone() {
        let fonts = Fonts::bundled();
        let plain = "shape=callout;fillColor=#dae8fc;";
        let rough = "shape=callout;fillColor=#dae8fc;sketch=1;";
        let a = build(&page_with(vec![boxed("a", 43.0, 47.0, rough)]), &fonts);
        let b = build(&page_with(vec![boxed("a", 43.0, 47.0, rough)]), &fonts);
        assert_eq!(item_points(&a), item_points(&b));
        assert_eq!(a.bounds, b.bounds);
        // A hatch, and an outline drawn twice.
        assert!(a.items.len() >= 2);
        assert!(a.items.iter().all(|i| i.element == "a"));
        // Another id is another seed.
        let c = build(&page_with(vec![boxed("c", 43.0, 47.0, rough)]), &fonts);
        assert_ne!(item_points(&a), item_points(&c));
        // A plain cell beside a sketched one is what it is alone, although the
        // page is built twice.
        let alone = build(&page_with(vec![boxed("p", 300.0, 47.0, plain)]), &fonts);
        let beside = build(
            &page_with(vec![
                boxed("a", 43.0, 47.0, rough),
                boxed("p", 300.0, 47.0, plain),
            ]),
            &fonts,
        );
        let of_p = |scene: &Scene| -> Vec<Vec<diagrove_geom::PathEl>> {
            scene
                .items
                .iter()
                .filter(|i| i.element == "p")
                .map(|i| i.path.els.clone())
                .collect()
        };
        assert_eq!(of_p(&alone), of_p(&beside));
    }

    #[test]
    fn sketch_hatch_of_a_corner_painter_follows_the_export_origin() {
        // The callout's painter draws from the cell's corner, so its generator
        // sees the export's view translate; the rectangle's does not. Outside an
        // export nothing is translated and a cell does not depend on its page.
        let fonts = Fonts::bundled();
        type Build = fn(&Page, &Fonts) -> Scene;
        let moved = |style: &str, build: Build| {
            let near = build(&page_with(vec![boxed("a", 43.0, 47.0, style)]), &fonts);
            let far = build(
                &page_with(vec![
                    boxed("a", 43.0, 47.0, style),
                    boxed("z", 36.0, 47.0, "fillColor=#dae8fc;"),
                ]),
                &fonts,
            );
            let of_a = |scene: &Scene| -> Vec<Vec<diagrove_geom::PathEl>> {
                scene
                    .items
                    .iter()
                    .filter(|i| i.element == "a")
                    .map(|i| i.path.els.clone())
                    .collect()
            };
            of_a(&near) != of_a(&far)
        };
        let callout = "shape=callout;fillColor=#dae8fc;sketch=1;";
        assert!(!moved("fillColor=#dae8fc;sketch=1;", build_for_export));
        assert!(moved(callout, build_for_export));
        assert!(!moved(callout, build));
        // Without a sketched cell the two builders agree.
        let plain = page_with(vec![boxed("p", 43.2, 47.6, "shape=callout;")]);
        let (a, b) = (build(&plain, &fonts), build_for_export(&plain, &fonts));
        assert_eq!(item_points(&a), item_points(&b));
        assert_eq!(a.bounds, b.bounds);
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
