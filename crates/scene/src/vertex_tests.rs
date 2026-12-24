//! Tests of the vertex features: named styles, inherited colours, direction,
//! images, tables and the perimeters edges meet.

use diagrove_geom::{PathEl, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::{Color, Style};
use diagrove_text::Fonts;

use crate::{build, Scene};

/// A 16 by 16 picture made for the tests.
const PNG: &str = "data:image/png,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAWklEQVR42mNgoDXYERLwH588EzGa8RnCRKkLmYh1Oi5X0MYFuGzDJk6xCxhx2eI+r2YhsvjOpJZ4GNtjzQZG2oQBoUSDTR31woBY25GBx5oNjNRxATm2Uw0AAHQRI6bFtYr6AAAAAElFTkSuQmCC";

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

fn shape(id: &str, parent: &str, style: &str, (x, y, w, h): (f64, f64, f64, f64)) -> Element {
    let mut e = element(id, parent, ElementKind::Shape, style);
    e.geometry = Some(Geometry {
        x,
        y,
        width: w,
        height: h,
        ..Geometry::default()
    });
    e
}

fn scene_of(elements: Vec<Element>) -> Scene {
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

fn items_of<'a>(scene: &'a Scene, id: &str) -> Vec<&'a crate::Item> {
    scene.items.iter().filter(|i| i.element == id).collect()
}

#[test]
fn embedded_image_becomes_an_image_item_in_paint_order() {
    let scene = scene_of(vec![
        shape("a", "1", "", (0.0, 0.0, 100.0, 50.0)),
        shape(
            "i",
            "1",
            &format!("shape=image;image={PNG};"),
            (10.0, 10.0, 32.0, 32.0),
        ),
        shape("b", "1", "", (20.0, 20.0, 100.0, 50.0)),
    ]);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    assert_eq!(scene.images.len(), 1);
    let image = &scene.images[0];
    assert_eq!(image.element, "i");
    assert_eq!(image.rect, Rect::new(10.0, 10.0, 32.0, 32.0));
    assert!(image.aspect);
    // After the items of "a", before those of "b".
    let first_b = scene.items.iter().position(|i| i.element == "b").unwrap();
    assert_eq!(image.before, first_b);
    assert!(
        items_of(&scene, "i").is_empty(),
        "an image cell has no outline"
    );
}

#[test]
fn a_rectangle_with_an_image_draws_it_at_the_label_position() {
    let scene = scene_of(vec![shape(
        "a",
        "1",
        &format!("rounded=0;imageWidth=20;imageHeight=10;image={PNG};"),
        (0.0, 0.0, 100.0, 50.0),
    )]);
    assert_eq!(scene.images.len(), 1);
    let rect = scene.images[0].rect;
    assert_eq!((rect.width, rect.height), (20.0, 10.0));
    assert_eq!(rect.y, 20.0, "centred vertically");
    assert!(!scene.images[0].aspect, "stretched to the box");
}

#[test]
fn remote_and_broken_images_are_noted_and_drawn_as_placeholders() {
    let scene = scene_of(vec![
        shape(
            "r",
            "1",
            "shape=image;image=https://example.invalid/x.png;",
            (0.0, 0.0, 40.0, 40.0),
        ),
        shape(
            "b",
            "1",
            "shape=image;image=data:image/png,AAAA;",
            (60.0, 0.0, 40.0, 40.0),
        ),
    ]);
    assert!(scene.images.is_empty());
    let note = |id: &str| {
        scene
            .notes
            .iter()
            .find(|n| n.element == id)
            .map(|n| n.message.clone())
            .unwrap_or_default()
    };
    assert!(note("r").contains("not fetched"), "{}", note("r"));
    assert!(note("b").contains("placeholder"), "{}", note("b"));
    for id in ["r", "b"] {
        let items = items_of(&scene, id);
        assert_eq!(items.len(), 1, "{id}");
        assert!(!items[0].stroke.as_ref().unwrap().dash.is_empty());
    }
}

#[test]
fn inherit_takes_the_colours_of_the_parent() {
    let scene = scene_of(vec![
        shape(
            "p",
            "1",
            "fillColor=#112233;strokeColor=#445566;",
            (0.0, 0.0, 200.0, 100.0),
        ),
        shape(
            "c",
            "p",
            "fillColor=inherit;strokeColor=inherit;",
            (10.0, 10.0, 50.0, 30.0),
        ),
        shape(
            "g",
            "c",
            "ellipse;fillColor=inherit;strokeColor=inherit;",
            (5.0, 5.0, 20.0, 10.0),
        ),
        shape("n", "1", "fillColor=inherit;", (300.0, 0.0, 50.0, 30.0)),
    ]);
    for id in ["c", "g"] {
        let item = items_of(&scene, id)[0];
        assert_eq!(item.fill, Some(Color::rgb(0x11, 0x22, 0x33)), "{id}");
        assert_eq!(
            item.stroke.as_ref().unwrap().color,
            Color::rgb(0x44, 0x55, 0x66),
            "{id}"
        );
    }
    // Without a shape to inherit from there is no colour.
    assert_eq!(items_of(&scene, "n")[0].fill, None);
}

#[test]
fn named_styles_apply_their_defaults() {
    let scene = scene_of(vec![
        shape("t", "1", "text;", (0.0, 0.0, 50.0, 20.0)),
        shape("g", "1", "group;", (0.0, 40.0, 50.0, 20.0)),
        shape("s", "1", "swimlane;", (100.0, 0.0, 100.0, 80.0)),
    ]);
    assert!(items_of(&scene, "t").is_empty());
    assert!(items_of(&scene, "g").is_empty());
    // The header of the swimlane named style is 23 high.
    let header = items_of(&scene, "s")
        .iter()
        .filter_map(|i| i.path.bounds())
        .map(|b| b.height)
        .filter(|h| *h > 1.0)
        .fold(f64::INFINITY, f64::min);
    assert!((header - 23.0).abs() < 1.0, "{header}");
}

#[test]
fn direction_turns_the_shape_inside_its_bounds() {
    let scene = scene_of(vec![
        shape("e", "1", "triangle;", (0.0, 0.0, 60.0, 40.0)),
        shape(
            "s",
            "1",
            "triangle;direction=south;",
            (100.0, 0.0, 60.0, 40.0),
        ),
    ]);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let tip = |id: &str, x0: f64| {
        let path = &items_of(&scene, id)[0].path;
        path.els
            .iter()
            .filter_map(|el| match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => Some((p.x - x0 - 0.5, p.y - 0.5)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let near = |pts: &[(f64, f64)], x: f64, y: f64| {
        pts.iter()
            .any(|p| (p.0 - x).abs() < 1e-6 && (p.1 - y).abs() < 1e-6)
    };
    // Pointing east: the tip is on the right. Pointing south: at the bottom.
    assert!(near(&tip("e", 0.0), 60.0, 20.0), "{:?}", tip("e", 0.0));
    assert!(near(&tip("s", 100.0), 30.0, 40.0), "{:?}", tip("s", 100.0));
    let bounds = items_of(&scene, "s")[0].path.bounds().unwrap();
    assert!(bounds.width <= 60.0 + 1e-6 && bounds.height <= 40.0 + 1e-6);
}

fn table_cells(fill: &str) -> Vec<Element> {
    let cell = format!(
        "shape=partialRectangle;top=0;left=0;bottom=0;right=0;strokeColor=inherit;fillColor={fill};"
    );
    let row = "shape=tableRow;horizontal=0;startSize=0;swimlaneHead=0;swimlaneBody=0;\
               strokeColor=inherit;top=0;left=0;bottom=0;right=0;fillColor=none;";
    let mut out = vec![shape(
        "t",
        "1",
        "shape=table;startSize=0;container=1;childLayout=tableLayout;",
        (0.0, 0.0, 120.0, 60.0),
    )];
    for r in 0..2 {
        let id = format!("r{r}");
        out.push(shape(
            &id,
            "t",
            row,
            (0.0, 30.0 * f64::from(r), 120.0, 30.0),
        ));
        for c in 0..3 {
            out.push(shape(
                &format!("c{r}{c}"),
                &id,
                &cell,
                (40.0 * f64::from(c), 0.0, 40.0, 30.0),
            ));
        }
    }
    out
}

#[test]
fn a_table_draws_its_row_and_column_lines() {
    let scene = scene_of(table_cells("none"));
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    // The outline, then one line between the rows and two between the columns.
    let lines: Vec<Rect> = items_of(&scene, "t")
        .iter()
        .filter(|i| i.fill.is_none())
        .filter_map(|i| i.path.bounds())
        .filter(|b| b.width < 1e-6 || b.height < 1e-6)
        .collect();
    let horizontal = lines
        .iter()
        .filter(|b| b.height < 1e-6 && b.width > 100.0)
        .count();
    let vertical = lines
        .iter()
        .filter(|b| b.width < 1e-6 && b.height > 50.0)
        .count();
    assert!(horizontal >= 1 && vertical >= 2, "{lines:?}");
    assert!(lines
        .iter()
        .any(|b| (b.y - 30.5).abs() < 1e-6 && b.height < 1e-6));
    assert!(lines
        .iter()
        .any(|b| (b.x - 40.5).abs() < 1e-6 && b.width < 1e-6));
}

#[test]
fn a_filled_table_cell_draws_the_lines_along_it_again() {
    let plain = scene_of(table_cells("none"));
    let filled = scene_of(table_cells("#ffcccc"));
    // The first cell has a neighbour to the right and one below.
    assert!(items_of(&plain, "c00").is_empty());
    let strokes = items_of(&filled, "c00")
        .iter()
        .filter(|i| i.stroke.is_some())
        .count();
    assert_eq!(strokes, 2);
    // The cell in the middle of the second row: above, left and right.
    let strokes = items_of(&filled, "c11")
        .iter()
        .filter(|i| i.stroke.is_some())
        .count();
    assert_eq!(strokes, 3);
}

#[test]
fn a_block_arrow_shape_on_a_vertex_paints_nothing_but_takes_room() {
    let scene = scene_of(vec![shape(
        "f",
        "1",
        "shape=flexArrow;",
        (0.0, 0.0, 80.0, 40.0),
    )]);
    assert!(scene.items.is_empty());
    let cell = &scene.cells[0];
    // Half a stroke, then half the arrow width and a stroke width.
    assert_eq!(cell.rect, Rect::new(-6.5, -6.5, 93.0, 53.0));
}

#[test]
fn edges_meet_the_perimeter_the_resolved_style_names() {
    let mut edge = element(
        "e",
        "1",
        ElementKind::Edge,
        "endArrow=none;startArrow=none;",
    );
    edge.source = Some("a".into());
    edge.target = Some("b".into());
    edge.geometry = Some(Geometry {
        relative: true,
        ..Geometry::default()
    });
    let scene = scene_of(vec![
        // The triangle token brings the triangle perimeter with it.
        shape("a", "1", "triangle;", (0.0, 0.0, 100.0, 100.0)),
        shape("b", "1", "", (300.0, 0.0, 100.0, 100.0)),
        edge,
    ]);
    assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    let line = items_of(&scene, "e")[0].path.bounds().unwrap();
    // The tip of the triangle is at the middle of its right side.
    assert!((line.x - 100.0).abs() < 1.0, "{line:?}");
    assert!((line.right() - 300.0).abs() < 1.0, "{line:?}");
}
