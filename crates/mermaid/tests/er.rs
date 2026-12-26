//! The ER diagram parser against docs/specs/06-mermaid.md, "Structure: ER diagram",
//! "Common to the three" and "Bad source". Every source here is written for this
//! project.

use std::time::{Duration, Instant};

use diagrove_mermaid::structure::{Cardinality, Direction, Entity, Er, Relationship};
use diagrove_mermaid::{structure, Diagram, Error, ErrorKind};
use proptest::prelude::*;

fn er(source: &str) -> Er {
    match structure(source) {
        Ok(Diagram::Er(e)) => e,
        Ok(_) => panic!("not an ER diagram: {source}"),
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

fn ids(e: &Er) -> Vec<&str> {
    e.entities.iter().map(|e| e.id.as_str()).collect()
}

fn the<'a>(e: &'a Er, id: &str) -> &'a Entity {
    e.entities
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("no entity {id}"))
}

fn only_relationship(source: &str) -> Relationship {
    let e = er(source);
    assert_eq!(e.relationships.len(), 1, "{source}");
    e.relationships[0].clone()
}

#[test]
fn header_direction_and_an_empty_diagram() {
    let e = er("erDiagram\n");
    assert_eq!(e.direction, Direction::TB);
    assert!(e.entities.is_empty() && e.relationships.is_empty());
    for (word, d) in [
        ("TB", Direction::TB),
        ("TD", Direction::TB),
        ("BT", Direction::BT),
        ("LR", Direction::LR),
        ("RL", Direction::RL),
    ] {
        assert_eq!(
            er(&format!("erDiagram\n  direction {word}\n  A\n")).direction,
            d
        );
    }
    assert_eq!(
        er("erDiagram\n direction LR\n A\n direction RL\n").direction,
        Direction::RL
    );
    parse_error("erDiagram\n direction UP\n", 2);
    parse_error("erDiagram A\n", 1);
}

#[test]
fn entities_in_order_of_first_appearance() {
    let e = er(
        "erDiagram\n  B ||--o{ C : has\n  A\n  D {\n    int id\n  }\n  A ||--|| B : is\n  \"Customer Account\"\n  LINE-ITEM\n  Entité\n",
    );
    assert_eq!(
        ids(&e),
        [
            "B",
            "C",
            "A",
            "D",
            "Customer Account",
            "LINE-ITEM",
            "Entité"
        ]
    );
    assert_eq!(the(&e, "Customer Account").label, "Customer Account");
    assert_eq!(the(&e, "A").label, "A");
    assert!(the(&e, "A").attributes.is_empty());
}

#[test]
fn labels() {
    let e = er(
        "erDiagram\n  CUSTOMER[\"Customer\"]\n  ORDER[Order] {\n    int id\n  }\n  P[\"one<br>two #amp; three\"]\n  \"Line Item\"[\"Item\"] ||--|| ORDER : in\n",
    );
    assert_eq!(the(&e, "CUSTOMER").label, "Customer");
    assert_eq!(the(&e, "ORDER").label, "Order");
    assert_eq!(the(&e, "ORDER").attributes.len(), 1);
    assert_eq!(the(&e, "P").label, "one\ntwo & three");
    assert_eq!(the(&e, "Line Item").label, "Item");
    parse_error("erDiagram\n  A[open\n", 2);
    parse_error("erDiagram\n  \"\"\n", 2);
    parse_error("erDiagram\n  \"open\n", 2);
}

#[test]
fn attributes() {
    let e = er(
        "erDiagram\n  CUSTOMER {\n    string id PK\n    string name\n    int owner_id FK \"who owns it\"\n    string code PK, FK\n    string mail UK,FK \"a<br>b\"\n    varchar(20) nick \"just a comment\"\n    string[] tags\n  }\n",
    );
    let got: Vec<(&str, &str, Vec<&str>, Option<&str>)> = e.entities[0]
        .attributes
        .iter()
        .map(|a| {
            (
                a.ty.as_str(),
                a.name.as_str(),
                a.keys.iter().map(String::as_str).collect(),
                a.comment.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("string", "id", vec!["PK"], None),
            ("string", "name", vec![], None),
            ("int", "owner_id", vec!["FK"], Some("who owns it")),
            ("string", "code", vec!["PK", "FK"], None),
            ("string", "mail", vec!["UK", "FK"], Some("a\nb")),
            ("varchar(20)", "nick", vec![], Some("just a comment")),
            ("string[]", "tags", vec![], None),
        ]
    );
    // A second body adds to the first; a body may open and close on one line.
    let e = er("erDiagram\n  A {\n    int x\n  }\n  B { int y }\n  A {\n    int z\n  }\n  C {}\n");
    assert_eq!(the(&e, "A").attributes.len(), 2);
    assert_eq!(the(&e, "A").attributes[1].name, "z");
    assert_eq!(the(&e, "B").attributes[0].name, "y");
    assert!(the(&e, "C").attributes.is_empty());
    assert_eq!(ids(&e), ["A", "B", "C"]);
    parse_error("erDiagram\n  A {\n    lonely\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x XK\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x PK,\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x \"c\" more\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x \"open\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x\n", 2);
}

#[test]
fn cardinalities_and_lines() {
    use Cardinality::*;
    for (left, from) in [
        ("||", ExactlyOne),
        ("|o", ZeroOrOne),
        ("}|", OneOrMore),
        ("}o", ZeroOrMore),
    ] {
        for (right, to) in [
            ("||", ExactlyOne),
            ("o|", ZeroOrOne),
            ("|{", OneOrMore),
            ("o{", ZeroOrMore),
        ] {
            for (line, identifying) in [("--", true), ("..", false)] {
                let r = only_relationship(&format!("erDiagram\n  A {left}{line}{right} B : r\n"));
                assert_eq!((r.from.as_str(), r.to.as_str()), ("A", "B"));
                assert_eq!(
                    (r.from_cardinality, r.to_cardinality, r.identifying),
                    (from, to, identifying),
                    "{left}{line}{right}"
                );
            }
        }
    }
    // Without blanks.
    let r = only_relationship("erDiagram\n  A}o--o{B:r\n");
    assert_eq!((r.from.as_str(), r.to.as_str()), ("A", "B"));
    assert_eq!(
        (r.from_cardinality, r.to_cardinality),
        (ZeroOrMore, ZeroOrMore)
    );
    // The marks are not mirrored.
    parse_error("erDiagram\n  A o|--|| B : r\n", 2);
    parse_error("erDiagram\n  A ||--}| B : r\n", 2);
    parse_error("erDiagram\n  A ||-- B : r\n", 2);
    parse_error("erDiagram\n  A ||==|| B : r\n", 2);
    parse_error("erDiagram\n  A ||--||\n", 2);
    parse_error("erDiagram\n  A ||--|| B C\n", 2);
}

#[test]
fn relationship_labels() {
    let label = |tail: &str| only_relationship(&format!("erDiagram\n  A ||--|| B{tail}\n")).label;
    assert_eq!(label(" : places").as_deref(), Some("places"));
    assert_eq!(
        label(" : \"is ordered in\"").as_deref(),
        Some("is ordered in")
    );
    assert_eq!(label(":has<br>many").as_deref(), Some("has\nmany"));
    assert_eq!(label(" : \"\""), None);
    assert_eq!(label(""), None);
    assert_eq!(label(" :"), None);
    // Self relationships and repeats are kept, quoted names are ends.
    let e =
        er("erDiagram\n  A ||--o{ A : parent\n  A ||--|| \"B C\" : x\n  \"B C\" }o..o{ A : y\n");
    assert_eq!(e.relationships.len(), 3);
    assert_eq!(ids(&e), ["A", "B C"]);
    assert_eq!(e.relationships[2].from, "B C");
}

#[test]
fn classes_and_styles() {
    let e = er(
        "erDiagram\n  classDef default fill:#fff\n  classDef hot fill:#f00,stroke:#900\n  classDef big font-size:20px\n  A:::hot\n  B\n  C:::hot,big {\n    int id\n  }\n  D:::big ||--|| E:::hot : r\n  class A,B big\n  style B fill:#0f0,stroke-width:4px\n  class Missing hot\n  style Missing fill:#000\n",
    );
    assert_eq!(the(&e, "A").classes, ["hot", "big"]);
    assert_eq!(the(&e, "B").classes, ["big"]);
    assert_eq!(the(&e, "C").classes, ["hot", "big"]);
    assert_eq!(the(&e, "D").classes, ["big"]);
    assert_eq!(the(&e, "E").classes, ["hot"]);
    assert_eq!(ids(&e), ["A", "B", "C", "D", "E"]);
    let a = &the(&e, "A").style;
    assert_eq!(a["fill"], "#f00");
    assert_eq!(a["stroke"], "#900");
    assert_eq!(a["font-size"], "20px");
    let b = &the(&e, "B").style;
    assert_eq!(b["fill"], "#0f0");
    assert_eq!(b["stroke-width"], "4px");
    assert_eq!(the(&e, "E").style["fill"], "#f00");
    let e = er("erDiagram\n  A\n");
    assert!(e.entities[0].style.is_empty() && e.entities[0].classes.is_empty());
    parse_error("erDiagram\n  A\n  class A\n", 3);
    parse_error("erDiagram\n  classDef hot\n", 2);
    parse_error("erDiagram\n  A:::\n", 2);
}

#[test]
fn lines_read_and_ignored() {
    let e = er(
        "---\ntitle: T\n---\n%%{init: {'theme':'dark'}}%%\nerDiagram\n  %% a comment\n  title Shop\n  accTitle: A title\n  accDescr: One line\n  accDescr {\n    several\n    lines\n  }\n  A ||--|| B : r %% trailing\n  click A href \"https://example.org\"\n  link A \"https://example.org\"\n  callback A \"fn\"\n",
    );
    assert_eq!(ids(&e), ["A", "B"]);
    assert_eq!(e.relationships[0].label.as_deref(), Some("r"));
}

#[test]
fn syntax_that_is_not_built_is_unsupported() {
    for words in [
        "one or more to one or more",
        "only one to zero or more",
        "zero or one optionally to many(0)",
        "1+ to 0+",
        "1 to many(1)",
        "many(0) to one or many",
        "||--one or more",
        "|| to o{",
        "}o optionally to ||",
    ] {
        unsupported(&format!("erDiagram\n  A\n  A {words} B : r\n"), 3);
    }
    unsupported("erDiagram\n  A[\"`**bold**`\"]\n", 2);
    unsupported("erDiagram\n  A ||--|| B : \"`md`\"\n", 2);
    unsupported("erDiagram\n  \"`name`\"\n", 2);
    unsupported("erDiagram\n\n  A@{ shape: rect }\n", 3);
}

#[test]
fn an_unclosed_quote_is_a_parse_error() {
    parse_error("erDiagram\n  A ||--|| B : \"open\n", 2);
    parse_error("erDiagram\n  A\n  A ||--|| B : \"\n", 3);
    parse_error("erDiagram\n  A ||--|| B : \"closed\" more\n", 2);
    parse_error("erDiagram\n  \"Open name\n", 2);
    parse_error("erDiagram\n  A ||--|| \"Open name : r\n", 2);
    parse_error("erDiagram\n  A[\"open]\n", 2);
    parse_error("erDiagram\n  A[\"open\n", 2);
    parse_error("erDiagram\n  A {\n    int x \"open\n  }\n", 3);
    parse_error("erDiagram\n  A {\n    int x PK \"open }\n", 3);
    parse_error("erDiagram\n  style \"A fill:#fff\n", 2);
}

#[test]
fn parse_errors_name_the_first_wrong_line() {
    parse_error("erDiagram\n  A\n  A B\n", 3);
    parse_error("erDiagram\n  }\n", 2);
    parse_error("erDiagram\n  A ||--|| B : r\n  A --> B\n", 3);
    parse_error("erDiagram\n  : r\n", 2);
    parse_error("\n%% c\nerDiagram\n\n  A\n  A ||\n", 6);
}

#[test]
fn the_json_form() {
    let source = "erDiagram\n  CUSTOMER[\"Customer\"] {\n    string id PK \"t\"\n    string name\n  }\n  CUSTOMER ||--o{ ORDER : places\n  ORDER }|..|| CUSTOMER\n";
    let json = serde_json::to_value(structure(source).unwrap()).unwrap();
    let expected = serde_json::json!({
        "type": "er", "direction": "TB",
        "entities": [
            {"id": "CUSTOMER", "label": "Customer",
             "attributes": [
                {"type": "string", "name": "id", "keys": ["PK"], "comment": "t"},
                {"type": "string", "name": "name", "keys": [], "comment": null}],
             "classes": [], "style": {}},
            {"id": "ORDER", "label": "ORDER", "attributes": [], "classes": [], "style": {}}
        ],
        "relationships": [
            {"from": "CUSTOMER", "to": "ORDER", "from_cardinality": "exactly_one",
             "to_cardinality": "zero_or_more", "identifying": true, "label": "places"},
            {"from": "ORDER", "to": "CUSTOMER", "from_cardinality": "one_or_more",
             "to_cardinality": "exactly_one", "identifying": false, "label": null}
        ]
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
    let mut source = String::from("erDiagram\n");
    let mut i = 0;
    while source.len() < size {
        source.push_str(&format!(
            "  E{i} {{\n    int id PK\n    string name{i} \"note {i}\"\n  }}\n  E{i} ||--o{{ E{} : next{i}\n",
            i + 1
        ));
        i += 1;
    }
    let start = Instant::now();
    let e = er(&source);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(e.relationships.len(), i);
    assert_eq!(e.entities.len(), i + 1);

    let fill = |piece: &str| {
        let mut s = String::from("erDiagram\n");
        while s.len() < size {
            s.push_str(piece);
        }
        s
    };
    for piece in [
        "A ||--",
        "A ||--o{ ",
        "A {\n",
        "A {",
        "A { int x }\n",
        "\"",
        "\"A B\" ",
        "A[",
        "A:::b:::",
        "||",
        "}o",
        "..",
        "-",
        "accDescr {\n",
        "classDef a b:c,",
        "class A b\n",
        "style A fill:#fff;\n",
        "A\n",
        "A ||--|| B : r\n",
        "one or more ",
        "%%",
        "}",
        "{",
        "<br>",
        "#a;",
        "PK,",
    ] {
        answered_in_time(&fill(piece));
    }
    let long = format!("erDiagram\n  A ||--|| B : {}\n", "word ".repeat(size / 5));
    assert_eq!(er(&long).entities.len(), 2);
    answered_in_time(&long);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any text after the header is answered, and an error names a line of the source.
    #[test]
    fn no_source_panics(body in "[ -~\\n\u{e9}\u{4e2d}]{0,120}") {
        let source = format!("erDiagram\n{body}");
        let lines = source.lines().count().max(1);
        if let Err(e) = structure(&source) {
            prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines);
        }
    }

    /// The same, from the pieces ER diagrams are made of.
    #[test]
    fn no_soup_of_tokens_panics(pieces in prop::collection::vec(prop::sample::select(vec![
        "A", "B1", "LINE-ITEM", " ", "\n", "{", "}", "{\n", "\n}\n", "||", "|o", "}|", "}o", "o|",
        "|{", "o{", "--", "..", "-", ".", "|", "o", "\"", "\"A B\"", " : ", ":", ":::", "[", "]",
        "[\"x\"]", "int ", "string ", "id ", "PK", "FK", "UK", ",", "\"c\"", "direction LR",
        "style ", "classDef ", "class ", "click ", "accDescr {", "title ", "fill:#f00", "%%",
        "#quot;", "<br>", "@{", "`", "é", "one or more", "to", "only one", "1+",
    ]), 0..40)) {
        let source = format!("erDiagram\n{}", pieces.concat());
        let lines = source.lines().count().max(1);
        match structure(&source) {
            Err(e) => prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines),
            Ok(Diagram::Er(d)) => {
                // What is accepted is whole.
                for r in &d.relationships {
                    for id in [&r.from, &r.to] {
                        prop_assert!(d.entities.iter().any(|e| &e.id == id));
                    }
                }
                for e in &d.entities {
                    prop_assert!(!e.id.is_empty());
                    for a in &e.attributes {
                        prop_assert!(!a.ty.is_empty() && !a.name.is_empty());
                    }
                }
            }
            Ok(_) => prop_assert!(false),
        }
    }
}
