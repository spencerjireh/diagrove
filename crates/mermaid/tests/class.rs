//! The class diagram parser against docs/specs/06-mermaid.md, "Structure: class
//! diagram", "Common to the three" and "Bad source". Every source here is written for
//! this project.

use std::time::{Duration, Instant};

use diagrove_mermaid::structure::{
    Class, ClassBox, Classifier, Direction, Member, MemberKind, Relation, RelationEnd, RelationLine,
};
use diagrove_mermaid::{structure, Diagram, Error, ErrorKind};
use proptest::prelude::*;

fn class(source: &str) -> Class {
    match structure(source) {
        Ok(Diagram::Class(c)) => c,
        Ok(_) => panic!("not a class diagram: {source}"),
        Err(e) => panic!("{e}\n{source}"),
    }
}

fn refused(source: &str) -> Error {
    match structure(source) {
        Err(e) => e,
        Ok(_) => panic!("accepted: {source}"),
    }
}

fn parse_error(source: &str, line: usize) {
    let e = refused(source);
    assert_eq!((e.kind, e.line), (ErrorKind::Parse, line), "{e}\n{source}");
}

fn unsupported(source: &str, line: usize) {
    let e = refused(source);
    assert_eq!(
        (e.kind, e.line),
        (ErrorKind::Unsupported, line),
        "{e}\n{source}"
    );
}

fn ids(c: &Class) -> Vec<&str> {
    c.classes.iter().map(|c| c.id.as_str()).collect()
}

fn the<'a>(c: &'a Class, id: &str) -> &'a ClassBox {
    c.classes
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("no class {id}"))
}

fn only_relation(source: &str) -> Relation {
    let c = class(source);
    assert_eq!(c.relations.len(), 1, "{source}");
    c.relations[0].clone()
}

fn member(text: &str) -> Member {
    let c = class(&format!("classDiagram\n  class A {{\n    {text}\n  }}\n"));
    assert_eq!(c.classes[0].members.len(), 1, "{text}");
    c.classes[0].members[0].clone()
}

#[test]
fn both_headers_and_an_empty_diagram() {
    for header in ["classDiagram", "classDiagram-v2", "  classDiagram  "] {
        let c = class(&format!("{header}\n"));
        assert_eq!(c.direction, Direction::TB);
        assert!(c.classes.is_empty() && c.relations.is_empty());
        assert!(c.namespaces.is_empty() && c.notes.is_empty());
    }
    parse_error("classDiagram A --> B\n", 1);
}

#[test]
fn direction() {
    for (word, d) in [
        ("TB", Direction::TB),
        ("TD", Direction::TB),
        ("BT", Direction::BT),
        ("LR", Direction::LR),
        ("RL", Direction::RL),
    ] {
        let c = class(&format!("classDiagram\n  direction {word}\n  class A\n"));
        assert_eq!(c.direction, d);
    }
    let c = class("classDiagram\n direction LR\n class A\n direction BT\n");
    assert_eq!(c.direction, Direction::BT);
    parse_error("classDiagram\n direction XY\n", 2);
    parse_error("classDiagram\n class A\n direction\n", 3);
}

#[test]
fn classes_in_order_of_first_appearance() {
    let c = class(
        "classDiagram\n  B --> C\n  class A\n  D : +int x\n  <<interface>> E\n  note for F \"t\"\n  A --> B\n",
    );
    assert_eq!(ids(&c), ["B", "C", "A", "D", "E", "F"]);
}

#[test]
fn ids_labels_and_generics() {
    let c = class(
        "classDiagram\n  class Animal[\"A living thing\"]\n  class List~int~\n  class Map~K, List~V~~\n  class Plain\n  class Web-Page\n  class com.example.Thing\n  class Entité\n",
    );
    assert_eq!(the(&c, "Animal").label, "A living thing");
    assert_eq!(the(&c, "List").label, "List<int>");
    assert_eq!(the(&c, "Map").label, "Map<K, List<V>>");
    assert_eq!(the(&c, "Plain").label, "Plain");
    assert_eq!(the(&c, "Web-Page").label, "Web-Page");
    assert_eq!(the(&c, "com.example.Thing").label, "com.example.Thing");
    assert_eq!(the(&c, "Entité").label, "Entité");
    // A generic part at an end of a relation names the same class.
    let c = class("classDiagram\n  Box~T~ --> Item\n  class Box\n");
    assert_eq!(ids(&c), ["Box", "Item"]);
    assert_eq!(the(&c, "Box").label, "Box<T>");
    // Text rules for the label.
    let c = class("classDiagram\n  class A[\"one<br>two #quot;x#quot;\"]\n");
    assert_eq!(c.classes[0].label, "one\ntwo \"x\"");
    parse_error("classDiagram\n  class A~T\n", 2);
    parse_error("classDiagram\n  class A[label]\n", 2);
    parse_error("classDiagram\n  class\n", 2);
}

#[test]
fn members_from_bodies_and_statements() {
    let c = class(
        "classDiagram\n  class A {\n    +int x\n    -run() void\n  }\n  A : #String name\n  A : ~close()\n  B : size\n",
    );
    let a = the(&c, "A");
    let shown: Vec<(MemberKind, Option<&str>, &str)> = a
        .members
        .iter()
        .map(|m| (m.kind, m.visibility.as_deref(), m.text.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            (MemberKind::Attribute, Some("+"), "int x"),
            (MemberKind::Method, Some("-"), "run() void"),
            (MemberKind::Attribute, Some("#"), "String name"),
            (MemberKind::Method, Some("~"), "close()"),
        ]
    );
    let b = the(&c, "B");
    assert_eq!(b.members[0].visibility, None);
    assert_eq!(b.members[0].text, "size");
    // A body on one line, an empty body, and two bodies for one class.
    let c = class("classDiagram\n  class A { +x }\n  class B {}\n  class A {\n +y()\n }\n");
    assert_eq!(the(&c, "A").members.len(), 2);
    assert!(the(&c, "B").members.is_empty());
}

#[test]
fn member_classifiers_and_generics() {
    let m = member("+draw()*");
    assert_eq!(
        (m.text.as_str(), m.classifier),
        ("draw()", Some(Classifier::Abstract))
    );
    let m = member("+count()$ int");
    assert_eq!(
        (m.text.as_str(), m.classifier),
        ("count() int", Some(Classifier::Static))
    );
    let m = member("+area() double*");
    assert_eq!(
        (m.text.as_str(), m.classifier),
        ("area() double", Some(Classifier::Abstract))
    );
    let m = member("-int total$");
    assert_eq!(
        (m.kind, m.text.as_str(), m.classifier),
        (MemberKind::Attribute, "int total", Some(Classifier::Static))
    );
    let m = member("name");
    assert_eq!((m.visibility, m.classifier), (None, None));
    let m = member("+List~int~ items");
    assert_eq!(m.text, "List<int> items");
    let m = member("+get(Map~K, List~V~~ m) List~V~");
    assert_eq!(m.text, "get(Map<K, List<V>> m) List<V>");
    assert_eq!(m.kind, MemberKind::Method);
    let m = member("~List~int~ hidden");
    assert_eq!(
        (m.visibility.as_deref(), m.text.as_str()),
        (Some("~"), "List<int> hidden")
    );
    let m = member("+   spaced   ");
    assert_eq!(m.text, "spaced");
}

#[test]
fn annotations() {
    let c = class(
        "classDiagram\n  class Shape {\n    <<interface>>\n    << service >>\n    +draw()\n  }\n  <<enumeration>> Color\n  <<abstract>> Shape\n",
    );
    assert_eq!(
        the(&c, "Shape").annotations,
        ["interface", "service", "abstract"]
    );
    assert_eq!(the(&c, "Shape").members.len(), 1);
    assert_eq!(the(&c, "Color").annotations, ["enumeration"]);
    parse_error("classDiagram\n  <<interface Shape\n", 2);
    parse_error("classDiagram\n  <<interface>>\n", 2);
}

#[test]
fn relation_ends_and_lines() {
    use RelationEnd::*;
    for (link, from_end, to_end, line) in [
        ("<|--", Extension, None, RelationLine::Solid),
        ("--|>", None, Extension, RelationLine::Solid),
        ("*--", Composition, None, RelationLine::Solid),
        ("--*", None, Composition, RelationLine::Solid),
        ("o--", Aggregation, None, RelationLine::Solid),
        ("--o", None, Aggregation, RelationLine::Solid),
        ("<--", Dependency, None, RelationLine::Solid),
        ("-->", None, Dependency, RelationLine::Solid),
        ("()--", Lollipop, None, RelationLine::Solid),
        ("--()", None, Lollipop, RelationLine::Solid),
        ("--", None, None, RelationLine::Solid),
        ("..", None, None, RelationLine::Dotted),
        ("..>", None, Dependency, RelationLine::Dotted),
        ("<..", Dependency, None, RelationLine::Dotted),
        ("..|>", None, Extension, RelationLine::Dotted),
        ("<|..", Extension, None, RelationLine::Dotted),
        ("<|--|>", Extension, Extension, RelationLine::Solid),
        ("*--o", Composition, Aggregation, RelationLine::Solid),
        ("<-->", Dependency, Dependency, RelationLine::Solid),
        ("o..*", Aggregation, Composition, RelationLine::Dotted),
    ] {
        let r = only_relation(&format!("classDiagram\n  A {link} B\n"));
        assert_eq!((r.from.as_str(), r.to.as_str()), ("A", "B"), "{link}");
        assert_eq!(
            (r.from_end, r.to_end, r.line),
            (from_end, to_end, line),
            "{link}"
        );
        assert_eq!(
            (r.from_cardinality, r.to_cardinality, r.label),
            (Option::None, Option::None, Option::None)
        );
    }
    // Without blanks; a name may start or end with `o`.
    let r = only_relation("classDiagram\n  Foo<|--Bar\n");
    assert_eq!(
        (r.from.as_str(), r.to.as_str(), r.from_end),
        ("Foo", "Bar", Extension)
    );
    let r = only_relation("classDiagram\n  Zoo--Owner\n");
    assert_eq!(
        (r.from.as_str(), r.to.as_str(), r.from_end, r.to_end),
        ("Zoo", "Owner", None, None)
    );
}

#[test]
fn cardinalities_and_labels() {
    let r = only_relation("classDiagram\n  A \"1\" --> \"*\" B : owns many\n");
    assert_eq!(r.from_cardinality.as_deref(), Some("1"));
    assert_eq!(r.to_cardinality.as_deref(), Some("*"));
    assert_eq!(r.label.as_deref(), Some("owns many"));
    assert_eq!(r.to_end, RelationEnd::Dependency);
    let r = only_relation("classDiagram\n  A \"0..1\" o-- B\n");
    assert_eq!(r.from_cardinality.as_deref(), Some("0..1"));
    assert_eq!(
        (r.to_cardinality, r.from_end),
        (None, RelationEnd::Aggregation)
    );
    let r = only_relation("classDiagram\n  A --o \"many\" B:has<br>some\n");
    assert_eq!(r.to_cardinality.as_deref(), Some("many"));
    assert_eq!(r.to_end, RelationEnd::Aggregation);
    assert_eq!(r.label.as_deref(), Some("has\nsome"));
    let r = only_relation("classDiagram\n  A -- B : \"quoted\"\n");
    assert_eq!(r.label.as_deref(), Some("quoted"));
    let r = only_relation("classDiagram\n  A -- B : \n");
    assert_eq!(r.label, None);
    let r = only_relation("classDiagram\n  A \"\" -- \"\" B\n");
    assert_eq!((r.from_cardinality, r.to_cardinality), (None, None));
    // Self relations and repeats are kept, in source order.
    let c = class("classDiagram\n  A --> A\n  A --> B\n  A --> B\n  B ..> A\n");
    assert_eq!(c.relations.len(), 4);
    assert_eq!(ids(&c), ["A", "B"]);
}

#[test]
fn namespaces() {
    let c = class(
        "classDiagram\n  class Outside\n  namespace Zoo {\n    class Animal\n    class Duck {\n      +swim()\n    }\n  }\n  namespace Empty {\n  }\n  namespace Shop.Core { class Till }\n  Animal <|-- Duck\n",
    );
    let listed: Vec<(&str, Vec<&str>)> = c
        .namespaces
        .iter()
        .map(|n| {
            (
                n.id.as_str(),
                n.classes.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("Zoo", vec!["Animal", "Duck"]),
            ("Empty", vec![]),
            ("Shop.Core", vec!["Till"])
        ]
    );
    assert_eq!(the(&c, "Animal").namespace.as_deref(), Some("Zoo"));
    assert_eq!(the(&c, "Duck").namespace.as_deref(), Some("Zoo"));
    assert_eq!(the(&c, "Duck").members.len(), 1);
    assert_eq!(the(&c, "Till").namespace.as_deref(), Some("Shop.Core"));
    assert_eq!(the(&c, "Outside").namespace, None);
    // A class mentioned before is in the namespace that declares it.
    let c = class("classDiagram\n  A --> B\n  namespace N {\n    class B\n  }\n");
    assert_eq!(the(&c, "B").namespace.as_deref(), Some("N"));
    assert_eq!(ids(&c), ["A", "B"]);
    // A relation is not written inside a namespace.
    parse_error("classDiagram\n  namespace N {\n    A --> B\n  }\n", 3);
    parse_error("classDiagram\n  namespace N\n  class A\n", 2);
    parse_error("classDiagram\n  namespace N {\n    class A\n", 2);
    unsupported(
        "classDiagram\n  namespace N {\n    namespace M {\n    }\n  }\n",
        3,
    );
}

#[test]
fn notes() {
    let c = class(
        "classDiagram\n  note \"general<br>remark\"\n  class A\n  note for A \"about A\"\n  note for B \"makes B\"\n",
    );
    let notes: Vec<(Option<&str>, &str)> = c
        .notes
        .iter()
        .map(|n| (n.for_class.as_deref(), n.text.as_str()))
        .collect();
    assert_eq!(
        notes,
        [
            (None, "general\nremark"),
            (Some("A"), "about A"),
            (Some("B"), "makes B")
        ]
    );
    assert_eq!(ids(&c), ["A", "B"]);
    parse_error("classDiagram\n  note for A\n", 2);
    parse_error("classDiagram\n  note text\n", 2);
}

#[test]
fn css_classes_and_styles() {
    let c = class(
        "classDiagram\n  classDef default fill:#fff,color:#111\n  classDef hot fill:#f00,stroke:#900\n  classDef big font-size:20px\n  class A:::hot\n  class B\n  class C\n  class D:::big {\n    +x\n  }\n  cssClass \"B,C\" hot\n  cssClass \"B\" big\n  style C fill:#0f0,stroke-width:4px\n  A:::big --> B\n",
    );
    assert_eq!(the(&c, "A").classes, ["hot", "big"]);
    assert_eq!(the(&c, "B").classes, ["hot", "big"]);
    assert_eq!(the(&c, "C").classes, ["hot"]);
    assert_eq!(the(&c, "D").classes, ["big"]);
    assert_eq!(the(&c, "D").members.len(), 1);
    let a = &the(&c, "A").style;
    assert_eq!(a["fill"], "#f00");
    assert_eq!(a["stroke"], "#900");
    assert_eq!(a["color"], "#111");
    assert_eq!(a["font-size"], "20px");
    let s = &the(&c, "C").style;
    assert_eq!(s["fill"], "#0f0");
    assert_eq!(s["stroke"], "#900");
    assert_eq!(s["stroke-width"], "4px");
    // Without any of it the style is empty.
    let c = class("classDiagram\n  class A\n");
    assert!(c.classes[0].style.is_empty() && c.classes[0].classes.is_empty());
    parse_error("classDiagram\n  cssClass A hot\n", 2);
    parse_error("classDiagram\n  classDef hot\n", 2);
    parse_error("classDiagram\n  class A:::\n", 2);
}

#[test]
fn lines_read_and_ignored() {
    let c = class(
        "---\ntitle: T\n---\n%%{init: {'theme':'dark'}}%%\nclassDiagram\n  %% a comment\n  title Animals\n  accTitle: A title\n  accDescr: One line\n  accDescr {\n    several\n    lines\n  } class Z\n  class A\n  click A href \"https://example.org\"\n  link A \"https://example.org\" \"tip\"\n  callback A \"fn\" \"tip\"\n  A --> B %% trailing\n",
    );
    assert_eq!(ids(&c), ["Z", "A", "B"]);
    assert_eq!(c.relations.len(), 1);
    parse_error("classDiagram\n  accDescr {\n   never closed\n", 2);
}

#[test]
fn syntax_that_is_not_built_is_unsupported() {
    unsupported("classDiagram\n  class A\n  class `Odd name`\n", 3);
    unsupported("classDiagram\n  `Odd name` --> B\n", 2);
    unsupported("classDiagram\n  class A[\"`**bold**`\"]\n", 2);
    unsupported("classDiagram\n  A --> B : \"`markdown`\"\n", 2);
    unsupported("classDiagram\n  note \"`md`\"\n", 2);
    unsupported("classDiagram\n\n  class A@{ shape: rect }\n", 3);
    let deep = format!(
        "classDiagram\n  class {}T{}\n",
        "L~".repeat(70),
        "~".repeat(70)
    );
    unsupported(&deep, 2);
}

#[test]
fn an_unclosed_quote_is_a_parse_error() {
    parse_error("classDiagram\n  A --> B : \"open\n", 2);
    parse_error("classDiagram\n  A --> B : \"\n", 2);
    parse_error("classDiagram\n  A --> B : \"closed\" more\n", 2);
    parse_error("classDiagram\n  class A[\"open]\n", 2);
    parse_error("classDiagram\n  class A[\"open\n", 2);
    parse_error("classDiagram\n  A \"1 --> B\n", 2);
    parse_error("classDiagram\n  A --> \"* B\n", 2);
    parse_error("classDiagram\n  A \"1\" --> \"* B : owns\n", 2);
    parse_error("classDiagram\n  class A\n  note \"open\n", 3);
    parse_error("classDiagram\n  note for A \"open\n", 2);
    parse_error("classDiagram\n  cssClass \"A hot\n", 2);
}

#[test]
fn parse_errors_name_the_first_wrong_line() {
    parse_error("classDiagram\n  class A\n  A\n", 3);
    parse_error("classDiagram\n  A -> B\n", 2);
    parse_error("classDiagram\n  A --> \n", 2);
    parse_error("classDiagram\n  A --> B C\n", 2);
    parse_error("classDiagram\n  --> B\n", 2);
    parse_error("classDiagram\n  class A {\n    +x\n", 2);
    parse_error("classDiagram\n  class A {\n    +map {\n  }\n", 3);
    parse_error("classDiagram\n  }\n", 2);
    parse_error("classDiagram\n  class A extra\n", 2);
    parse_error("\n\n%% c\nclassDiagram\n\n  class A\n  A ==> B\n", 7);
}

#[test]
fn the_json_form() {
    let source = "classDiagram\n  namespace Zoo {\n    class Animal {\n      <<interface>>\n      +int age\n    }\n  }\n  Animal \"1\" <|-- \"*\" Duck : eats\n  note for Animal \"t\"\n";
    let json = serde_json::to_value(structure(source).unwrap()).unwrap();
    let expected = serde_json::json!({
        "type": "class", "direction": "TB",
        "classes": [
            {"id": "Animal", "label": "Animal", "annotations": ["interface"],
             "members": [{"kind": "attribute", "visibility": "+", "text": "int age", "classifier": null}],
             "namespace": "Zoo", "classes": [], "style": {}},
            {"id": "Duck", "label": "Duck", "annotations": [], "members": [],
             "namespace": null, "classes": [], "style": {}}
        ],
        "relations": [{"from": "Animal", "to": "Duck", "line": "solid", "from_end": "extension",
                       "to_end": "none", "from_cardinality": "1", "to_cardinality": "*", "label": "eats"}],
        "namespaces": [{"id": "Zoo", "classes": ["Animal"]}],
        "notes": [{"for": "Animal", "text": "t"}]
    });
    assert_eq!(json, expected);
}

// ---- bad source -----------------------------------------------------------------

fn answered_in_time(source: &str) {
    let start = Instant::now();
    let _ = structure(source);
    let took = start.elapsed();
    assert!(
        took < Duration::from_secs(5),
        "{took:?} for {} bytes",
        source.len()
    );
}

#[test]
fn a_megabyte_is_answered_in_time() {
    let size = 1 << 20;
    let mut source = String::from("classDiagram\n");
    let mut i = 0;
    while source.len() < size {
        source.push_str(&format!(
            "  class C{i} {{\n    +int field{i}\n    +run{i}() void\n  }}\n  C{i} \"1\" --> \"*\" C{} : next {i}\n",
            i + 1
        ));
        i += 1;
    }
    let start = Instant::now();
    let c = class(&source);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(c.relations.len(), i);
    assert_eq!(c.classes.len(), i + 1);

    let fill = |piece: &str| {
        let mut s = String::from("classDiagram\n");
        while s.len() < size {
            s.push_str(piece);
        }
        s
    };
    for piece in [
        "A --> ",
        "A~",
        "A~B~",
        "class A {\n",
        "class A {",
        "namespace N {\n",
        "namespace N { class A }\n",
        "<<",
        "<<x>> ",
        "\"",
        "\"1\" ",
        "note ",
        "A : +x\n",
        "A:::b:::",
        "~",
        "o",
        "*--",
        "..",
        "accDescr {\n",
        "classDef a b:c,",
        "cssClass \"A\" b\n",
        "style A fill:#fff;\n",
        "class A\n",
        "A <|-- B\n",
        "%%",
        "}",
        "{",
        "[",
        "<br>",
        "#a;",
    ] {
        answered_in_time(&fill(piece));
    }
    // One long line and one long member.
    let long = format!("classDiagram\n  A : +{}\n", "word ".repeat(size / 5));
    assert_eq!(class(&long).classes.len(), 1);
    answered_in_time(&long);
    let generic = format!(
        "classDiagram\n  class A {{\n    +{}\n  }}\n",
        "List~int~ ".repeat(size / 10)
    );
    answered_in_time(&generic);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any text after the header is answered, and an error names a line of the source.
    #[test]
    fn no_source_panics(body in "[ -~\\n\u{e9}\u{4e2d}]{0,120}") {
        let source = format!("classDiagram\n{body}");
        let lines = source.lines().count().max(1);
        if let Err(e) = structure(&source) {
            prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines);
        }
    }

    /// The same, from the pieces class diagrams are made of.
    #[test]
    fn no_soup_of_tokens_panics(pieces in prop::collection::vec(prop::sample::select(vec![
        "A", "B1", "Zoo", " ", "\n", "class ", "namespace ", "note ", "for ", "{", "}", "{\n", "\n}\n",
        "<|--", "--|>", "*--", "o--", "-->", "..>", "--", "..", "()", "<", ">", "|", "o", "*",
        "\"", "\"1\"", "\"*\"", " : ", ":", ":::", "~", "~T~", "<<", ">>", "<<interface>>", "+", "-", "#",
        "$", "(", ")", "[", "]", "[\"x\"]", "direction LR", "style ", "classDef ", "cssClass ",
        "click ", "accDescr {", "title ", "fill:#f00", ",", "%%", "#quot;", "<br>", "@{", "`", "é",
    ]), 0..40)) {
        let source = format!("classDiagram\n{}", pieces.concat());
        let lines = source.lines().count().max(1);
        match structure(&source) {
            Err(e) => prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines),
            Ok(Diagram::Class(c)) => {
                // What is accepted is whole.
                let known = |id: &str| c.classes.iter().any(|k| k.id == id);
                for r in &c.relations {
                    prop_assert!(known(&r.from) && known(&r.to));
                }
                for n in &c.notes {
                    prop_assert!(n.for_class.as_deref().is_none_or(known));
                }
                for n in &c.namespaces {
                    for id in &n.classes {
                        prop_assert!(known(id));
                    }
                }
                for k in &c.classes {
                    prop_assert!(!k.id.is_empty());
                    if let Some(n) = &k.namespace {
                        prop_assert!(c.namespaces.iter().any(|s| &s.id == n && s.classes.contains(&k.id)));
                    }
                }
            }
            Ok(_) => prop_assert!(false),
        }
    }
}
