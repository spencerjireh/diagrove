//! Live Mermaid blocks in the scene (06, "Expansion"): a picture of a page shows the
//! block's diagram, never its source, and the natural box a block is fitted by is the
//! union of the boxes (09, "Boxes") of the natural diagram's elements.

use diagrove_geom::{Point, Rect};
use diagrove_mermaid::live;
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;

fn sources() -> Vec<(String, String)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../mermaid/demo");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let path = e.unwrap().path();
            (path.extension()? == "mmd").then(|| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read_to_string(&path).unwrap(),
                )
            })
        })
        .collect();
    out.sort();
    assert!(out.len() >= 8);
    for (name, source) in [
        ("self-loop", "flowchart TD\n    a --> a\n    a --> b\n    b --> b"),
        ("invisible", "flowchart LR\n    a ~~~ b\n    b --> c\n    c --> a"),
        (
            "to-subgraph",
            "flowchart TD\n    subgraph s [Group]\n    a --> b\n    end\n    c --> s\n    s --> d\n    d --> c",
        ),
        ("one", "flowchart TD\n    only"),
        (
            "self-message",
            "sequenceDiagram\n    A->>A: think\n    A->>B: say\n    Note right of B: far right",
        ),
    ] {
        out.push((name.to_owned(), source.to_owned()));
    }
    out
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

/// An element's `bounds` as 09 defines it: a shape's rectangle; an edge's drawn
/// route, or its own points when it is not drawn.
fn bounds(page: &Page, e: &Element) -> Option<Rect> {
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

fn block_page(source: &str, x: f64, y: f64, w: f64, h: f64, style: &str) -> Page {
    let element = |id: &str, parent: Option<&str>, kind: ElementKind| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    };
    let mut page = Page::new("p".into(), "Page-1".into());
    page.root = Some("0".into());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    page.push(Element {
        label: source.to_owned(),
        style: Style::parse(style),
        geometry: Some(Geometry {
            x,
            y,
            width: w,
            height: h,
            ..Geometry::default()
        }),
        metadata: vec![("mermaid".into(), "block".into())],
        ..element("block", Some("1"), ElementKind::Shape)
    });
    page
}

#[test]
fn the_natural_box_is_the_union_of_the_elements_bounds() {
    let fonts = Fonts::bundled();
    for (name, source) in sources() {
        let page = diagrove_mermaid::render(&source, &fonts).unwrap().page;
        let all = page
            .elements()
            .iter()
            .filter_map(|e| bounds(&page, e))
            .reduce(|a, b| a.union(&b))
            .unwrap();
        let natural = live::check(&source).unwrap();
        assert!(
            (natural.width - all.width).abs() < 1e-6 && (natural.height - all.height).abs() < 1e-6,
            "{name}: natural {natural:?}, bounds {all:?}"
        );
    }
}

#[test]
fn a_block_at_its_natural_size_draws_what_the_diagram_draws() {
    let fonts = Fonts::bundled();
    for (name, source) in sources() {
        let natural_page = diagrove_mermaid::render(&source, &fonts).unwrap().page;
        let natural = diagrove_scene::build(&natural_page, &fonts);
        let size = live::check(&source).unwrap();
        let page = block_page(
            &source,
            0.0,
            0.0,
            size.width,
            size.height,
            "fillColor=none;strokeColor=none;",
        );
        let scene = diagrove_scene::build(&page, &fonts);
        assert_eq!(scene.items.len(), natural.items.len(), "{name}");
        assert_eq!(scene.label_items.len(), natural.label_items.len(), "{name}");
        let (a, b) = (scene.bounds, natural.bounds);
        assert!(
            (a.width - b.width).abs() < 1e-6 && (a.height - b.height).abs() < 1e-6,
            "{name}: {a:?} {b:?}"
        );
    }
}

#[test]
fn the_source_is_never_drawn_as_a_label() {
    let fonts = Fonts::bundled();
    let source = "flowchart TD\n    A[Start] --> B[End]";
    // A block whose own shape is drawn, with a style that would show HTML.
    let style = "rounded=1;html=1;whiteSpace=wrap;fillColor=#ffffff;strokeColor=#000000;";
    let drawn = diagrove_scene::build(&block_page(source, 0.0, 0.0, 300.0, 300.0, style), &fonts);
    let mut plain = block_page(source, 0.0, 0.0, 300.0, 300.0, style);
    plain.get_mut("block").unwrap().metadata.clear();
    plain.get_mut("block").unwrap().label.clear();
    let shape_only = diagrove_scene::build(&plain, &fonts);
    let diagram = diagrove_scene::build(
        &diagrove_mermaid::render(source, &fonts).unwrap().page,
        &fonts,
    );
    // The block's shape and the diagram, and no glyph of the source.
    assert!(!shape_only.items.is_empty());
    assert_eq!(
        drawn.items.len(),
        shape_only.items.len() + diagram.items.len()
    );
    assert_eq!(drawn.label_items.len(), diagram.label_items.len());

    // A refused source shows its error.
    let refused = diagrove_scene::build(
        &block_page(
            "flowchart TD\n    a -->\n",
            0.0,
            0.0,
            300.0,
            200.0,
            "fillColor=none;strokeColor=none;",
        ),
        &fonts,
    );
    assert!(!refused.label_items.is_empty());
}

#[test]
fn a_scaled_block_stays_inside_its_box() {
    for (name, source) in sources() {
        let page = block_page(
            &source,
            40.0,
            60.0,
            500.0,
            120.0,
            "fillColor=none;strokeColor=none;",
        );
        let x = live::expand(&page);
        let outer = Rect::new(40.0, 60.0, 500.0, 120.0);
        for e in x.page.elements() {
            if x.owner.contains_key(&e.id) {
                if let Some(b) = bounds(&x.page, e) {
                    assert!(
                        b.x >= outer.x - 1e-6
                            && b.y >= outer.y - 1e-6
                            && b.x + b.width <= outer.x + outer.width + 1e-6
                            && b.y + b.height <= outer.y + outer.height + 1e-6,
                        "{name}: {} at {b:?}",
                        e.id
                    );
                }
            }
        }
    }
}
