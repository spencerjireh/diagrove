// Edge painting follows jgraph/drawio src/main/webapp/mxgraph/src/shape/mxConnector.js,
// mxPolyline.js, mxArrowConnector.js, mxArrow.js, mxShape.js (bounding boxes),
// src/main/webapp/mxgraph/src/view/mxGraphView.js (label and child positions) and
// src/main/webapp/js/grapheditor/Shapes.js (FilledEdge, WireShape, PipeShape,
// LinkShape, FlexArrowShape), Graph.js (line jumps)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Painting of edges: the connector with its markers, curves and line jumps, and
//! the edge shapes drawn as outlines or as several lines.

use std::collections::HashMap;

use diagrove_geom::{Affine, Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry};
use diagrove_routing::marker::{self, MarkerFill};
use diagrove_routing::{along, arrow, curve, jumps, polyline, EdgeStyle, Terminal};
use diagrove_style::{Color, ColorValue, Style};

use crate::sketch::{self, Figure, FillPaint, Sketch};
use crate::{label, screen_offset, Builder, Item, Stroke};

/// What the builder remembers about the edges it has painted.
#[derive(Default)]
pub(crate) struct Edges {
    /// Route of every painted edge, for the cells attached to it.
    routes: HashMap<String, Vec<Point>>,
    /// The edges later edges can jump over, in painting order.
    crossable: Vec<Crossable>,
    /// Edges whose route is being worked out for an edge that ends on them.
    resolving: Vec<String>,
}

struct Crossable {
    points: Vec<Point>,
    no_jump: bool,
    layer: Option<String>,
}

/// How the line of a connector is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Straight,
    Curved,
    Bezier,
}

/// The points an edge's label and child cells are measured along: its route, or the
/// painted curve for a curved edge with `curveGeometry=1`.
fn label_route(route: &[Point], style: &Style) -> Vec<Point> {
    let curved = style.flag("curved", false);
    let bezier = style.flag("bezier", false);
    let shape = style.get("shape");
    let supports = matches!(
        shape,
        None | Some(
            "connector" | "filledEdge" | "wire" | "pipe" | "link" | "flexArrow" | "taperedArrow"
        )
    );
    if style.flag("curveGeometry", false) && (curved || bezier) && supports && route.len() > 2 {
        curve::curve_points(route, bezier)
    } else {
        route.to_vec()
    }
}

/// Where the label of an edge is anchored (mxGraphView.updateEdgeLabelOffset).
pub(crate) fn label_anchor(route: &[Point], geometry: &Geometry, style: &Style) -> Point {
    let offset = geometry.offset.unwrap_or(Point::ZERO);
    if geometry.relative || route.len() < 2 {
        along::point_at(&label_route(route, style), geometry.x, geometry.y, offset)
    } else {
        let p0 = route[0];
        let pe = route[route.len() - 1];
        Point::new(
            p0.x + (pe.x - p0.x) / 2.0 + offset.x,
            p0.y + (pe.y - p0.y) / 2.0 + offset.y,
        )
    }
}

fn dash_of(style: &Style, width: f64) -> Vec<f64> {
    if !style.flag("dashed", false) {
        return Vec::new();
    }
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
}

fn has_marker(style: &Style, key: &str, default: &str) -> bool {
    let v = style.get(key).unwrap_or(default);
    v != "none"
}

impl<'a> Builder<'a> {
    /// The top-left corner of a cell whose parent is the edge `parent`
    /// (mxGraphView.updateCellState): on the edge for a relative geometry.
    pub(crate) fn origin_on_edge(&self, parent: &Element, g: &Geometry) -> Point {
        let offset = g.offset.unwrap_or(Point::ZERO);
        match self.edges.routes.get(&parent.id) {
            Some(route) if g.relative => {
                along::point_at(&label_route(route, &parent.style), g.x, g.y, offset)
            }
            _ => {
                let origin = self.edge_origin(parent);
                Point::new(origin.x + g.x, origin.y + g.y)
            }
        }
    }

    /// The terminal an end of `edge` gets when the cell `id` it is connected to is
    /// itself an edge: the box of that edge's route, no perimeter, and the middle of
    /// the route as the point a floating end takes (mxGraphView.getPerimeterPoint
    /// falls back to mxGraphView.getPoint).
    pub(crate) fn edge_terminal(&mut self, edge: &Element, id: Option<&str>) -> Option<Terminal> {
        let other = self.page.get(id?).filter(|e| e.kind == ElementKind::Edge)?;
        let route = match self.edges.routes.get(&other.id) {
            Some(route) => route.clone(),
            None => {
                if other.id == edge.id
                    || self.edges.resolving.len() > 32
                    || self.edges.resolving.contains(&other.id)
                {
                    return None;
                }
                self.edges.resolving.push(edge.id.clone());
                let route = self.route_of(other);
                self.edges.resolving.pop();
                route?
            }
        };
        let bounds = jumps::state_bounds(&route).filter(|_| route.len() >= 2)?;
        Some(Terminal {
            perimeter: None,
            anchor: Some(along::point_at(&route, 0.0, 0.0, Point::ZERO)),
            ..Terminal::new(bounds)
        })
    }

    fn layer_of(&self, element: &Element) -> Option<String> {
        let root = self.page.root.as_deref();
        let mut current = element;
        for _ in 0..256 {
            let parent = current.parent.as_deref()?;
            if Some(parent) == root {
                return Some(current.id.clone());
            }
            current = self.page.get(parent)?;
        }
        None
    }

    fn edge_color(&self, style: &Style, key: &str, opacity_key: &str) -> Option<Color> {
        let opacity =
            style.f64_or("opacity", 100.0) / 100.0 * style.f64_or(opacity_key, 100.0) / 100.0;
        match style.color(key)? {
            ColorValue::Color(c) => Some(c.with_opacity(opacity)),
            _ => None,
        }
    }

    pub(crate) fn edge(&mut self, element: &'a Element) {
        let style = &element.style;
        let geometry = element.geometry.clone().unwrap_or_default();
        // The label and the bounds use the route as computed; the line and the
        // markers use it without points that coincide with their predecessor.
        let Some(route) = self.route_of(element) else {
            return;
        };
        self.edges.routes.insert(element.id.clone(), route.clone());

        if let Some(router) = style.get("edgeStyle").filter(|v| *v != "none") {
            // draw.io ignores a router it does not know and draws the waypoints.
            if EdgeStyle::from_style(router).is_none() && router == "sequenceEdgeStyle" {
                self.note(
                    element,
                    format!("edge router {router:?} is not implemented; drew straight segments"),
                );
            }
        }
        if style.get("sourcePort").is_some() || style.get("targetPort").is_some() {
            self.note(element, "source and target ports are not supported yet");
        }
        if style.flag("trimCurve", false) {
            self.note(element, "trimCurve is not applied yet");
        }
        if style.get("labelPlacement") == Some("auto") {
            self.note(element, "automatic label placement is not applied yet");
        }

        let points = polyline::waypoints(&route);
        let shape = style.get("shape").unwrap_or("connector");
        let curved = style.flag("curved", false);
        let bezier = style.flag("bezier", false);

        // Edges that are not curves can be jumped over by later edges, whatever
        // their shape.
        let follows_curve = style.flag("curveGeometry", false);
        if !curved || follows_curve {
            let layer = self.layer_of(element);
            self.edges.crossable.push(Crossable {
                points: if curved && follows_curve {
                    label_route(&route, style)
                } else {
                    route.clone()
                },
                no_jump: style.get("noJump") == Some("1"),
                layer,
            });
        }

        if points.len() >= 2 {
            let default_fill = (style.get("fillColor") == Some("default")).then_some(Color::WHITE);
            let paint = self.paint(element, default_fill, Some(Color::BLACK));
            match shape {
                "flexArrow" | "link" | "arrowConnector" => {
                    self.arrow_connector(element, shape, &points, &paint)
                }
                "arrow" => self.block_arrow(element, &route, &points, &paint),
                _ => {
                    if shape.starts_with("mxgraph.") || shape == "taperedArrow" {
                        self.note(
                            element,
                            format!("edge shape {shape:?} is not implemented; drew a connector"),
                        );
                    }
                    let line = if bezier {
                        Line::Bezier
                    } else if curved {
                        Line::Curved
                    } else {
                        Line::Straight
                    };
                    self.connector(element, shape, &route, &points, line, &paint);
                }
            }
        }

        let shown = self.displayed(element);
        if let Some(outcome) = label::edge(self, &shown, &route, &geometry) {
            self.push_label(element, outcome);
        }
    }

    /// The routed points of an edge with line jumps, when it has any.
    fn jump_points(
        &mut self,
        element: &Element,
        shape: &str,
        route: &[Point],
        line: Line,
    ) -> Option<(Vec<jumps::Routed>, jumps::JumpStyle)> {
        let style = &element.style;
        let jump_style = jumps::JumpStyle::from_style(style.get("jumpStyle"))?;
        if !matches!(shape, "connector" | "filledEdge" | "wire") {
            return None;
        }
        if line != Line::Straight {
            if style.flag("curveGeometry", false) {
                self.note(element, "line jumps on curved edges are not rendered yet");
            }
            return None;
        }
        let layer = (style.get("jumpLayers") == Some("0"))
            .then(|| self.layer_of(element))
            .flatten();
        // The edge itself was added last.
        let earlier = &self.edges.crossable[..self.edges.crossable.len().saturating_sub(1)];
        let others: Vec<&[Point]> = earlier
            .iter()
            .filter(|c| !c.no_jump && (layer.is_none() || c.layer == layer))
            .map(|c| c.points.as_slice())
            .collect();
        Some((jumps::routed_points(route, &others), jump_style))
    }

    /// Paints a connector and the edge shapes built on it, and records its bounds.
    fn connector(
        &mut self,
        element: &Element,
        shape: &str,
        route: &[Point],
        points: &[Point],
        line: Line,
        paint: &crate::Paint,
    ) {
        let style = &element.style;
        let Some(stroke) = paint.stroke.clone() else {
            // Nothing is painted without a stroke, but the edge keeps its box.
            let mut allowance = 0.0_f64;
            if has_marker(style, "startArrow", "none") {
                allowance = style.f64_or("startSize", 6.0) + 1.0;
            }
            if has_marker(style, "endArrow", "classic") {
                allowance = allowance.max(style.f64_or("endSize", 6.0)) + 1.0;
            }
            self.grow_bounds(element, points_box(route).grow(allowance), 0.0);
            return;
        };
        let sw = stroke.width;
        let routed = self.jump_points(element, shape, route, line);
        let solid = Stroke {
            dash: Vec::new(),
            ..stroke.clone()
        };
        let fill_color = self
            .edge_color(style, "fillColor", "fillOpacity")
            .or(paint.fill);

        // (line stroke, marker stroke) of each pass over the connector.
        let mut passes: Vec<(Stroke, Stroke)> = Vec::new();
        let mut wire_overlay: Option<Stroke> = None;
        match shape {
            "filledEdge" => {
                passes.push((stroke.clone(), solid.clone()));
                if let Some(fill) = fill_color.filter(|_| sw >= 3.0) {
                    let width = sw - 2.0;
                    passes.push((
                        Stroke {
                            color: fill,
                            width,
                            dash: dash_of(style, width),
                            ..stroke.clone()
                        },
                        Stroke {
                            color: fill,
                            width,
                            dash: Vec::new(),
                            ..stroke.clone()
                        },
                    ));
                }
            }
            "pipe" => {
                let width = style.f64_or("width", 4.0).max(0.0);
                let casing = Stroke {
                    width: width + 2.0 * sw,
                    ..solid.clone()
                };
                passes.push((casing.clone(), casing));
                if let Some(fill) = fill_color {
                    passes.push((
                        Stroke {
                            color: fill,
                            width,
                            dash: dash_of(style, width),
                            ..stroke.clone()
                        },
                        Stroke {
                            color: fill,
                            width,
                            dash: Vec::new(),
                            ..stroke.clone()
                        },
                    ));
                }
            }
            "wire" => {
                passes.push((solid.clone(), solid.clone()));
                wire_overlay = fill_color.map(|color| Stroke {
                    color,
                    ..stroke.clone()
                });
            }
            _ => passes.push((stroke.clone(), solid.clone())),
        }

        let offset = Affine::translate(screen_offset(sw), screen_offset(sw));
        let mut sketch = edge_sketch(element, route);
        self.sketched |= sketch.is_some();
        let arc_size = style.f64_or("arcSize", polyline::LINE_ARC_SIZE) / 2.0;
        // draw.io's default edge style (styles/default.xml) has rounded=1.
        let rounded = style.flag("rounded", true);
        // Markers are filled with the stroke colour at the fill opacity.
        let marker_fill = match style.color("strokeColor") {
            Some(ColorValue::Color(c)) => c,
            _ => Color::BLACK,
        }
        .with_opacity(
            style.f64_or("opacity", 100.0) / 100.0 * style.f64_or("fillOpacity", 100.0) / 100.0,
        );
        let mut painted: Option<Rect> = None;

        for (pass, (line_stroke, marker_stroke)) in passes.into_iter().enumerate() {
            // Markers shorten the line; the label is placed on the unshortened route.
            let mut pts = points.to_vec();
            let mut markers = Vec::new();
            for is_source in [true, false] {
                let (key, default_kind, fill_key, size_key, fill_color_key, stroke_color_key) =
                    if is_source {
                        (
                            "startArrow",
                            "none",
                            "startFill",
                            "startSize",
                            "startFillColor",
                            "startStrokeColor",
                        )
                    } else {
                        (
                            "endArrow",
                            "classic",
                            "endFill",
                            "endSize",
                            "endFillColor",
                            "endStrokeColor",
                        )
                    };
                let kind = style.get(key).unwrap_or(default_kind);
                if kind == "none" {
                    continue;
                }
                let n = pts.len();
                let (p0, pe_index) = if is_source {
                    (pts[1], 0)
                } else {
                    (pts[n - 2], n - 1)
                };
                let mut pe = pts[pe_index];
                let dist = p0.distance(pe);
                if dist == 0.0 {
                    continue;
                }
                let (ux, uy) = ((pe.x - p0.x) / dist, (pe.y - p0.y) / dist);
                let size = style.f64_or(size_key, 6.0);
                let filled = style.get(fill_key).map(str::trim) != Some("0");
                // An arrow draw.io has no painter for is left out, and the line
                // keeps its end.
                if let Some(m) = marker::create(kind, &mut pe, ux, uy, size, sw, filled, is_source)
                {
                    pts[pe_index] = pe;
                    let fill = self
                        .edge_color(style, fill_color_key, "fillOpacity")
                        .unwrap_or(marker_fill);
                    let own_stroke = self.edge_color(style, stroke_color_key, "strokeOpacity");
                    // The marker fill as the style writes it, for the sketch fill.
                    let fill_text = style
                        .get(fill_color_key)
                        .or(style.get("strokeColor"))
                        .unwrap_or("#000000");
                    markers.push((
                        m,
                        fill,
                        own_stroke,
                        sketch::background_fill(Some(fill_text)),
                    ));
                }
            }

            let path = match (&routed, line) {
                (Some((routed, jump_style)), _) => jumps::line_path(
                    routed,
                    pts[0],
                    pts[pts.len() - 1],
                    rounded,
                    arc_size,
                    jumps::jump_size(style.f64_or("jumpSize", jumps::DEFAULT_JUMP_SIZE), sw),
                    *jump_style,
                ),
                (None, Line::Straight) => polyline::line_path(&pts, rounded, arc_size),
                (None, Line::Curved) => curve::curved_path(&pts, false),
                (None, Line::Bezier) => curve::curved_path(&pts, true),
            };
            // The box of what was painted leaves the half-pixel shift out: draw.io
            // applies it as a transform of the node it measures.
            if pass == 0 {
                painted = curve::svg_bounds(&path);
            }
            let shift = screen_offset(sw);
            if let Some(sketch) = sketch.as_mut() {
                // Each pass is a stroke of the canvas with the pass's width.
                sketch.set_stroke_width(line_stroke.width);
                let figure = Figure::Path(&path);
                for stroke in std::iter::once(&line_stroke).chain(wire_overlay.take().as_ref()) {
                    sketch.draw(
                        &mut self.scene.items,
                        &element.id,
                        &figure,
                        None,
                        Some(stroke),
                        &Affine::IDENTITY,
                        shift,
                        paint.shadow,
                    );
                }
            } else {
                let path = path.transformed(&offset);
                self.scene.items.push(Item {
                    path: path.clone(),
                    fill: None,
                    stroke: Some(line_stroke),
                    element: element.id.clone(),
                    shadow: paint.shadow,
                    ..Item::default()
                });
                if let Some(overlay) = wire_overlay.take() {
                    self.scene.items.push(Item {
                        path,
                        fill: None,
                        stroke: Some(overlay),
                        element: element.id.clone(),
                        shadow: paint.shadow,
                        ..Item::default()
                    });
                }
            }
            for (m, fill, own_stroke, fill_is_background) in markers {
                let stroke = Stroke {
                    color: own_stroke.unwrap_or(marker_stroke.color),
                    ..marker_stroke.clone()
                };
                for part in m.parts {
                    if pass == 0 {
                        if let Some(b) = curve::svg_bounds(&part.path) {
                            painted = Some(painted.map_or(b, |p| p.union(&b)));
                        }
                    }
                    let fill = match part.fill {
                        MarkerFill::None => None,
                        MarkerFill::Marker => Some(fill),
                        MarkerFill::Stroke => Some(marker_fill),
                        MarkerFill::White => Some(Color::WHITE),
                        MarkerFill::Shape => fill_color,
                    };
                    if let Some(sketch) = sketch.as_mut() {
                        let background = match part.fill {
                            MarkerFill::None => false,
                            MarkerFill::Marker => fill_is_background,
                            MarkerFill::Stroke => sketch::background_fill(Some(
                                style.get("strokeColor").unwrap_or("#000000"),
                            )),
                            MarkerFill::White => true,
                            MarkerFill::Shape => sketch::background_fill(style.get("fillColor")),
                        };
                        let fill_paint = fill.map(|color| FillPaint {
                            color,
                            painted: true,
                            gradient: None,
                            background,
                        });
                        let figure = match sketch::ellipse_of(&part.path) {
                            Some(r) => Figure::Prim(diagrove_shapes::Prim::Ellipse(r)),
                            None => Figure::Path(&part.path),
                        };
                        sketch.draw(
                            &mut self.scene.items,
                            &element.id,
                            &figure,
                            fill_paint.as_ref(),
                            Some(&stroke),
                            &Affine::IDENTITY,
                            shift,
                            paint.shadow,
                        );
                        continue;
                    }
                    let path = part.path.transformed(&offset);
                    let stroke_path = part
                        .path
                        .stroke_outline()
                        .map(|outline| outline.transformed(&offset));
                    self.scene.items.push(Item {
                        path,
                        fill,
                        stroke: Some(stroke.clone()),
                        element: element.id.clone(),
                        stroke_path,
                        shadow: paint.shadow,
                        ..Item::default()
                    });
                }
            }
        }

        let stroke_offset = if sw > 0.0 { screen_offset(sw) } else { 0.0 };
        // A curved connector takes the box of what was painted
        // (mxConnector.updateBoundingBox, mxShape.getSvgBoundingBox).
        let sketched = sketch.as_ref().and_then(Sketch::painted);
        if sketch.is_some() {
            painted = sketched;
        }
        let svg_box =
            painted.filter(|b| style.flag("curved", false) && b.width > 0.0 && b.height > 0.0);
        // The shadow's reach is added before the stroke and the markers
        // (mxShape.augmentBoundingBox), but not to a box measured from what was
        // painted: the shadow is a filter and not part of that measure.
        let shadowed = |b: Rect| paint.shadow_extent.map_or(b, |extent| extent.augment(b));
        let bounds = match svg_box {
            Some(b) => b.grow(sw / 2.0),
            None => {
                // draw.io's bounding box of an edge: its route points, each counted
                // as a 1x1 box, grown by the marker allowance and half the stroke
                // width (mxShape.updateBoundsFromPoints,
                // mxConnector.augmentBoundingBox).
                let mut allowance = 0.0_f64;
                if has_marker(style, "startArrow", "none") {
                    allowance = style.f64_or("startSize", 6.0) + 1.0;
                }
                if has_marker(style, "endArrow", "classic") {
                    allowance = allowance.max(style.f64_or("endSize", 6.0)) + 1.0;
                }
                let bounds = shadowed(points_box(route)).grow(allowance).grow(sw / 2.0);
                // A sketched edge's box also holds what was painted.
                match sketched {
                    Some(b) => bounds.union(&shadowed(b.grow(sw / 2.0))),
                    None => bounds,
                }
            }
        };
        self.grow_bounds(element, bounds, stroke_offset);
    }

    /// `shape=flexArrow`, `shape=link` and `shape=arrowConnector`.
    fn arrow_connector(
        &mut self,
        element: &Element,
        shape: &str,
        points: &[Point],
        paint: &crate::Paint,
    ) {
        let style = &element.style;
        let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
        let extra = (sw - 1.0).max(0.0);
        let (edge_width, start_width, end_width) = match shape {
            "flexArrow" => {
                let w = style.f64_or("width", 10.0) + extra;
                (
                    w,
                    w + style.f64_or("startWidth", 20.0),
                    w + style.f64_or("endWidth", 20.0),
                )
            }
            "link" => (
                style.f64_or("width", 4.0) + extra,
                arrow::ARROW_WIDTH,
                arrow::ARROW_WIDTH,
            ),
            _ => (
                arrow::ARROW_WIDTH / 3.0,
                arrow::ARROW_WIDTH,
                arrow::ARROW_WIDTH,
            ),
        };
        let measures = arrow::ArrowConnector {
            edge_width,
            start_width,
            end_width,
            start_size: style.f64_or("startSize", arrow::ARROW_SIZE / 5.0) * 3.0,
            end_size: style.f64_or("endSize", arrow::ARROW_SIZE / 5.0) * 3.0,
            stroke_width: sw,
            marker_start: has_marker(style, "startArrow", "none"),
            marker_end: has_marker(style, "endArrow", "classic"),
            open_ended: shape == "link",
            rounded: style.flag("rounded", true),
            curved: style.flag("curved", false),
        };
        let Some(outline) = arrow::connector_outline(points, &measures) else {
            return;
        };
        let offset = Affine::translate(screen_offset(sw), screen_offset(sw));
        let mut painted = curve::svg_bounds(&outline.body);
        let fill = if outline.open { None } else { paint.fill };
        let mut sketch = edge_sketch(element, points);
        self.sketched |= sketch.is_some();
        if let Some(sketch) = sketch.as_mut() {
            let fill_paint = fill.map(|color| FillPaint {
                color,
                painted: true,
                gradient: paint.gradient.is_some().then_some(paint),
                background: sketch::background_fill(style.get("fillColor")),
            });
            let figures = std::iter::once((&outline.body, fill_paint.as_ref()))
                .chain(outline.heads.iter().map(|head| (head, None)));
            for (path, fill) in figures {
                if fill.is_none() && paint.stroke.is_none() {
                    continue;
                }
                sketch.draw(
                    &mut self.scene.items,
                    &element.id,
                    &Figure::Path(path),
                    fill,
                    paint.stroke.as_ref(),
                    &Affine::IDENTITY,
                    screen_offset(sw),
                    paint.shadow,
                );
            }
            painted = sketch.painted();
        }
        let sketched = sketch.is_some();
        let body = outline.body.transformed(&offset);
        if !sketched && (fill.is_some() || paint.stroke.is_some()) {
            self.scene.items.push(Item {
                path: body,
                fill,
                stroke: paint.stroke.clone(),
                element: element.id.clone(),
                shadow: paint.shadow,
                ..Item::default()
            });
        }
        if let Some(stroke) = paint.stroke.as_ref().filter(|_| !sketched) {
            for head in outline.heads {
                if let Some(b) = curve::svg_bounds(&head) {
                    painted = Some(painted.map_or(b, |p| p.union(&b)));
                }
                let path = head.transformed(&offset);
                self.scene.items.push(Item {
                    path,
                    fill: None,
                    stroke: Some(stroke.clone()),
                    element: element.id.clone(),
                    shadow: paint.shadow,
                    ..Item::default()
                });
            }
        }
        let has_stroke = paint.stroke.is_some();
        let grow = if has_stroke { sw / 2.0 } else { 0.0 };
        let shadowed = |b: Rect| paint.shadow_extent.map_or(b, |extent| extent.augment(b));
        let bounds = match painted.filter(|b| b.width > 0.0 && b.height > 0.0) {
            Some(b) => b.grow(grow),
            None => {
                let mut w = edge_width;
                if measures.marker_start {
                    w = w.max(start_width);
                }
                if measures.marker_end {
                    w = w.max(end_width);
                }
                shadowed(points_box(points)).grow(grow).grow(w / 2.0 + sw)
            }
        };
        let stroke_offset = if has_stroke && sw > 0.0 {
            screen_offset(sw)
        } else {
            0.0
        };
        self.grow_bounds(element, bounds, stroke_offset);
    }

    /// `shape=arrow`: a block arrow from the first to the last point.
    fn block_arrow(
        &mut self,
        element: &Element,
        route: &[Point],
        points: &[Point],
        paint: &crate::Paint,
    ) {
        let style = &element.style;
        let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
        let Some(path) = arrow::block_arrow(points) else {
            return;
        };
        let offset = Affine::translate(screen_offset(sw), screen_offset(sw));
        let mut sketch = edge_sketch(element, route);
        self.sketched |= sketch.is_some();
        if paint.fill.is_none() && paint.stroke.is_none() {
            // Nothing is painted.
        } else if let Some(sketch) = sketch.as_mut() {
            let fill_paint = paint.fill.map(|color| FillPaint {
                color,
                painted: true,
                gradient: paint.gradient.is_some().then_some(paint),
                background: sketch::background_fill(style.get("fillColor")),
            });
            sketch.draw(
                &mut self.scene.items,
                &element.id,
                &Figure::Path(&path),
                fill_paint.as_ref(),
                paint.stroke.as_ref(),
                &Affine::IDENTITY,
                screen_offset(sw),
                paint.shadow,
            );
        } else {
            self.scene.items.push(Item {
                path: path.transformed(&offset),
                fill: paint.fill,
                stroke: paint.stroke.clone(),
                element: element.id.clone(),
                shadow: paint.shadow,
                ..Item::default()
            });
        }
        let has_stroke = paint.stroke.is_some();
        let grow = if has_stroke { sw / 2.0 } else { 0.0 };
        let w = arrow::ARROW_WIDTH.max(arrow::ARROW_SIZE);
        let stroke_offset = if has_stroke && sw > 0.0 {
            screen_offset(sw)
        } else {
            0.0
        };
        let shadowed = |b: Rect| paint.shadow_extent.map_or(b, |extent| extent.augment(b));
        let mut bounds = shadowed(points_box(route)).grow(grow).grow(w / 2.0 + sw);
        if let Some(b) = sketch.as_ref().and_then(Sketch::painted) {
            bounds = bounds.union(&shadowed(b.grow(grow)));
        }
        self.grow_bounds(element, bounds, stroke_offset);
    }
}

/// The sketch options of an edge, when it is drawn rough. The fill limit takes the
/// box of its points.
fn edge_sketch(element: &Element, points: &[Point]) -> Option<Sketch> {
    let b = points_box(points);
    Sketch::new(&element.id, &element.style, (b.width, b.height))
}

/// The box around the points of an edge, each counted as a 1x1 box
/// (mxShape.updateBoundsFromPoints).
fn points_box(points: &[Point]) -> Rect {
    let mut bounds = Rect::new(points[0].x, points[0].y, 1.0, 1.0);
    for p in &points[1..] {
        bounds = bounds.union(&Rect::new(p.x, p.y, 1.0, 1.0));
    }
    bounds
}

#[cfg(test)]
mod tests {
    use diagrove_geom::{PathEl, Point};
    use diagrove_model::{Element, ElementKind, Geometry, Page};
    use diagrove_style::Style;
    use diagrove_text::Fonts;

    use crate::{build, Scene};

    fn element(id: &str, parent: &str, kind: ElementKind, style: &str) -> Element {
        Element {
            id: id.to_owned(),
            parent: Some(parent.to_owned()),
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

    fn free_edge(id: &str, style: &str, from: (f64, f64), to: (f64, f64)) -> Element {
        let mut e = element(id, "1", ElementKind::Edge, style);
        e.geometry = Some(Geometry {
            relative: true,
            source_point: Some(Point::new(from.0, from.1)),
            target_point: Some(Point::new(to.0, to.1)),
            ..Geometry::default()
        });
        e
    }

    fn scene(elements: Vec<Element>) -> Scene {
        let mut page = Page::new("p".into(), "P".into());
        page.root = Some("0".into());
        let mut root = element("0", "", ElementKind::Structural, "");
        root.parent = None;
        page.push(root);
        page.push(element("1", "0", ElementKind::Structural, ""));
        for e in elements {
            page.push(e);
        }
        build(&page, &Fonts::bundled())
    }

    fn line(scene: &Scene, id: &str) -> Vec<PathEl> {
        scene
            .items
            .iter()
            .find(|i| i.element == id)
            .unwrap()
            .path
            .els
            .clone()
    }

    #[test]
    fn curved_edge_is_drawn_with_curves_and_no_note() {
        let mut e = free_edge("e", "curved=1;endArrow=none;", (0.0, 0.0), (100.0, 100.0));
        e.geometry.as_mut().unwrap().points = vec![Point::new(100.0, 0.0)];
        let s = scene(vec![e]);
        assert!(s.notes.is_empty());
        let els = line(&s, "e");
        assert_eq!(els.len(), 2);
        assert!(matches!(els[1], PathEl::QuadTo(..)));
    }

    #[test]
    fn later_edge_jumps_over_earlier_edge_only() {
        let a = free_edge(
            "a",
            "endArrow=none;jumpStyle=arc;",
            (0.0, 50.0),
            (100.0, 50.0),
        );
        let b = free_edge(
            "b",
            "endArrow=none;jumpStyle=arc;",
            (50.0, 0.0),
            (50.0, 100.0),
        );
        let s = scene(vec![a, b]);
        let cubic = |id: &str| {
            line(&s, id)
                .iter()
                .any(|e| matches!(e, PathEl::CubicTo(..)))
        };
        assert!(!cubic("a"));
        assert!(cubic("b"));
    }

    #[test]
    fn every_known_arrow_and_edge_shape_renders_without_notes() {
        let mut edges = Vec::new();
        for (i, style) in [
            "endArrow=ERzeroToMany;startArrow=ERmandOne;",
            "endArrow=circlePlus;startArrow=halfCircle;",
            "shape=flexArrow;",
            "shape=link;",
            "shape=arrow;",
            "shape=filledEdge;strokeWidth=4;fillColor=#ffffff;",
            "shape=pipe;fillColor=#ffffff;",
            "shape=wire;dashed=1;fillColor=#ffffff;",
            "shape=someUnknownShape;endArrow=someUnknownArrow;",
            "edgeStyle=someUnknownStyle;",
        ]
        .iter()
        .enumerate()
        {
            let y = 40.0 * i as f64;
            edges.push(free_edge(&format!("e{i}"), style, (0.0, y), (200.0, y)));
        }
        let s = scene(edges);
        assert!(s.notes.is_empty(), "{:?}", s.notes);
        for i in 0..10 {
            assert!(s.items.iter().any(|item| item.element == format!("e{i}")));
        }
    }

    #[test]
    fn label_cell_sits_on_its_edge() {
        let e = free_edge("e", "endArrow=none;", (0.0, 0.0), (200.0, 0.0));
        let mut cell = element("l", "e", ElementKind::Shape, "fillColor=#000000;");
        cell.geometry = Some(Geometry {
            x: 0.5,
            y: 10.0,
            width: 20.0,
            height: 10.0,
            relative: true,
            ..Geometry::default()
        });
        let s = scene(vec![e, cell]);
        assert!(s.notes.is_empty());
        let bounds = s.cells.iter().find(|c| c.element == "l").unwrap().rect;
        // Three quarters along, ten units above the rightward edge.
        assert!((bounds.x + 0.5 - 150.0).abs() < 1e-9 && (bounds.y + 0.5 + 10.0).abs() < 1e-9);
    }

    #[test]
    fn edge_can_end_on_another_edge() {
        let a = free_edge("a", "endArrow=none;", (0.0, 0.0), (200.0, 0.0));
        let mut b = free_edge("b", "endArrow=none;", (100.0, 100.0), (0.0, 0.0));
        b.target = Some("a".into());
        let s = scene(vec![a, b]);
        assert!(s.notes.is_empty());
        assert_eq!(
            line(&s, "b").last(),
            Some(&PathEl::LineTo(Point::new(100.5, 0.5)))
        );
    }
}
