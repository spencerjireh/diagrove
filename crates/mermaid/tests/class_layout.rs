//! The class diagram's layout against docs/specs/06-mermaid.md, "Roles (third round)"
//! and "Layout (third round)": the rules hold on written and generated diagrams, the
//! same source gives the same file, and a live block holds a class diagram.

use diagrove_geom::Rect;
use diagrove_mermaid::structure::{
    Class, Classifier, Direction, MemberKind, RelationEnd, RelationLine,
};
use diagrove_mermaid::{live, render, Diagram, ROLE};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};
use proptest::prelude::*;

fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fn drawn(source: &str) -> (Class, Page) {
    let r = render(source, fonts()).unwrap_or_else(|e| panic!("{e}\n{source}"));
    match r.structure {
        Diagram::Class(c) => (c, r.page),
        _ => panic!("not a class diagram"),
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

fn all<'a>(page: &'a Page, wanted: &str) -> Vec<&'a Element> {
    page.elements()
        .iter()
        .filter(|e| role(e) == Some(wanted))
        .collect()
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

fn width_of(text: &str, size: f64, bold: bool, italic: bool) -> f64 {
    fonts()
        .layout(text, &TextStyle { size, bold, italic }, None)
        .width
}

/// Every guarantee of the contract that holds for any class diagram. `acyclic` says
/// that no relation is on a cycle, so each points in the diagram's direction.
fn check(c: &Class, page: &Page, acyclic: bool) {
    // The page: a root, one layer, and generated elements that each carry a role.
    let elements = page.elements();
    assert_eq!(page.root.as_deref(), Some(elements[0].id.as_str()));
    assert_eq!(elements[1].parent.as_deref(), Some(elements[0].id.as_str()));
    let layer = elements[1].id.clone();
    for e in &elements[2..] {
        assert!(role(e).is_some(), "{} has no role", e.id);
        assert_ne!(e.kind, ElementKind::Structural);
    }

    let mut boxes: Vec<(String, Rect)> = Vec::new();
    for class in &c.classes {
        let e = one(page, &format!("class:{}", class.id));
        let r = bounds(page, e);
        boxes.push((format!("class:{}", class.id), r));
        assert!(e.style.has_token("swimlane"), "{}", e.style);
        let mut label = String::new();
        for a in &class.annotations {
            label.push_str(&format!("\u{ab}{a}\u{bb}\n"));
        }
        label.push_str(&class.label);
        assert_eq!(e.label, label);
        let font = e.style.f64("fontSize").unwrap();
        let bold = e.style.f64_or("fontStyle", 0.0) as u32 & 1 != 0;
        assert!(r.width >= width_of(&label, font, bold, false), "{label}");
        let head = e.style.f64("startSize").unwrap();
        let label_height = fonts()
            .layout(
                &label,
                &TextStyle {
                    size: font,
                    bold,
                    italic: false,
                },
                None,
            )
            .height;
        assert!(head >= label_height, "the head holds the label");

        // The parent: the namespace's container, else the layer.
        match &class.namespace {
            Some(n) => {
                let ns = one(page, &format!("namespace:{n}"));
                assert_eq!(e.parent.as_deref(), Some(ns.id.as_str()));
                assert!(contains(bounds(page, ns), r));
            }
            None => assert_eq!(e.parent.as_deref(), Some(layer.as_str())),
        }

        // Members: children, inside, below the label, attributes then methods, each
        // group in source order, one below the other.
        let mut last_bottom = r.y + head;
        for kind in [MemberKind::Attribute, MemberKind::Method] {
            for (i, m) in class.members.iter().enumerate() {
                if m.kind != kind {
                    continue;
                }
                let me = one(page, &format!("member:{}:{i}", class.id));
                assert_eq!(me.parent.as_deref(), Some(e.id.as_str()));
                let text = match &m.visibility {
                    Some(v) => format!("{v}{}", m.text),
                    None => m.text.clone(),
                };
                assert_eq!(me.label, text);
                let mr = bounds(page, me);
                assert!(contains(r, mr), "member {i} of {} inside", class.id);
                assert!(mr.y >= last_bottom, "member {i} of {} below", class.id);
                last_bottom = mr.y + mr.height;
                let bits = me.style.f64_or("fontStyle", 0.0) as u32;
                assert_eq!(bits & 2 != 0, m.classifier == Some(Classifier::Abstract));
                assert_eq!(bits & 4 != 0, m.classifier == Some(Classifier::Static));
                let size = me.style.f64("fontSize").unwrap();
                let needs = width_of(&text, size, false, bits & 2 != 0);
                assert!(mr.width >= needs && r.width >= needs, "{text}");
            }
        }
        // Whatever else is in the box is a part of it.
        for child in page.children(&e.id) {
            let child_role = role(child).unwrap();
            assert!(
                child_role.starts_with(&format!("member:{}:", class.id))
                    || child_role == format!("part:class:{}", class.id),
                "{child_role}"
            );
            assert!(contains(r, bounds(page, child)));
        }
    }
    for n in &c.namespaces {
        let e = one(page, &format!("namespace:{}", n.id));
        assert_eq!(e.label, n.id);
        assert_eq!(e.parent.as_deref(), Some(layer.as_str()));
        boxes.push((format!("namespace:{}", n.id), bounds(page, e)));
    }
    for (i, note) in c.notes.iter().enumerate() {
        let e = one(page, &format!("note:{i}"));
        assert_eq!(e.label, note.text);
        let r = bounds(page, e);
        boxes.push((format!("note:{i}"), r));
        assert!(r.width >= width_of(&note.text, e.style.f64("fontSize").unwrap(), false, false));
        let links = all(page, &format!("part:note:{i}"));
        match &note.for_class {
            Some(class) => {
                assert_eq!(links.len(), 1);
                let link = links[0];
                assert_eq!(link.kind, ElementKind::Edge);
                let class = one(page, &format!("class:{class}"));
                let ends = [link.source.as_deref(), link.target.as_deref()];
                assert!(ends.contains(&Some(e.id.as_str())));
                assert!(ends.contains(&Some(class.id.as_str())));
            }
            None => assert!(links.is_empty()),
        }
    }

    // No two boxes overlap unless one is a namespace that holds the other.
    for (i, (ra, a)) in boxes.iter().enumerate() {
        for (rb, b) in &boxes[i + 1..] {
            if !overlap(*a, *b) {
                continue;
            }
            let holds = |outer: &str, inner: &str| {
                outer.strip_prefix("namespace:").is_some_and(|n| {
                    inner.strip_prefix("class:").is_some_and(|id| {
                        c.classes
                            .iter()
                            .any(|k| k.id == id && k.namespace.as_deref() == Some(n))
                    })
                })
            };
            assert!(
                (holds(ra, rb) && contains(*a, *b)) || (holds(rb, ra) && contains(*b, *a)),
                "{ra} {a:?} overlaps {rb} {b:?}"
            );
        }
    }

    for (i, r) in c.relations.iter().enumerate() {
        let e = one(page, &format!("relation:{i}"));
        assert_eq!(e.kind, ElementKind::Edge);
        let from = one(page, &format!("class:{}", r.from));
        let to = one(page, &format!("class:{}", r.to));
        assert_eq!(e.source.as_deref(), Some(from.id.as_str()));
        assert_eq!(e.target.as_deref(), Some(to.id.as_str()));
        assert_eq!(e.label, r.label.clone().unwrap_or_default());
        let arrow = |end: RelationEnd| match end {
            RelationEnd::None => ("none", None),
            RelationEnd::Extension => ("block", Some("0")),
            RelationEnd::Composition => ("diamondThin", Some("1")),
            RelationEnd::Aggregation => ("diamondThin", Some("0")),
            RelationEnd::Dependency => ("open", None),
            RelationEnd::Lollipop => ("oval", Some("0")),
        };
        for (end, arrow_key, fill_key) in [
            (r.from_end, "startArrow", "startFill"),
            (r.to_end, "endArrow", "endFill"),
        ] {
            let (name, fill) = arrow(end);
            assert_eq!(e.style.get(arrow_key), Some(name), "relation {i}");
            if let Some(fill) = fill {
                assert_eq!(e.style.get(fill_key), Some(fill), "relation {i}");
            }
        }
        assert_eq!(
            e.style.get("dashed") == Some("1"),
            r.line == RelationLine::Dotted
        );
        if acyclic && r.from != r.to {
            let gap = ahead(c.direction, bounds(page, from), bounds(page, to));
            assert!(
                gap > 0.0,
                "relation {i} runs against {:?}: {gap}",
                c.direction
            );
        }
        // Its cardinalities are parts of it.
        let texts: Vec<&str> = all(page, &format!("part:relation:{i}"))
            .iter()
            .map(|p| p.label.as_str())
            .collect();
        let expected: Vec<&str> = [&r.from_cardinality, &r.to_cardinality]
            .into_iter()
            .filter_map(|c| c.as_deref())
            .filter(|c| !c.is_empty())
            .collect();
        assert_eq!(texts, expected);
    }
}

const ZOO: &str = "classDiagram
    namespace Zoo {
        class Animal {
            <<abstract>>
            +int age
            +isMammal() bool
            #List~String~ nicknames
            +mate()*
            +count()$ int
        }
        class Duck {
            +String beakColor
            +swim()
        }
    }
    namespace Empty {
    }
    class Flyer {
        <<interface>>
        +fly()
    }
    class Pond~T~
    class Keeper[\"Zoo keeper\"]
    Animal <|-- Duck
    Flyer <|.. Duck : implements
    Pond \"1\" o-- \"*\" Duck : holds
    Keeper --> Animal : feeds
    Keeper ..> Pond
    Keeper --* Flyer
    Keeper --() Pond
    note for Duck \"can fly<br>can swim\"
    note \"All ages in years\"
";

#[test]
fn the_zoo_in_every_direction() {
    for direction in ["TB", "BT", "LR", "RL"] {
        let source = ZOO.replacen('\n', &format!("\n    direction {direction}\n"), 1);
        let (c, page) = drawn(&source);
        check(&c, &page, true);
    }
}

#[test]
fn roles_and_labels() {
    let (_, page) = drawn(ZOO);
    assert_eq!(
        one(&page, "class:Animal").label,
        "\u{ab}abstract\u{bb}\nAnimal"
    );
    assert_eq!(one(&page, "class:Pond").label, "Pond<T>");
    assert_eq!(one(&page, "class:Keeper").label, "Zoo keeper");
    assert_eq!(
        one(&page, "member:Animal:2").label,
        "#List<String> nicknames"
    );
    assert_eq!(one(&page, "member:Animal:3").label, "+mate()");
    assert_eq!(one(&page, "relation:1").label, "implements");
    assert_eq!(one(&page, "note:0").label, "can fly\ncan swim");
    assert_eq!(one(&page, "namespace:Empty").label, "Empty");
    // The line between attributes and methods is a part of the class.
    let animal = one(&page, "class:Animal");
    let parts = all(&page, "part:class:Animal");
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].parent.as_deref(), Some(animal.id.as_str()));
    assert!(parts[0].style.has_token("line"));
    // It lies between the last attribute and the first method.
    let line = bounds(&page, parts[0]);
    let attribute = bounds(&page, one(&page, "member:Animal:2"));
    let method = bounds(&page, one(&page, "member:Animal:1"));
    assert!(attribute.y + attribute.height <= line.y && line.y + line.height <= method.y);
    // A class with one kind of member has no such line.
    assert!(all(&page, "part:class:Flyer").is_empty());
}

#[test]
fn the_source_style_is_drawn() {
    let (_, page) = drawn(
        "classDiagram\n  classDef hot fill:#ffe0e0,stroke:#c00,color:#300,stroke-width:3px\n  class A:::hot {\n    +x\n  }\n  class B\n  style B fill:#0f0,stroke-dasharray:4 2\n",
    );
    let a = one(&page, "class:A");
    assert_eq!(a.style.get("fillColor"), Some("#ffe0e0"));
    assert_eq!(a.style.get("strokeColor"), Some("#c00"));
    assert_eq!(a.style.get("fontColor"), Some("#300"));
    assert_eq!(a.style.get("strokeWidth"), Some("3"));
    assert_eq!(
        one(&page, "member:A:0").style.get("fontColor"),
        Some("#300")
    );
    let b = one(&page, "class:B");
    assert_eq!(b.style.get("fillColor"), Some("#0f0"));
    assert_eq!(b.style.get("dashed"), Some("1"));
}

#[test]
fn cycles_self_relations_and_repeats_are_drawn() {
    let (c, page) = drawn(
        "classDiagram\n  A --> B\n  B --> C\n  C --> A\n  A --> A : self\n  A --> B\n  A \"1\" <|--|> \"2\" B\n  note for A \"n\"\n  note for A \"m\"\n",
    );
    check(&c, &page, false);
    assert_eq!(c.relations.len(), 6);
}

#[test]
fn an_empty_diagram_and_lonely_things() {
    let (c, page) = drawn("classDiagram\n");
    check(&c, &page, true);
    assert_eq!(page.elements().len(), 2);
    let (c, page) =
        drawn("classDiagram\n  class A\n  namespace N {\n  }\n  note \"alone\"\n  class B[\"\"]\n");
    check(&c, &page, true);
}

#[test]
fn the_same_source_gives_the_same_file() {
    let first = file(drawn(ZOO).1);
    for _ in 0..3 {
        assert_eq!(file(drawn(ZOO).1), first);
    }
    // The file reads back as the same page.
    let read = diagrove_compat_drawio::import_str(&first).unwrap().document;
    assert_eq!(read.pages.len(), 1);
    assert_eq!(
        read.pages[0].elements().len(),
        drawn(ZOO).1.elements().len()
    );
    for e in read.pages[0].elements().iter().skip(2) {
        assert!(role(e).is_some(), "{} lost its role", e.id);
    }
}

#[test]
fn a_live_block_holds_a_class_diagram() {
    let natural = live::check(ZOO).unwrap();
    assert!(natural.width > 0.0 && natural.height > 0.0);
    let generated = drawn(ZOO).1.elements().len() - 2;
    for (w, h) in [
        (natural.width, natural.height),
        (natural.width / 2.0, natural.height * 3.0),
        (40.0, 30.0),
        (0.0, 0.0),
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
            label: ZOO.to_owned(),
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
        assert!(expanded.owner.values().all(|b| b == "block"));
        for e in expanded.page.elements() {
            if expanded.owner.contains_key(&e.id) {
                let r = role(e).unwrap();
                assert!(r != live::ERROR, "refused in a block");
            }
        }
        // The file form writes and reads back to the block alone.
        let text = file(page.clone());
        let read = diagrove_compat_drawio::import_str(&text).unwrap().document;
        let ids: Vec<&str> = read.pages[0]
            .elements()
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["0", "1", "block"]);
        assert_eq!(read.pages[0].get("block").unwrap().label, ZOO);
    }
}

/// A generated class diagram: classes with members, namespaces, relations that only
/// run from an earlier class to a later one (so none is on a cycle), and notes.
fn diagram() -> impl Strategy<Value = String> {
    let class = (
        prop::collection::vec((0..4usize, 0..3usize, any::<bool>(), 0..3usize), 0..5),
        prop::option::of(0..2usize),
        0..3usize,
    );
    (
        prop::sample::select(vec!["TB", "BT", "LR", "RL"]),
        prop::collection::vec(class, 1..7),
        prop::collection::vec(
            (0..7usize, 0..7usize, 0..8usize, any::<bool>(), 0..3usize),
            0..10,
        ),
        prop::collection::vec(prop::option::of(0..7usize), 0..3),
    )
        .prop_map(|(direction, classes, relations, notes)| {
            let n = classes.len();
            let mut s = format!("classDiagram\n  direction {direction}\n");
            let mut by_ns: [Vec<String>; 2] = [Vec::new(), Vec::new()];
            let mut top = String::new();
            for (i, (members, ns, annotations)) in classes.iter().enumerate() {
                let mut body = format!("class C{i} {{\n");
                for a in 0..*annotations {
                    body.push_str(&format!("<<kind{a}>>\n"));
                }
                for (j, (visibility, words, method, mark)) in members.iter().enumerate() {
                    let v = ["+", "-", "#", ""][*visibility];
                    let name = format!("member{j}{}", " word".repeat(*words));
                    let tail = if *method { "()" } else { "" };
                    let mark = ["", "*", "$"][*mark];
                    body.push_str(&format!("{v}{name}{tail}{mark}\n"));
                }
                body.push_str("}\n");
                match ns {
                    Some(k) => by_ns[*k].push(body),
                    None => top.push_str(&body),
                }
            }
            for (k, bodies) in by_ns.iter().enumerate() {
                if !bodies.is_empty() {
                    s.push_str(&format!("namespace N{k} {{\n{}}}\n", bodies.concat()));
                }
            }
            s.push_str(&top);
            let links = ["<|--", "--|>", "*--", "--o", "-->", "..>", "--", "()--"];
            for (a, b, link, label, cards) in relations {
                let (a, b) = (a % n, b % n);
                if a == b {
                    continue;
                }
                let (a, b) = (a.min(b), a.max(b));
                let (left, right) = [("", ""), ("\"1\" ", ""), ("\"1\" ", "\"0..*\" ")][cards];
                let label = if label { " : uses it" } else { "" };
                s.push_str(&format!("C{a} {left}{} {right}C{b}{label}\n", links[link]));
            }
            for (i, note) in notes.iter().enumerate() {
                match note {
                    Some(c) => s.push_str(&format!("note for C{} \"note {i}<br>more\"\n", c % n)),
                    None => s.push_str(&format!("note \"free note {i}\"\n")),
                }
            }
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(150))]

    #[test]
    fn the_rules_hold_on_generated_diagrams(source in diagram()) {
        let (c, page) = drawn(&source);
        check(&c, &page, true);
        prop_assert_eq!(file(page), file(drawn(&source).1));
    }
}
