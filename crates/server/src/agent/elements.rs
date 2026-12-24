//! The `<element>` object and page facts of the agent API (09 "Pages").

use super::text;
use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use serde_json::{json, Value};

/// `shape`, `edge`, `layer` or `root`.
pub fn kind(page: &Page, e: &Element) -> &'static str {
    match e.kind {
        ElementKind::Shape => "shape",
        ElementKind::Edge => "edge",
        ElementKind::Structural => {
            if page.root.as_deref() == Some(e.id.as_str()) || e.parent.is_none() {
                "root"
            } else {
                "layer"
            }
        }
    }
}

fn union(points: impl Iterator<Item = Point>) -> Option<Rect> {
    let mut b: Option<(f64, f64, f64, f64)> = None;
    for p in points {
        b = Some(match b {
            None => (p.x, p.y, p.x, p.y),
            Some((x0, y0, x1, y1)) => (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        });
    }
    b.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The element's box in page coordinates as drawn: a shape's rectangle, the box of an
/// edge's route (of its own points when it has no route); `None` for layers, the
/// root, and elements with nothing to place.
pub fn bounds(page: &Page, e: &Element) -> Option<Rect> {
    match e.kind {
        ElementKind::Structural => None,
        ElementKind::Shape => diagrove_scene::shape_rect(page, &e.id),
        ElementKind::Edge => {
            if let Some(route) = diagrove_scene::edge_route(page, &e.id) {
                return union(route.into_iter());
            }
            let g = e.geometry.as_ref()?;
            let o = diagrove_scene::edge_origin(page, &e.id);
            union(
                g.source_point
                    .iter()
                    .chain(g.points.iter())
                    .chain(g.target_point.iter())
                    .map(|p| Point::new(p.x + o.x, p.y + o.y)),
            )
        }
    }
}

/// The free point of an edge end in page coordinates, when it has one.
pub fn free_end(page: &Page, e: &Element, source: bool) -> Option<Point> {
    let g = e.geometry.as_ref()?;
    let p = if source {
        g.source_point
    } else {
        g.target_point
    }?;
    let o = diagrove_scene::edge_origin(page, &e.id);
    Some(Point::new(p.x + o.x, p.y + o.y))
}

fn point(p: Point) -> Value {
    json!({"x": p.x, "y": p.y})
}

pub fn rect(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "width": r.width, "height": r.height})
}

/// The `<element>` object.
pub fn element(page: &Page, e: &Element) -> Value {
    let edge = e.kind == ElementKind::Edge;
    let terminal = |source: bool| {
        if edge {
            page.terminal(e, source).map(|t| t.id.clone())
        } else {
            None
        }
    };
    let geometry = e.geometry.as_ref().map(|g| {
        json!({
            "x": g.x,
            "y": g.y,
            "width": g.width,
            "height": g.height,
            "relative": g.relative,
            "offset": g.offset.map(point),
            "points": g.points.iter().copied().map(point).collect::<Vec<_>>(),
            "source_point": g.source_point.map(point),
            "target_point": g.target_point.map(point),
        })
    });
    json!({
        "id": e.id,
        "kind": kind(page, e),
        "parent": e.parent,
        "label": e.label,
        "text": text::plain(e),
        "style": e.style.to_string(),
        "geometry": geometry,
        "bounds": bounds(page, e).map(rect),
        "source": terminal(true),
        "target": terminal(false),
        "visible": e.visible,
        "connectable": e.connectable,
        "collapsed": e.collapsed,
        "properties": e.metadata.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
    })
}

/// A page's `bounds`: the union of the `bounds` of its visible shapes and edges
/// (09, "Pages"). Strokes and labels that reach outside an element's box do not
/// count; `None` when nothing visible has a box.
pub fn page_bounds(page: &Page) -> Option<Rect> {
    page.elements()
        .iter()
        .filter(|e| e.kind != ElementKind::Structural && page.is_effectively_visible(e))
        .filter_map(|e| bounds(page, e))
        .reduce(|a, b| a.union(&b))
}

/// Shapes and edges on the page.
pub fn count(page: &Page) -> usize {
    page.elements()
        .iter()
        .filter(|e| e.kind != ElementKind::Structural)
        .count()
}
