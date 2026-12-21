//! Every catalogue entry is something Diagrove draws, and search finds it.

use std::collections::HashSet;

use diagrove_geom::Point;
use diagrove_library::{catalogue, entry, search, search_in, Category, Entry, Template};
use diagrove_model::ElementKind;
use diagrove_replica::{Op, Place, Replica};
use diagrove_shapes::ShapeKind;
use diagrove_style::Style;
use diagrove_text::Fonts;

const PAGE: &str = "p";

/// A replica with one page holding `entry` dropped at (40, 40), as `a`.
fn dropped(entry: &Entry) -> Replica {
    let mut replica = Replica::new(1);
    replica
        .apply(Op::AddPage {
            key: Some(PAGE.into()),
            name: "Page-1".into(),
            index: 0,
        })
        .unwrap();
    replica
        .apply(Op::CreateElement {
            page: PAGE.into(),
            id: Some("a".into()),
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(entry.init_at(Point::new(40.0, 40.0))),
        })
        .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
    replica
}

#[test]
fn ids_are_unique_and_entries_are_grouped_by_category() {
    let mut seen = HashSet::new();
    for e in catalogue() {
        assert!(seen.insert(e.id), "{} repeats", e.id);
        assert_eq!(entry(e.id), Some(e));
        assert!(!e.name.is_empty());
        assert!(
            e.width >= 0.0 && e.height >= 0.0 && e.width + e.height > 0.0,
            "{}",
            e.id
        );
        let prefix = format!("{}.", e.category.title().to_lowercase());
        assert!(e.id.starts_with(&prefix), "{}", e.id);
    }
    let order: Vec<Category> = catalogue().iter().map(|e| e.category).collect();
    let mut grouped = order.clone();
    grouped.sort_by_key(|c| Category::ALL.iter().position(|a| a == c));
    assert_eq!(
        order, grouped,
        "categories are contiguous and in sidebar order"
    );
    let total: usize = Category::ALL.iter().map(|c| c.entries().count()).sum();
    assert_eq!(total, catalogue().len());
    assert_eq!(catalogue().len(), 39);
}

#[test]
fn every_style_round_trips_through_the_style_parser() {
    for e in catalogue() {
        let style = Style::parse(e.style);
        assert_eq!(style.to_string(), e.style, "{}", e.id);
        // And through a document: created, exported, imported.
        let replica = dropped(e);
        let file = diagrove_compat_drawio::export(replica.document());
        let back = diagrove_compat_drawio::import_str(&file).unwrap();
        let a = back.document.pages[0].get("a").unwrap();
        assert_eq!(a.style.to_string(), e.style, "{}", e.id);
        assert_eq!(a.label, e.label, "{}", e.id);
        assert_eq!(a.kind, e.kind());
    }
}

#[test]
fn every_entry_renders_without_a_placeholder_or_any_other_note() {
    let fonts = Fonts::bundled();
    for e in catalogue() {
        if e.kind() == ElementKind::Shape {
            let kind = ShapeKind::from_style(&Style::parse(e.style));
            assert!(
                !matches!(kind, ShapeKind::Unknown(_)),
                "{}: {kind:?} is not a shape Diagrove draws",
                e.id
            );
        }
        let replica = dropped(e);
        let page = replica.page(PAGE).unwrap();
        let scene = diagrove_scene::build(page, &fonts);
        assert!(
            scene.notes.is_empty(),
            "{}: {:?}",
            e.id,
            scene.notes.iter().map(|n| &n.message).collect::<Vec<_>>()
        );
        // The spacer is an empty, unpainted text cell: nothing to see by design.
        if e.id != "uml.spacer" {
            assert!(
                scene.items.iter().any(|i| i.element == "a"),
                "{}: nothing was drawn",
                e.id
            );
            assert!(
                scene.bounds.width > 0.0 || scene.bounds.height > 0.0,
                "{}",
                e.id
            );
        }
        let png = diagrove_render::to_png(
            &scene,
            diagrove_render::PngOptions {
                scale: 1.0,
                background: None,
            },
        );
        assert!(png.is_ok(), "{}", e.id);
    }
}

#[test]
fn an_entry_becomes_an_element_at_the_point() {
    let rect = entry("general.rectangle").unwrap();
    let init = rect.init_at(Point::new(100.0, 50.0));
    let g = init.geometry.as_ref().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (100.0, 50.0, 120.0, 60.0));
    assert_eq!(init.kind, ElementKind::Shape);
    assert_eq!(init.style, "rounded=0;whiteSpace=wrap;html=1;");
    assert!(init.visible && init.connectable && !init.collapsed);
    let centred = rect.init_centred(Point::new(100.0, 50.0));
    let g = centred.geometry.as_ref().unwrap();
    assert_eq!((g.x, g.y), (40.0, 20.0));

    // An edge of the edge template: bottom left to top right, sized geometry.
    let line = entry("general.directional-connector").unwrap();
    let init = line.init_at(Point::new(100.0, 50.0));
    let g = init.geometry.as_ref().unwrap();
    assert_eq!(init.kind, ElementKind::Edge);
    assert!(g.relative);
    assert_eq!(g.source_point, Some(Point::new(100.0, 100.0)));
    assert_eq!(g.target_point, Some(Point::new(150.0, 50.0)));
    assert_eq!((g.width, g.height), (50.0, 50.0));
    assert_eq!((init.source.as_ref(), init.target.as_ref()), (None, None));

    // A hand-built edge: no size in the geometry, the label placed at the source.
    let agg = entry("uml.aggregation").unwrap().init_at(Point::ZERO);
    let g = agg.geometry.as_ref().unwrap();
    assert_eq!((g.x, g.y), (-1.0, 3.0));
    assert!(matches!(
        entry("uml.aggregation").unwrap().template,
        Template::Edge { sized: false, .. }
    ));

    // The file draw.io would write for the same drop.
    let replica = dropped(line);
    let file = diagrove_compat_drawio::export(replica.document());
    assert!(
        file.contains("<mxGeometry width=\"50\" height=\"50\" relative=\"1\" as=\"geometry\"><mxPoint x=\"40\" y=\"90\" as=\"sourcePoint\"/><mxPoint x=\"90\" y=\"40\" as=\"targetPoint\"/></mxGeometry>"),
        "{file}"
    );
}

fn names(hits: &[&Entry]) -> Vec<&'static str> {
    hits.iter().map(|e| e.name).collect()
}

#[test]
fn search_matches_whole_words_prefixes_and_substrings_in_that_order() {
    // Whole word in the name first, then the name of another entry that has
    // the word, then keyword matches in catalogue order.
    let hits = names(&search("rectangle"));
    assert_eq!(&hits[..2], ["Rectangle", "Rounded Rectangle"]);

    // A prefix.
    let hits = names(&search("rect"));
    assert_eq!(&hits[..2], ["Rectangle", "Rounded Rectangle"]);
    assert_eq!(names(&search("cyl")), ["Cylinder"]);

    // A substring inside a word: "angle" is in rectangle and triangle.
    let hits = names(&search("angle"));
    assert_eq!(hits, ["Rectangle", "Triangle", "Rounded Rectangle"]);

    // Keywords only.
    assert_eq!(names(&search("database")), ["Cylinder"]);
    assert_eq!(names(&search("decision")), ["Diamond"]);
    assert_eq!(names(&search("usecase")), ["Use Case"]);

    // A whole-word keyword match ranks above a substring match in a name:
    // "data" is a keyword of Cylinder and only part of "database" elsewhere.
    assert_eq!(names(&search("data"))[0], "Cylinder");

    // The name outranks keywords: "text" names Text and Textbox, and is only
    // a keyword of nothing else that should come first.
    let hits = names(&search("text"));
    assert_eq!(&hits[..2], ["Text", "Textbox"]);

    // Case, punctuation and extra spaces do not matter.
    assert_eq!(names(&search("  ROUNDED,rect ")), ["Rounded Rectangle"]);
}

#[test]
fn every_word_of_the_query_must_match() {
    let hits = names(&search("dashed line"));
    assert_eq!(hits, ["Dashed Line"]);
    let hits = names(&search("uml aggregation"));
    assert_eq!(hits, ["Aggregation 1", "Aggregation 2"]);
    assert!(search("rectangle zebra").is_empty());
    assert!(search("").is_empty());
    assert!(search("   ").is_empty());
    assert!(search("qqqq").is_empty());

    // All connectors answer to "arrow" and "connector".
    let lines: Vec<&str> = Category::General
        .entries()
        .filter(|e| e.kind() == ElementKind::Edge)
        .map(|e| e.name)
        .collect();
    assert_eq!(lines.len(), 5);
    let hits = names(&search("arrows"));
    for line in &lines {
        assert!(hits.contains(line), "{line}");
    }
}

#[test]
fn every_entry_is_found_by_its_own_name_and_by_each_keyword() {
    for e in catalogue() {
        let by_name = search(e.name);
        assert!(by_name.iter().any(|h| h.id == e.id), "{}", e.id);
        // Among entries with exactly this name, it is in the first group.
        let same: Vec<&str> = catalogue()
            .iter()
            .filter(|o| o.name == e.name)
            .map(|o| o.id)
            .collect();
        let top: Vec<&str> = by_name.iter().take(same.len()).map(|h| h.id).collect();
        assert!(top.contains(&e.id), "{}: {top:?}", e.id);
        for word in e.keywords.split_whitespace() {
            assert!(
                search(word).iter().any(|h| h.id == e.id),
                "{} by {word:?}",
                e.id
            );
        }
    }
}

#[test]
fn search_in_a_category() {
    let uml: Vec<Entry> = Category::Uml.entries().copied().collect();
    let hits = search_in(&uml, "object");
    assert_eq!(names(&hits)[..2], ["Object", "Object"]);
    assert!(hits.iter().all(|e| e.category == Category::Uml));
    assert!(search_in(&uml, "cylinder").is_empty());
    assert!(Category::Basic.entries().next().is_none());
}
