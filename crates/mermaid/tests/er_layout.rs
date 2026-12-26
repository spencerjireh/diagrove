//! The ER diagram's layout against docs/specs/06-mermaid.md, "Roles (third round)"
//! and "Layout (third round)": the rules hold on written and generated diagrams, the
//! same source gives the same file, and a live block holds an ER diagram.

use diagrove_geom::Rect;
use diagrove_mermaid::structure::{Cardinality, Direction, Er};
use diagrove_mermaid::{live, render, Diagram, ROLE};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};
use proptest::prelude::*;

fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fn drawn(source: &str) -> (Er, Page) {
    let r = render(source, fonts()).unwrap_or_else(|e| panic!("{e}\n{source}"));
    match r.structure {
        Diagram::Er(e) => (e, r.page),
        _ => panic!("not an ER diagram"),
    }
}

fn file(page: Page) -> String {
    diagrove_compat_drawio::export(&Document {
        pages: vec![page],
        ..Document::default()
    })
}

fn role(e: &Element) -> Option<&str> {
    e.metadata
        .iter()
        .find(|(k, _)| k == ROLE)
        .map(|(_, v)| v.as_str())
}

/// A shape's bounds on the page.
fn bounds(page: &Page, e: &Element) -> Rect {
    let g = e.geometry.as_ref().expect("a shape has a geometry");
    let mut r = g.rect();
    let mut at = e.parent.as_deref().and_then(|p| page.get(p));
    while let Some(p) = at {
        if let Some(g) = &p.geometry {
            r = Rect::new(r.x + g.x, r.y + g.y, r.width, r.height);
        }
        at = p.parent.as_deref().and_then(|p| page.get(p));
    }
    r
}

/// The one element with `role`.
fn one<'a>(page: &'a Page, wanted: &str) -> &'a Element {
    let found: Vec<&Element> = page
        .elements()
        .iter()
        .filter(|e| role(e) == Some(wanted))
        .collect();
    assert_eq!(found.len(), 1, "role {wanted}");
    found[0]
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn contains(a: Rect, b: Rect) -> bool {
    a.x <= b.x && a.y <= b.y && a.x + a.width >= b.x + b.width && a.y + a.height >= b.y + b.height
}

/// How far the target is after the source in `direction`.
fn ahead(direction: Direction, a: Rect, b: Rect) -> f64 {
    match direction {
        Direction::TB => b.y - (a.y + a.height),
        Direction::BT => a.y - (b.y + b.height),
        Direction::LR => b.x - (a.x + a.width),
        Direction::RL => a.x - (b.x + b.width),
    }
}

fn width_of(text: &str, size: f64, bold: bool) -> f64 {
    fonts()
        .layout(
            text,
            &TextStyle {
                size,
                bold,
                italic: false,
            },
            None,
        )
        .width
}

/// Every guarantee of the contract that holds for any ER diagram. `acyclic` says that
/// no relationship is on a cycle, so each points in the diagram's direction.
fn check(d: &Er, page: &Page, acyclic: bool) {
    let elements = page.elements();
    assert_eq!(page.root.as_deref(), Some(elements[0].id.as_str()));
    assert_eq!(elements[1].parent.as_deref(), Some(elements[0].id.as_str()));
    let layer = elements[1].id.clone();
    for e in &elements[2..] {
        assert!(role(e).is_some(), "{} has no role", e.id);
    }
    let mut boxes: Vec<(&str, Rect)> = Vec::new();
    for entity in &d.entities {
        let e = one(page, &format!("entity:{}", entity.id));
        assert_eq!(e.label, entity.label);
        assert_eq!(e.parent.as_deref(), Some(layer.as_str()));
        let r = bounds(page, e);
        boxes.push((&entity.id, r));
        let font = e.style.f64("fontSize").unwrap();
        let bold = e.style.f64_or("fontStyle", 0.0) as u32 & 1 != 0;
        assert!(
            r.width >= width_of(&entity.label, font, bold),
            "{}",
            entity.label
        );
        let head = e.style.f64("startSize").unwrap();
        let mut last_bottom = r.y + head;
        for (i, a) in entity.attributes.iter().enumerate() {
            let ae = one(page, &format!("attribute:{}:{i}", entity.id));
            assert_eq!(ae.parent.as_deref(), Some(e.id.as_str()));
            let mut text = format!("{} {}", a.ty, a.name);
            if !a.keys.is_empty() {
                text.push_str(&format!(" {}", a.keys.join(",")));
            }
            if let Some(c) = &a.comment {
                text.push_str(&format!(" {c}"));
            }
            assert_eq!(ae.label, text);
            let ar = bounds(page, ae);
            assert!(contains(r, ar), "attribute {i} of {} inside", entity.id);
            assert!(ar.y >= last_bottom, "attribute {i} of {} below", entity.id);
            last_bottom = ar.y + ar.height;
            let needs = width_of(&text, ae.style.f64("fontSize").unwrap(), false);
            assert!(ar.width >= needs && r.width >= needs, "{text}");
        }
        assert_eq!(page.children(&e.id).count(), entity.attributes.len());
    }
    for (i, (ia, a)) in boxes.iter().enumerate() {
        for (ib, b) in &boxes[i + 1..] {
            assert!(!overlap(*a, *b), "{ia} {a:?} overlaps {ib} {b:?}");
        }
    }
    for (i, r) in d.relationships.iter().enumerate() {
        let e = one(page, &format!("relationship:{i}"));
        assert_eq!(e.kind, ElementKind::Edge);
        let from = one(page, &format!("entity:{}", r.from));
        let to = one(page, &format!("entity:{}", r.to));
        assert_eq!(e.source.as_deref(), Some(from.id.as_str()));
        assert_eq!(e.target.as_deref(), Some(to.id.as_str()));
        assert_eq!(e.label, r.label.clone().unwrap_or_default());
        let arrow = |c: Cardinality| match c {
            Cardinality::ExactlyOne => "ERmandOne",
            Cardinality::ZeroOrOne => "ERzeroToOne",
            Cardinality::OneOrMore => "ERoneToMany",
            Cardinality::ZeroOrMore => "ERzeroToMany",
        };
        assert_eq!(e.style.get("startArrow"), Some(arrow(r.from_cardinality)));
        assert_eq!(e.style.get("endArrow"), Some(arrow(r.to_cardinality)));
        assert_eq!(e.style.get("dashed") == Some("1"), !r.identifying);
        if acyclic && r.from != r.to {
            let gap = ahead(d.direction, bounds(page, from), bounds(page, to));
            assert!(
                gap > 0.0,
                "relationship {i} runs against {:?}: {gap}",
                d.direction
            );
        }
    }
}

const SHOP: &str = "erDiagram
    CUSTOMER ||--o{ ORDER : places
    ORDER ||--|{ LINE-ITEM : contains
    PRODUCT ||--o{ LINE-ITEM : \"is ordered in\"
    CUSTOMER }o..o| \"Loyalty Card\" : holds
    CUSTOMER[\"Customer\"] {
        string id PK
        string name
        string email UK \"login name\"
    }
    ORDER {
        int id PK
        string customer_id FK
    }
    LINE-ITEM {
        int order_id PK, FK
        int quantity
    }
    Lonely
";

#[test]
fn the_shop_in_every_direction() {
    for direction in ["TB", "BT", "LR", "RL"] {
        let source = SHOP.replacen('\n', &format!("\n    direction {direction}\n"), 1);
        let (d, page) = drawn(&source);
        check(&d, &page, true);
    }
}

#[test]
fn roles_labels_and_ends() {
    let (_, page) = drawn(SHOP);
    assert_eq!(one(&page, "entity:CUSTOMER").label, "Customer");
    assert_eq!(one(&page, "entity:Loyalty Card").label, "Loyalty Card");
    assert_eq!(
        one(&page, "attribute:CUSTOMER:2").label,
        "string email UK login name"
    );
    assert_eq!(
        one(&page, "attribute:LINE-ITEM:0").label,
        "int order_id PK,FK"
    );
    let places = one(&page, "relationship:0");
    assert_eq!(places.label, "places");
    assert_eq!(places.style.get("startArrow"), Some("ERmandOne"));
    assert_eq!(places.style.get("endArrow"), Some("ERzeroToMany"));
    assert_ne!(places.style.get("dashed"), Some("1"));
    let holds = one(&page, "relationship:3");
    assert_eq!(holds.style.get("startArrow"), Some("ERzeroToMany"));
    assert_eq!(holds.style.get("endArrow"), Some("ERzeroToOne"));
    assert_eq!(holds.style.get("dashed"), Some("1"));
    assert_eq!(
        one(&page, "relationship:1").style.get("endArrow"),
        Some("ERoneToMany")
    );
    assert!(one(&page, "entity:ORDER").style.has_token("swimlane"));
}

#[test]
fn the_source_style_is_drawn() {
    let (_, page) = drawn(
        "erDiagram\n  classDef hot fill:#ffe0e0,stroke:#c00,color:#300\n  A:::hot {\n    int id\n  }\n  B\n  style B fill:#0f0,stroke-width:3px\n",
    );
    let a = one(&page, "entity:A");
    assert_eq!(a.style.get("fillColor"), Some("#ffe0e0"));
    assert_eq!(a.style.get("strokeColor"), Some("#c00"));
    assert_eq!(a.style.get("fontColor"), Some("#300"));
    assert_eq!(
        one(&page, "attribute:A:0").style.get("fontColor"),
        Some("#300")
    );
    let b = one(&page, "entity:B");
    assert_eq!(b.style.get("fillColor"), Some("#0f0"));
    assert_eq!(b.style.get("strokeWidth"), Some("3"));
}

#[test]
fn cycles_self_relationships_and_repeats_are_drawn() {
    let (d, page) = drawn(
        "erDiagram\n  A ||--o{ B : x\n  B ||--o{ C : y\n  C ||--o{ A : z\n  A ||--o| A : parent\n  A }|..|{ B\n  A ||--o{ B : x\n",
    );
    check(&d, &page, false);
    assert_eq!(d.relationships.len(), 6);
    let (d, page) = drawn("erDiagram\n");
    check(&d, &page, true);
    assert_eq!(page.elements().len(), 2);
}

#[test]
fn the_same_source_gives_the_same_file() {
    let first = file(drawn(SHOP).1);
    for _ in 0..3 {
        assert_eq!(file(drawn(SHOP).1), first);
    }
    let read = diagrove_compat_drawio::import_str(&first).unwrap().document;
    assert_eq!(
        read.pages[0].elements().len(),
        drawn(SHOP).1.elements().len()
    );
    for e in read.pages[0].elements().iter().skip(2) {
        assert!(role(e).is_some(), "{} lost its role", e.id);
    }
}

#[test]
fn a_live_block_holds_an_er_diagram() {
    let natural = live::check(SHOP).unwrap();
    assert!(natural.width > 0.0 && natural.height > 0.0);
    let generated = drawn(SHOP).1.elements().len() - 2;
    for (w, h) in [
        (natural.width, natural.height),
        (natural.width * 2.0, natural.height / 3.0),
        (10.0, 10.0),
    ] {
        let mut page = Page::new("p".into(), "Page-1".into());
        page.root = Some("0".into());
        let plain = |id: &str, parent: Option<&str>, kind| Element {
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
        page.push(plain("0", None, ElementKind::Structural));
        page.push(plain("1", Some("0"), ElementKind::Structural));
        page.push(Element {
            label: SHOP.to_owned(),
            style: Style::parse("fillColor=none;strokeColor=none;"),
            metadata: vec![(ROLE.to_owned(), live::BLOCK.to_owned())],
            geometry: Some(Geometry {
                x: 100.0,
                y: 50.0,
                width: w,
                height: h,
                ..Geometry::default()
            }),
            ..plain("block", Some("1"), ElementKind::Shape)
        });
        let expanded = live::expand(&page);
        assert_eq!(expanded.owner.len(), generated, "{w} by {h}");
        let text = file(page.clone());
        let read = diagrove_compat_drawio::import_str(&text).unwrap().document;
        let ids: Vec<&str> = read.pages[0]
            .elements()
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["0", "1", "block"]);
        assert_eq!(read.pages[0].get("block").unwrap().label, SHOP);
    }
}

/// A generated ER diagram: entities with attributes and relationships that only run
/// from an earlier entity to a later one, so none is on a cycle.
fn diagram() -> impl Strategy<Value = String> {
    (
        prop::sample::select(vec!["TB", "BT", "LR", "RL"]),
        prop::collection::vec(
            prop::collection::vec((0..4usize, 0..3usize, any::<bool>()), 0..5),
            1..7,
        ),
        prop::collection::vec(
            (
                0..7usize,
                0..7usize,
                0..4usize,
                0..4usize,
                any::<bool>(),
                any::<bool>(),
            ),
            0..10,
        ),
    )
        .prop_map(|(direction, entities, relationships)| {
            let n = entities.len();
            let mut s = format!("erDiagram\n  direction {direction}\n");
            for (i, attributes) in entities.iter().enumerate() {
                if attributes.is_empty() {
                    s.push_str(&format!("  \"Entity {i}\"\n"));
                    continue;
                }
                s.push_str(&format!("  \"Entity {i}\" {{\n"));
                for (j, (keys, words, comment)) in attributes.iter().enumerate() {
                    let keys = ["", " PK", " FK", " PK, FK"][*keys];
                    let comment = if *comment {
                        format!(" \"comment{}\"", " more".repeat(*words))
                    } else {
                        String::new()
                    };
                    s.push_str(&format!("    string field{j}{keys}{comment}\n"));
                }
                s.push_str("  }\n");
            }
            let left = ["||", "|o", "}|", "}o"];
            let right = ["||", "o|", "|{", "o{"];
            for (a, b, l, r, identifying, label) in relationships {
                let (a, b) = (a % n, b % n);
                if a == b {
                    continue;
                }
                let (a, b) = (a.min(b), a.max(b));
                let line = if identifying { "--" } else { ".." };
                let label = if label { " : relates to" } else { "" };
                s.push_str(&format!(
                    "  \"Entity {a}\" {}{line}{} \"Entity {b}\"{label}\n",
                    left[l], right[r]
                ));
            }
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(150))]

    #[test]
    fn the_rules_hold_on_generated_diagrams(source in diagram()) {
        let (d, page) = drawn(&source);
        check(&d, &page, true);
        prop_assert_eq!(file(page), file(drawn(&source).1));
    }
}
