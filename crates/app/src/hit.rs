// The rules for which element a pointer position hits, and which element a click
// then selects, follow jgraph/drawio mxgraph/src/shape/mxShape.js,
// mxgraph/src/util/mxSvgCanvas2D.js, mxgraph/src/shape/mxPolyline.js,
// mxgraph/src/shape/mxSwimlane.js, mxgraph/src/handler/mxGraphHandler.js,
// mxgraph/src/view/mxGraph.js and js/grapheditor/Graph.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: reimplemented in Rust for Diagrove, against a display list instead of
// SVG pointer events.

//! Hit-testing against the display list.
//!
//! draw.io leaves hit-testing to the browser: each painted SVG node receives pointer
//! events, and the topmost one under the pointer wins. The rules that decide which
//! nodes receive them are reproduced here:
//!
//! - A shape is hit anywhere inside its outline, filled or not (`pointer-events:
//!   all`), unless its style has `pointerEvents=0` and it has no fill; then only its
//!   stroke is hit, with a tolerance.
//! - An edge is hit on its stroke, widened by the tolerance.
//! - A label is hit anywhere in its box.
//! - A swimlane without a body fill is hit on its title and its border only.
//! - Hidden cells and layers paint nothing and are never hit; cells of a locked
//!   layer cannot be selected and are skipped.
//! - A live Mermaid block (docs/specs/06-mermaid.md) is one shape: it is hit
//!   anywhere in its box, and the shapes it generates are not hit themselves.
//!
//! A click does not always select the cell it hit: a child of a group selects the
//! group first ([`selection_target`]).

use std::collections::HashMap;

use diagrove_geom::{Path, PathEl, Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_scene::Scene;

/// Extra stroke width draw.io gives edges and unfilled shapes for hit detection
/// (`mxShape.svgStrokeTolerance`), in screen pixels. Callers pass half of it,
/// divided by the zoom, as the `tolerance` of [`HitIndex::hit`].
pub const STROKE_TOLERANCE: f64 = 8.0;

/// A flattened subpath.
type Poly = Vec<Point>;

enum Shape {
    /// Inside the outline, or on its stroke.
    Area { polys: Vec<Poly>, half_width: f64 },
    /// On the stroke only, widened by the tolerance.
    Stroke { polys: Vec<Poly>, half_width: f64 },
    /// Anywhere in a rectangle.
    Box(Rect),
}

struct Target {
    element: usize,
    bounds: Rect,
    shape: Shape,
}

/// What the shell needs to know about one element to outline it.
#[derive(Clone, Debug)]
pub struct Outline {
    pub kind: ElementKind,
    /// Bounding box of everything the element paints, labels excluded.
    pub bounds: Rect,
    /// For shapes: the unrotated geometry rectangle and the rotation in degrees.
    pub frame: Option<(Rect, f64)>,
    /// For edges: the flattened line, and its end points and waypoints.
    pub line: Vec<Vec<Point>>,
    pub handles: Vec<Point>,
}

pub struct HitIndex {
    ids: Vec<String>,
    targets: Vec<Target>,
    outlines: HashMap<String, Outline>,
}

impl HitIndex {
    /// `owner` names, for every element of the scene that the page does not have
    /// (a generated shape of a live block), the block it belongs to.
    pub fn build(page: &Page, scene: &Scene, owner: &HashMap<String, String>) -> Self {
        let mut index = HitIndex {
            ids: Vec::new(),
            targets: Vec::new(),
            outlines: HashMap::new(),
        };
        let mut slots: HashMap<&str, usize> = HashMap::new();
        let mut is_label = vec![false; scene.items.len()];
        for &i in &scene.label_items {
            if let Some(flag) = is_label.get_mut(i) {
                *flag = true;
            }
        }

        // The geometry frames first, so that elements that paint nothing (groups)
        // still have bounds for rubber-band selection and outlines.
        for element in page.elements() {
            if element.kind == ElementKind::Structural || !page.is_effectively_visible(element) {
                continue;
            }
            let frame = (element.kind == ElementKind::Shape)
                .then(|| absolute_rect(page, element, 0))
                .flatten()
                .map(|r| (r, element.style.f64_or("rotation", 0.0)));
            let bounds = frame.map_or(Rect::default(), |(r, deg)| r.rotated_bounds(deg));
            index.outlines.insert(
                element.id.clone(),
                Outline {
                    kind: element.kind,
                    bounds,
                    frame,
                    line: Vec::new(),
                    handles: Vec::new(),
                },
            );
        }

        let mut painted: HashMap<&str, Rect> = HashMap::new();
        let mut blocks: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < scene.items.len() {
            let item = &scene.items[i];
            let id = item.element.as_str();
            let id = owner.get(id).map_or(id, String::as_str);
            let Some(element) = page.get(id) else {
                i += 1;
                continue;
            };
            if crate::mermaid::is_block(element) {
                // One target for the whole block, where the first thing it
                // paints is in the order.
                if !blocks.contains(&id) {
                    blocks.push(id);
                    index.push_block(page, element, &mut slots);
                }
                i += 1;
                continue;
            }
            let slot = *slots.entry(id).or_insert_with(|| {
                index.ids.push(id.to_owned());
                index.ids.len() - 1
            });
            let selectable = !in_locked_layer(page, element);

            if is_label[i] {
                // One box for a run of glyph items of the same label.
                let mut rect: Option<Rect> = None;
                while i < scene.items.len() && is_label[i] && scene.items[i].element == id {
                    if let Some(b) = scene.items[i].path.bounds() {
                        rect = Some(rect.map_or(b, |r| r.union(&b)));
                    }
                    i += 1;
                }
                if let (Some(rect), true) = (rect, selectable) {
                    index.targets.push(Target {
                        element: slot,
                        bounds: rect,
                        shape: Shape::Box(rect),
                    });
                }
                continue;
            }
            i += 1;

            let Some(bounds) = item.path.bounds() else {
                continue;
            };
            painted
                .entry(id)
                .and_modify(|r| *r = r.union(&bounds))
                .or_insert(bounds);
            let polys = flatten(&item.path);
            let half_width = item.stroke.as_ref().map_or(0.0, |s| s.width.max(0.0) / 2.0);

            if element.kind == ElementKind::Edge {
                if let Some(outline) = index.outlines.get_mut(id) {
                    // The first stroked, unfilled item of an edge is its line; the
                    // arrowheads come after it.
                    if outline.line.is_empty() && item.fill.is_none() && item.stroke.is_some() {
                        outline.handles = edge_handles(&polys);
                        outline.line = polys.clone();
                    }
                }
            }
            if !selectable {
                continue;
            }

            let shape = if element.kind == ElementKind::Edge && item.fill.is_none() {
                Shape::Stroke { polys, half_width }
            } else if element.kind == ElementKind::Shape && is_swimlane(element) {
                // The body of a swimlane lets clicks through to what is behind it
                // unless it has a fill of its own; the title bar is always hit.
                if element
                    .style
                    .get("swimlaneFillColor")
                    .is_some_and(|c| c != "none")
                {
                    Shape::Area { polys, half_width }
                } else {
                    index.targets.push(Target {
                        element: slot,
                        bounds,
                        shape: Shape::Stroke { polys, half_width },
                    });
                    let title = swimlane_title(element, bounds);
                    index.targets.push(Target {
                        element: slot,
                        bounds: title,
                        shape: Shape::Box(title),
                    });
                    continue;
                }
            } else if item.fill.is_none() && !element.style.flag("pointerEvents", true) {
                Shape::Stroke { polys, half_width }
            } else {
                Shape::Area { polys, half_width }
            };
            index.targets.push(Target {
                element: slot,
                bounds,
                shape,
            });
        }

        for (id, rect) in painted {
            if let Some(outline) = index.outlines.get_mut(id) {
                outline.bounds = rect;
            }
        }
        // A block that paints nothing is still there to be picked up.
        for element in page.elements() {
            if crate::mermaid::is_block(element) && !blocks.contains(&element.id.as_str()) {
                index.push_block(page, element, &mut slots);
            }
        }
        index
    }

    /// The target of a live block: its box, turned as the block is.
    fn push_block<'a>(
        &mut self,
        page: &Page,
        element: &'a Element,
        slots: &mut HashMap<&'a str, usize>,
    ) {
        if in_locked_layer(page, element) {
            return;
        }
        let Some((rect, degrees)) = self.outlines.get(&element.id).and_then(|o| o.frame) else {
            return;
        };
        let slot = *slots.entry(element.id.as_str()).or_insert_with(|| {
            self.ids.push(element.id.clone());
            self.ids.len() - 1
        });
        let centre = rect.center();
        let corners = [
            Point::new(rect.x, rect.y),
            Point::new(rect.right(), rect.y),
            Point::new(rect.right(), rect.bottom()),
            Point::new(rect.x, rect.bottom()),
        ]
        .map(|p| p.rotate_around(degrees, centre));
        self.targets.push(Target {
            element: slot,
            bounds: rect.rotated_bounds(degrees),
            shape: Shape::Area {
                polys: vec![corners.to_vec()],
                half_width: 0.0,
            },
        });
    }

    /// The topmost element at `point`. `tolerance` widens strokes of edges and of
    /// shapes that are hit on their stroke only, in page units.
    pub fn hit(&self, point: Point, tolerance: f64) -> Option<&str> {
        self.hit_where(point, tolerance, &|_| true)
    }

    /// The topmost element under `point` that `accept` lets through; the others
    /// are looked through, as if they were not there.
    pub fn hit_where(
        &self,
        point: Point,
        tolerance: f64,
        accept: &dyn Fn(&str) -> bool,
    ) -> Option<&str> {
        for target in self.targets.iter().rev() {
            if !accept(&self.ids[target.element]) {
                continue;
            }
            let reach = match &target.shape {
                Shape::Area { half_width, .. } => *half_width,
                Shape::Stroke { half_width, .. } => half_width + tolerance,
                Shape::Box(_) => 0.0,
            };
            if !target.bounds.grow(reach).contains(point) {
                continue;
            }
            let hit = match &target.shape {
                Shape::Area { polys, half_width } => {
                    inside(polys, point) || near(polys, point, *half_width)
                }
                Shape::Stroke { polys, .. } => near(polys, point, reach),
                Shape::Box(rect) => rect.contains(point),
            };
            if hit {
                return Some(&self.ids[target.element]);
            }
        }
        None
    }

    /// The boxes of the label text of `id`, for pressing on a label.
    pub fn label_boxes(&self, id: &str) -> Vec<Rect> {
        self.targets
            .iter()
            .filter(|t| self.ids[t.element] == id)
            .filter_map(|t| match &t.shape {
                Shape::Box(rect) => Some(*rect),
                _ => None,
            })
            .collect()
    }

    pub fn outline(&self, id: &str) -> Option<&Outline> {
        self.outlines.get(id)
    }

    pub fn bounds_of(&self, id: &str) -> Option<Rect> {
        self.outlines.get(id).map(|o| o.bounds)
    }

    /// The elements a rubber band over `rect` selects: those whose bounds lie
    /// entirely inside it. A container that is not inside is searched for children
    /// that are, as `mxGraph.getCells` does.
    pub fn in_rect(&self, page: &Page, rect: Rect) -> Vec<String> {
        let mut found = Vec::new();
        for layer in page.layers() {
            if layer.visible && !is_locked(layer) {
                self.collect_in_rect(page, &layer.id, rect, 0, &mut found);
            }
        }
        found
    }

    fn collect_in_rect(
        &self,
        page: &Page,
        parent: &str,
        rect: Rect,
        depth: usize,
        found: &mut Vec<String>,
    ) {
        if depth > 256 {
            return;
        }
        for child in page.children(parent) {
            if !child.visible {
                continue;
            }
            let contained = self.bounds_of(&child.id).is_some_and(|b| {
                (b.width > 0.0 || b.height > 0.0)
                    && b.x >= rect.x
                    && b.y >= rect.y
                    && b.right() <= rect.right()
                    && b.bottom() <= rect.bottom()
            });
            if contained {
                found.push(child.id.clone());
            } else if !child.collapsed {
                self.collect_in_rect(page, &child.id, rect, depth + 1, found);
            }
        }
    }
}

/// The element a click on `hit` selects, given what is selected now
/// (`mxGraphHandler.getInitialCellForEvent`): the outermost enclosing group, except
/// that the walk outwards stops below an ancestor that is already selected, at a
/// swimlane (its children are selected directly), at a parent marked
/// `transparentBounds`, and when a sibling is selected.
pub fn selection_target<'a>(page: &'a Page, hit: &'a str, selection: &[String]) -> &'a str {
    let selected = |id: &str| selection.iter().any(|s| s == id);
    let Some(mut current) = page.get(hit) else {
        return hit;
    };
    if selected(&current.id) {
        return &current.id;
    }
    for _ in 0..256 {
        let Some(parent) = current.parent.as_deref().and_then(|id| page.get(id)) else {
            break;
        };
        if parent.kind == ElementKind::Structural || selected(&parent.id) {
            break;
        }
        let sibling_selected = page
            .children(&parent.id)
            .any(|c| c.id != current.id && selected(&c.id));
        let relative = current.kind != ElementKind::Edge
            && current.geometry.as_ref().is_some_and(|g| g.relative);
        let propagate = if parent.style.flag("selectParentFirst", false) {
            !sibling_selected
        } else if parent.style.flag("transparentBounds", false) {
            false
        } else {
            !sibling_selected && (relative || !is_swimlane(parent))
        };
        if !propagate {
            break;
        }
        current = parent;
    }
    &current.id
}

/// A layer whose style has `locked=1`.
pub fn is_locked(layer: &Element) -> bool {
    layer.style.flag("locked", false)
}

fn in_locked_layer(page: &Page, element: &Element) -> bool {
    let mut current = element;
    for _ in 0..256 {
        if current.kind == ElementKind::Structural && is_locked(current) {
            return true;
        }
        match current.parent.as_deref().and_then(|id| page.get(id)) {
            Some(parent) => current = parent,
            None => return false,
        }
    }
    false
}

/// `Graph.isSwimlane`: swimlanes, tables and table rows.
fn is_swimlane(element: &Element) -> bool {
    if element.kind != ElementKind::Shape {
        return false;
    }
    let style = &element.style;
    let shape = style.get("shape");
    style.has_token("swimlane")
        || style.has_token("table")
        || matches!(shape, Some("swimlane" | "table" | "tableRow"))
}

/// The title bar of a swimlane whose painted bounds are `bounds`.
fn swimlane_title(element: &Element, bounds: Rect) -> Rect {
    let size = element.style.f64_or("startSize", 23.0).max(0.0);
    if element.style.flag("horizontal", true) {
        Rect::new(bounds.x, bounds.y, bounds.width, size.min(bounds.height))
    } else {
        Rect::new(bounds.x, bounds.y, size.min(bounds.width), bounds.height)
    }
}

/// Absolute, unrotated rectangle of a shape: its geometry placed inside its parent
/// shapes, relative geometry included.
fn absolute_rect(page: &Page, element: &Element, depth: usize) -> Option<Rect> {
    let g = element.geometry.as_ref()?;
    if depth > 256 {
        return None;
    }
    let parent_rect = element
        .parent
        .as_deref()
        .and_then(|id| page.get(id))
        .filter(|p| p.kind == ElementKind::Shape)
        .and_then(|p| absolute_rect(page, p, depth + 1));
    let origin = parent_rect.map_or(Point::ZERO, |r| r.origin());
    let offset = g.offset.unwrap_or(Point::ZERO);
    let (x, y) = match (g.relative, parent_rect) {
        (true, Some(pr)) => (g.x * pr.width + offset.x, g.y * pr.height + offset.y),
        _ => (g.x, g.y),
    };
    Some(Rect::new(origin.x + x, origin.y + y, g.width, g.height))
}

/// The two end points of an edge line.
fn edge_handles(polys: &[Poly]) -> Vec<Point> {
    let Some(line) = polys.first().filter(|p| p.len() >= 2) else {
        return Vec::new();
    };
    vec![line[0], line[line.len() - 1]]
}

const CURVE_STEPS: usize = 12;

/// Subpaths as point lists, curves replaced by line segments.
fn flatten(path: &Path) -> Vec<Poly> {
    let mut polys: Vec<Poly> = Vec::new();
    let mut current: Poly = Vec::new();
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    for el in &path.els {
        match *el {
            PathEl::MoveTo(p) => {
                if current.len() > 1 {
                    polys.push(std::mem::take(&mut current));
                }
                current.clear();
                current.push(p);
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                current.push(p);
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                for i in 1..=CURVE_STEPS {
                    let t = i as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    current.push(Point::new(
                        u * u * last.x + 2.0 * u * t * c.x + t * t * p.x,
                        u * u * last.y + 2.0 * u * t * c.y + t * t * p.y,
                    ));
                }
                last = p;
            }
            PathEl::CubicTo(c1, c2, p) => {
                for i in 1..=CURVE_STEPS {
                    let t = i as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    current.push(Point::new(
                        a * last.x + b * c1.x + c * c2.x + d * p.x,
                        a * last.y + b * c1.y + c * c2.y + d * p.y,
                    ));
                }
                last = p;
            }
            PathEl::Close => {
                current.push(start);
                last = start;
            }
        }
    }
    if current.len() > 1 {
        polys.push(current);
    }
    polys
}

/// Non-zero winding test; every subpath counts as closed, as it does for filling.
fn inside(polys: &[Poly], p: Point) -> bool {
    let mut winding = 0i32;
    for poly in polys {
        let n = poly.len();
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
            if a.y <= p.y {
                if b.y > p.y && side > 0.0 {
                    winding += 1;
                }
            } else if b.y <= p.y && side < 0.0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

/// True when `p` is within `distance` of any segment.
fn near(polys: &[Poly], p: Point, distance: f64) -> bool {
    let limit = distance * distance;
    polys.iter().any(|poly| {
        poly.windows(2).any(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (cx, cy) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
            cx * cx + cy * cy <= limit
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_text::Fonts;

    fn page_of(cells: &str) -> Page {
        let text = format!(
            "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/>\
             <mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>"
        );
        diagrove_compat_drawio::import_str(&text)
            .unwrap()
            .document
            .pages
            .remove(0)
    }

    fn index(page: &Page) -> HitIndex {
        HitIndex::build(
            page,
            &diagrove_scene::build(page, &Fonts::bundled()),
            &crate::mermaid::owners(page),
        )
    }

    fn vertex(id: &str, parent: &str, style: &str, x: i32, y: i32, w: i32, h: i32) -> String {
        format!(
            "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" vertex=\"1\" parent=\"{parent}\">\
             <mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
        )
    }

    #[test]
    fn topmost_shape_wins_and_misses_return_none() {
        let page = page_of(&format!(
            "{}{}",
            vertex("a", "1", "rounded=0;", 0, 0, 100, 60),
            vertex("b", "1", "rounded=0;", 50, 30, 100, 60)
        ));
        let index = index(&page);
        assert_eq!(index.hit(Point::new(20.0, 20.0), 1.0), Some("a"));
        assert_eq!(index.hit(Point::new(75.0, 45.0), 1.0), Some("b"));
        assert_eq!(index.hit(Point::new(300.0, 300.0), 1.0), None);
    }

    #[test]
    fn unfilled_shape_is_hit_inside_unless_pointer_events_are_off() {
        let page = page_of(&format!(
            "{}{}{}",
            vertex("under", "1", "rounded=0;", 0, 0, 200, 200),
            vertex("open", "1", "fillColor=none;", 20, 20, 60, 60),
            vertex(
                "ring",
                "1",
                "fillColor=none;pointerEvents=0;",
                110,
                20,
                60,
                60
            )
        ));
        let index = index(&page);
        assert_eq!(index.hit(Point::new(50.0, 50.0), 1.0), Some("open"));
        assert_eq!(index.hit(Point::new(140.0, 50.0), 1.0), Some("under"));
        assert_eq!(index.hit(Point::new(110.5, 50.0), 4.0), Some("ring"));
    }

    #[test]
    fn ellipse_is_not_hit_in_the_corner_of_its_box() {
        let page = page_of(&vertex("e", "1", "ellipse;", 0, 0, 100, 100));
        let index = index(&page);
        assert_eq!(index.hit(Point::new(50.0, 50.0), 1.0), Some("e"));
        assert_eq!(index.hit(Point::new(4.0, 4.0), 1.0), None);
    }

    #[test]
    fn edge_is_hit_near_its_line_only() {
        let page = page_of(
            "<mxCell id=\"e\" style=\"endArrow=none;\" edge=\"1\" parent=\"1\">\
             <mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/>\
             <mxPoint x=\"200\" y=\"0\" as=\"targetPoint\"/></mxGeometry></mxCell>",
        );
        let index = index(&page);
        assert_eq!(index.hit(Point::new(100.0, 3.0), 4.0), Some("e"));
        assert_eq!(index.hit(Point::new(100.0, 12.0), 4.0), None);
        let outline = index.outline("e").unwrap();
        assert_eq!(outline.handles.len(), 2);
    }

    #[test]
    fn hidden_cells_and_locked_layers_are_skipped() {
        let page = page_of(&format!(
            "<mxCell id=\"L\" style=\"locked=1;\" parent=\"0\"/>{}{}\
             <mxCell id=\"h\" style=\"rounded=0;\" vertex=\"1\" visible=\"0\" parent=\"1\">\
             <mxGeometry x=\"300\" width=\"50\" height=\"50\" as=\"geometry\"/></mxCell>",
            vertex("free", "1", "rounded=0;", 0, 0, 50, 50),
            vertex("held", "L", "rounded=0;", 100, 0, 50, 50),
        ));
        let index = index(&page);
        assert_eq!(index.hit(Point::new(25.0, 25.0), 1.0), Some("free"));
        assert_eq!(index.hit(Point::new(125.0, 25.0), 1.0), None);
        assert_eq!(index.hit(Point::new(325.0, 25.0), 1.0), None);
        assert_eq!(
            index.in_rect(&page, Rect::new(-10.0, -10.0, 500.0, 500.0)),
            vec!["free".to_owned()]
        );
    }

    #[test]
    fn group_children_select_the_group_first_then_the_child() {
        let page = page_of(&format!(
            "{}{}{}",
            vertex("g", "1", "group;", 0, 0, 200, 100),
            vertex("c1", "g", "rounded=0;", 10, 10, 50, 50),
            vertex("c2", "g", "rounded=0;", 100, 10, 50, 50)
        ));
        let index = index(&page);
        let hit = index.hit(Point::new(30.0, 30.0), 1.0).unwrap();
        assert_eq!(hit, "c1");
        assert_eq!(selection_target(&page, hit, &[]), "g");
        assert_eq!(selection_target(&page, hit, &["g".to_owned()]), "c1");
        // With a sibling selected the click moves between children.
        assert_eq!(selection_target(&page, hit, &["c2".to_owned()]), "c1");
        // The group's own empty area is not hit.
        assert_eq!(index.hit(Point::new(80.0, 80.0), 1.0), None);
        // A rubber band around one child selects it; around the group, the group.
        assert_eq!(
            index.in_rect(&page, Rect::new(5.0, 5.0, 60.0, 60.0)),
            vec!["c1".to_owned()]
        );
        assert_eq!(
            index.in_rect(&page, Rect::new(-5.0, -5.0, 300.0, 200.0)),
            vec!["g".to_owned()]
        );
    }

    #[test]
    fn swimlane_children_are_selected_directly_and_its_body_lets_clicks_through() {
        let page = page_of(&format!(
            "{}{}",
            vertex("lane", "1", "swimlane;startSize=30;", 0, 0, 200, 200),
            vertex("c", "lane", "rounded=0;", 20, 50, 60, 40)
        ));
        let index = index(&page);
        let hit = index.hit(Point::new(40.0, 60.0), 1.0).unwrap();
        assert_eq!(selection_target(&page, hit, &[]), "c");
        assert_eq!(index.hit(Point::new(100.0, 10.0), 1.0), Some("lane"));
        assert_eq!(index.hit(Point::new(150.0, 150.0), 1.0), None);
    }

    #[test]
    fn rotated_shape_reports_its_frame_and_rotation() {
        let page = page_of(&vertex("r", "1", "rounded=0;rotation=90;", 0, 0, 100, 40));
        let index = index(&page);
        let outline = index.outline("r").unwrap();
        let (frame, degrees) = outline.frame.unwrap();
        assert_eq!((frame.width, frame.height, degrees), (100.0, 40.0, 90.0));
        assert!(outline.bounds.height > outline.bounds.width);
    }
}
