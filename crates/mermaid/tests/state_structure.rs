//! The state diagram's structure against docs/specs/06-mermaid.md, "Structure: state
//! diagram" and "Common to the three": every rule on sources written here, what is
//! refused and on which line, and that no source makes the parser fail or wait.

use std::time::{Duration, Instant};

use diagrove_mermaid::structure::{
    Direction, Error, State, StateKind, StateNode, StateNotePlacement,
};
use diagrove_mermaid::{structure, Diagram, ErrorKind};
use proptest::prelude::*;

fn state(source: &str) -> State {
    match structure(source) {
        Ok(Diagram::State(s)) => s,
        Ok(_) => panic!("not a state diagram:\n{source}"),
        Err(e) => panic!("{e}\n{source}"),
    }
}

fn refused(source: &str) -> Error {
    match structure(source) {
        Err(e) => e,
        Ok(_) => panic!("accepted:\n{source}"),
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

fn ids(s: &State) -> Vec<&str> {
    s.states.iter().map(|n| n.id.as_str()).collect()
}

fn ends(s: &State) -> Vec<(&str, &str, Option<&str>)> {
    s.transitions
        .iter()
        .map(|t| (t.from.as_str(), t.to.as_str(), t.label.as_deref()))
        .collect()
}

fn node<'a>(s: &'a State, id: &str) -> &'a StateNode {
    s.states
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("no state {id}"))
}

#[test]
fn both_headers_name_a_state_diagram() {
    for header in ["stateDiagram", "stateDiagram-v2"] {
        let s = state(&format!("{header}\n  a --> b\n"));
        assert_eq!(ids(&s), ["a", "b"]);
        assert_eq!(s.direction, Direction::TB);
    }
    // Statements may follow the type on its line.
    let s = state("stateDiagram-v2 a --> b\n b --> c");
    assert_eq!(ends(&s), [("a", "b", None), ("b", "c", None)]);
    assert!(state("stateDiagram-v2\n").states.is_empty());
}

#[test]
fn the_json_form() {
    let s = structure(
        "stateDiagram-v2\n Idle --> Active : go\n note left of Idle : t\n classDef c fill:#f00\n class Idle c",
    )
    .unwrap();
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "type": "state", "direction": "TB",
            "states": [
                {"id": "Idle", "label": "Idle", "descriptions": [], "kind": "state",
                 "parent": null, "classes": ["c"], "style": {"fill": "#f00"}},
                {"id": "Active", "label": "Active", "descriptions": [], "kind": "state",
                 "parent": null, "classes": [], "style": {}},
            ],
            "transitions": [{"from": "Idle", "to": "Active", "label": "go"}],
            "notes": [{"state": "Idle", "placement": "left", "text": "t"}],
        })
    );
}

#[test]
fn directions() {
    for (word, direction) in [
        ("TB", Direction::TB),
        ("TD", Direction::TB),
        ("BT", Direction::BT),
        ("LR", Direction::LR),
        ("RL", Direction::RL),
    ] {
        let s = state(&format!("stateDiagram-v2\n direction {word}\n a --> b"));
        assert_eq!(s.direction, direction);
    }
    // The last one wins.
    let s = state("stateDiagram-v2\n direction LR\n a --> b\n direction BT\n");
    assert_eq!(s.direction, Direction::BT);
    // Inside a composite it is read and not used.
    let s = state("stateDiagram-v2\n direction RL\n state c {\n  direction LR\n  a --> b\n }\n");
    assert_eq!(s.direction, Direction::RL);
    let s = state("stateDiagram-v2\n state c {\n  direction LR\n  a --> b\n }\n");
    assert_eq!(s.direction, Direction::TB);
    assert_eq!(ids(&s), ["c", "a", "b"]);
    parse_error("stateDiagram-v2\n a --> b\n direction XY\n", 3);
    parse_error("stateDiagram-v2\n direction\n", 2);
}

#[test]
fn star_is_the_start_as_a_source_and_the_end_as_a_target() {
    let s = state("stateDiagram-v2\n [*] --> a\n a --> [*]\n [*] --> b\n b --> [*]\n");
    assert_eq!(ids(&s), ["root_start", "a", "root_end", "b"]);
    assert_eq!(
        ends(&s),
        [
            ("root_start", "a", None),
            ("a", "root_end", None),
            ("root_start", "b", None),
            ("b", "root_end", None),
        ]
    );
    let start = node(&s, "root_start");
    assert_eq!(
        (start.kind, start.label.as_str(), &start.parent),
        (StateKind::Start, "", &None)
    );
    let end = node(&s, "root_end");
    assert_eq!((end.kind, end.label.as_str()), (StateKind::End, ""));
    // From start straight to end.
    let s = state("stateDiagram-v2\n [*] --> [*]\n");
    assert_eq!(ends(&s), [("root_start", "root_end", None)]);
}

#[test]
fn a_composite_has_its_own_start_and_end() {
    let s = state(
        "stateDiagram-v2\n [*] --> Active\n state Active {\n  [*] --> run\n  run --> [*]\n  state Inner {\n   [*] --> x\n   x --> [*]\n  }\n }\n Active --> [*]\n",
    );
    assert_eq!(
        ids(&s),
        [
            "root_start",
            "Active",
            "Active_start",
            "run",
            "Active_end",
            "Inner",
            "Inner_start",
            "x",
            "Inner_end",
            "root_end"
        ]
    );
    for (id, kind, parent) in [
        ("Active_start", StateKind::Start, Some("Active")),
        ("Active_end", StateKind::End, Some("Active")),
        ("Inner_start", StateKind::Start, Some("Inner")),
        ("Inner_end", StateKind::End, Some("Inner")),
        ("Inner", StateKind::Composite, Some("Active")),
        ("Active", StateKind::Composite, None),
        ("root_end", StateKind::End, None),
    ] {
        let n = node(&s, id);
        assert_eq!((n.kind, n.parent.as_deref()), (kind, parent), "{id}");
    }
    assert_eq!(
        ends(&s),
        [
            ("root_start", "Active", None),
            ("Active_start", "run", None),
            ("run", "Active_end", None),
            ("Inner_start", "x", None),
            ("x", "Inner_end", None),
            ("Active", "root_end", None),
        ]
    );
}

#[test]
fn states_stand_in_order_of_first_appearance() {
    let s = state(
        "stateDiagram-v2\n state first\n b --> a\n c : text\n note right of d : n\n state \"E\" as e\n a --> first\n",
    );
    assert_eq!(ids(&s), ["first", "b", "a", "c", "d", "e"]);
    // Statements need no line break between them.
    let s = state("stateDiagram-v2\n a b\n c --> a d\n");
    assert_eq!(ids(&s), ["a", "b", "c", "d"]);
}

#[test]
fn the_label_is_the_text_the_only_description_or_the_id() {
    let s = state(
        "stateDiagram-v2\n state \"Waiting for input\" as wait\n one : The only line\n two : first\n two : second\n bare\n wait : described too\n",
    );
    let n = node(&s, "wait");
    assert_eq!(n.label, "Waiting for input");
    assert_eq!(n.descriptions, ["described too"]);
    let n = node(&s, "one");
    assert_eq!(n.label, "The only line");
    assert!(n.descriptions.is_empty());
    let n = node(&s, "two");
    assert_eq!(n.label, "two");
    assert_eq!(n.descriptions, ["first", "second"]);
    let n = node(&s, "bare");
    assert_eq!((n.label.as_str(), n.descriptions.len()), ("bare", 0));
    // The text may come after the descriptions, and without blanks around the colon.
    let s = state("stateDiagram-v2\n a:x\n a: y\n state \"A\" as a\n");
    let n = node(&s, "a");
    assert_eq!(n.label, "A");
    assert_eq!(n.descriptions, ["x", "y"]);
}

#[test]
fn text_loses_its_quotes_and_decodes_breaks_and_entities() {
    let s = state(
        "stateDiagram-v2\n state \"one<br>two #35;1\" as a\n a --> b : \"go<br/>now\"\n b : #quot;q#quot; <b>bold</b>\n note left of a : x<br />y\n",
    );
    assert_eq!(node(&s, "a").label, "one\ntwo #1");
    assert_eq!(s.transitions[0].label.as_deref(), Some("go\nnow"));
    assert_eq!(node(&s, "b").label, "\"q\" <b>bold</b>");
    assert_eq!(s.notes[0].text, "x\ny");
}

#[test]
fn choice_fork_and_join() {
    let s = state(
        "stateDiagram-v2\n state c <<choice>>\n state f <<fork>>\n state j <<join>>\n state c2 [[choice]]\n state f2 [[fork]]\n state j2 [[join]]\n a --> c\n c --> f\n",
    );
    for (id, kind) in [
        ("c", StateKind::Choice),
        ("f", StateKind::Fork),
        ("j", StateKind::Join),
        ("c2", StateKind::Choice),
        ("f2", StateKind::Fork),
        ("j2", StateKind::Join),
        ("a", StateKind::State),
    ] {
        assert_eq!(node(&s, id).kind, kind, "{id}");
        assert_eq!(node(&s, id).label, id);
    }
    // Declared after it was used: the place stays, the kind is set.
    let s = state("stateDiagram-v2\n a --> c\n state c <<choice>>\n");
    assert_eq!(ids(&s), ["a", "c"]);
    assert_eq!(node(&s, "c").kind, StateKind::Choice);
    parse_error("stateDiagram-v2\n state c <<other>>\n", 2);
}

#[test]
fn composites_nest_and_a_state_belongs_where_it_first_appears() {
    let s = state(
        "stateDiagram-v2\n early --> Outer\n state Outer {\n  a --> early\n  state Inner {\n   b --> a\n   b --> c\n  }\n  state \"Named\" as Second {\n   d\n  }\n }\n state Outer {\n  later\n }\n state Empty {\n }\n",
    );
    for (id, parent) in [
        ("early", None),
        ("Outer", None),
        ("a", Some("Outer")),
        ("Inner", Some("Outer")),
        ("b", Some("Inner")),
        ("c", Some("Inner")),
        ("Second", Some("Outer")),
        ("d", Some("Second")),
        ("later", Some("Outer")),
        ("Empty", None),
    ] {
        assert_eq!(node(&s, id).parent.as_deref(), parent, "{id}");
    }
    for id in ["Outer", "Inner", "Second", "Empty"] {
        assert_eq!(node(&s, id).kind, StateKind::Composite, "{id}");
    }
    assert_eq!(node(&s, "Second").label, "Named");
    assert_eq!(
        ids(&s),
        ["early", "Outer", "a", "Inner", "b", "c", "Second", "d", "later", "Empty"]
    );
    // A body on one line.
    let s = state("stateDiagram-v2\n state X { a --> b }\n c --> X\n");
    assert_eq!(ids(&s), ["X", "a", "b", "c"]);
    assert_eq!(node(&s, "b").parent.as_deref(), Some("X"));
    assert_eq!(node(&s, "c").parent, None);
}

#[test]
fn transitions_stand_in_source_order_through_the_bodies() {
    let s = state(
        "stateDiagram-v2\n a --> b : one\n state C {\n  c --> d: two\n  state D {\n   e-->f:three\n  }\n  d --> e\n }\n b --> C :   \n a-->a\n",
    );
    assert_eq!(
        ends(&s),
        [
            ("a", "b", Some("one")),
            ("c", "d", Some("two")),
            ("e", "f", Some("three")),
            ("d", "e", None),
            ("b", "C", None),
            ("a", "a", None),
        ]
    );
}

#[test]
fn notes_in_both_forms() {
    let s = state(
        "stateDiagram-v2\n a --> b\n note left of a : short\n note right of b\n   first line\n     second line\n end note\n note right of c: new state\n note left of b\n  only end note\n",
    );
    let notes: Vec<_> = s
        .notes
        .iter()
        .map(|n| (n.state.as_str(), n.placement, n.text.as_str()))
        .collect();
    assert_eq!(
        notes,
        [
            ("a", StateNotePlacement::Left, "short"),
            ("b", StateNotePlacement::Right, "first line\nsecond line"),
            ("c", StateNotePlacement::Right, "new state"),
            ("b", StateNotePlacement::Left, "only"),
        ]
    );
    // A note is an appearance.
    assert_eq!(ids(&s), ["a", "b", "c"]);
    // In a composite, the state belongs to it.
    let s = state("stateDiagram-v2\n state C {\n  note left of x : n\n }\n");
    assert_eq!(node(&s, "x").parent.as_deref(), Some("C"));
    parse_error(
        "stateDiagram-v2\n a --> b\n note right of a\n  never closed\n",
        3,
    );
    parse_error("stateDiagram-v2\n note over a : t\n", 2);
    parse_error("stateDiagram-v2\n note left a : t\n", 2);
    parse_error("stateDiagram-v2\n note left of [*] : t\n", 2);
    parse_error("stateDiagram-v2\n note left of a t\n", 2);
    unsupported("stateDiagram-v2\n a\n note \"floating\" as n\n", 3);
}

#[test]
fn class_definitions_classes_and_styles() {
    let s = state(
        "stateDiagram-v2\n classDef default stroke:#111,color:#222\n classDef hot fill:#f00,stroke:#900\n classDef big,wide stroke-width:4px\n a --> b:::hot\n c:::big --> d\n class a, d hot\n class a wide\n style d fill:#0f0,stroke-dasharray: 5 5\n e:::hot : described\n state f:::big\n [*]:::hot --> a\n",
    );
    let a = node(&s, "a");
    assert_eq!(a.classes, ["hot", "wide"]);
    assert_eq!(a.style["fill"], "#f00");
    assert_eq!(a.style["stroke"], "#900");
    assert_eq!(a.style["stroke-width"], "4px");
    assert_eq!(a.style["color"], "#222");
    assert_eq!(node(&s, "b").classes, ["hot"]);
    assert_eq!(node(&s, "c").classes, ["big"]);
    let d = node(&s, "d");
    assert_eq!(d.classes, ["hot"]);
    // The classes first, then `style`.
    assert_eq!(d.style["fill"], "#0f0");
    assert_eq!(d.style["stroke"], "#900");
    assert_eq!(d.style["stroke-dasharray"], "5 5");
    assert_eq!(node(&s, "e").classes, ["hot"]);
    assert_eq!(node(&s, "e").label, "described");
    assert_eq!(node(&s, "f").classes, ["big"]);
    assert_eq!(node(&s, "root_start").classes, ["hot"]);
    // No statement of these makes a state.
    assert_eq!(ids(&s), ["a", "b", "c", "d", "e", "f", "root_start"]);
    let s = state("stateDiagram-v2\n class ghost hot\n style ghost fill:#000\n a\n");
    assert_eq!(ids(&s), ["a"]);
    // Without a default class the style holds only what was written.
    assert!(node(&s, "a").style.is_empty());
    // A later class overrides an earlier one, and the order is the order given.
    let s = state(
        "stateDiagram-v2\n classDef x fill:#111\n classDef y fill:#222\n a:::y\n class a x\n b:::x\n b:::y\n",
    );
    assert_eq!(node(&s, "a").classes, ["y", "x"]);
    assert_eq!(node(&s, "a").style["fill"], "#111");
    assert_eq!(node(&s, "b").style["fill"], "#222");
    parse_error("stateDiagram-v2\n a\n classDef x\n", 3);
    parse_error("stateDiagram-v2\n style a\n", 2);
    parse_error("stateDiagram-v2\n class a\n", 2);
    parse_error("stateDiagram-v2\n a:::\n", 2);
}

#[test]
fn lines_that_are_read_and_ignored() {
    let s = state(
        "---\ntitle: T\n---\n%%{init: {'theme':'dark'}}%%\nstateDiagram-v2\n %% a comment\n hide empty description\n scale 350 width\n accTitle: A title\n accDescr: A description\n accDescr {\n  many\n  lines --> here\n }\n title My diagram\n click a href \"https://example.com\"\n link a \"x\"\n callback a \"f\"\n a --> b %% not a comment in a text\n a --> c; %% a comment\n",
    );
    assert_eq!(ids(&s), ["a", "b", "c"]);
    assert_eq!(s.transitions.len(), 2);
    // States may carry those names.
    let s = state("stateDiagram-v2\n title --> click\n link : a link\n scale --> title\n");
    assert_eq!(ids(&s), ["title", "click", "link", "scale"]);
    parse_error("stateDiagram-v2\n a\n accDescr {\n never closed\n", 3);
}

#[test]
fn what_is_not_built_is_unsupported_with_its_line() {
    unsupported(
        "stateDiagram-v2\n state A {\n  a --> b\n  --\n  c --> d\n }\n",
        4,
    );
    unsupported("stateDiagram-v2\n a --> b\n --\n", 3);
    unsupported("stateDiagram-v2\n a\n state \"`**bold**`\" as b\n", 3);
    unsupported("stateDiagram-v2\n a --> b : \"`markdown`\"\n", 2);
    unsupported("stateDiagram-v2\n a\n b : \"`markdown`\"\n", 3);
    unsupported("stateDiagram-v2\n note left of a : \"`markdown`\"\n", 2);
    unsupported("stateDiagram-v2\n a\n\n b@{ shape: rect }\n", 4);
}

#[test]
fn nesting_deeper_than_64_is_refused() {
    let nested = |depth: usize| {
        let mut s = String::from("stateDiagram-v2\n");
        for i in 0..depth {
            s.push_str(&format!("state c{i} {{\n"));
        }
        s.push_str("a --> b\n");
        for _ in 0..depth {
            s.push_str("}\n");
        }
        s
    };
    let s = state(&nested(64));
    assert_eq!(node(&s, "a").parent.as_deref(), Some("c63"));
    // The 65th `state ... {` is on line 66.
    unsupported(&nested(65), 66);
    unsupported(&nested(500), 66);
}

#[test]
fn parse_errors_name_the_first_wrong_line() {
    parse_error("stateDiagram-v2\n a --> b\n --> c\n", 3);
    parse_error("stateDiagram-v2\n a --> b\n b -->\n c\n", 3);
    parse_error("stateDiagram-v2\n a -> b\n", 2);
    parse_error("stateDiagram-v2\n a --- b\n", 2);
    parse_error("stateDiagram-v2\n [*]\n", 2);
    parse_error("stateDiagram-v2\n [*] : text\n", 2);
    parse_error("stateDiagram-v2\n state [*]\n", 2);
    parse_error("stateDiagram-v2\n a\n }\n", 3);
    parse_error("stateDiagram-v2\n state \"never closed\n", 2);
    parse_error("stateDiagram-v2\n state \"Text\" a\n", 2);
    parse_error("stateDiagram-v2\n state \"Text\" as\n", 2);
    parse_error("stateDiagram-v2\n a --> \"b\"\n", 2);
    // An open composite names the line that opened it.
    parse_error("stateDiagram-v2\n a\n state C {\n  b\n", 3);
    parse_error("stateDiagram-v2\n state A {\n state B {\n }\n", 2);
}

#[test]
fn line_numbers_count_the_source_as_given() {
    parse_error(
        "---\ntitle: x\n---\n\n%% comment\nstateDiagram-v2\n\n a --> b\n\n --> c\n",
        10,
    );
    unsupported("\n\nstateDiagram\n\n state A {\n\n --\n }\n", 7);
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
    let mut chain = String::from("stateDiagram-v2\n");
    let mut i = 0;
    while chain.len() < size {
        chain.push_str(&format!("  s{i} --> s{} : label {i}\n", i + 1));
        i += 1;
    }
    let start = Instant::now();
    let s = state(&chain);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(s.transitions.len(), i);
    assert_eq!(s.states.len(), i + 1);

    let fill = |piece: &str, tail: &str| {
        let mut s = String::from("stateDiagram-v2\n");
        while s.len() < size {
            s.push_str(piece);
        }
        s.push_str(tail);
        s
    };
    for piece in [
        "a ",
        "a --> ",
        "a --> b : x\n",
        "a:::b",
        "a : text\n",
        "state a {\n",
        "state a {\n}\n",
        "state a { ",
        "state a { } ",
        "state \"",
        "state \"t\" as a\n",
        "[*] --> [*]\n",
        "[*] --> ",
        "note left of a\n",
        "note left of a\nend note\n",
        "note left of a : t\n",
        "note ",
        "classDef a fill:#000\n",
        "class a,b c\n",
        "style a fill:#000\n",
        "a,",
        "accDescr {\n",
        "accDescr { ",
        "direction LR\n",
        "direction LR ",
        "}",
        "-",
        "--",
        ":",
        ";",
        " ",
        "%%",
        "<<choice>>",
        "state a <<choice>> ",
        "click ",
        "title ",
        "x",
        "\"",
        "#35;",
        "<br>",
    ] {
        answered_in_time(&fill(piece, ""));
        // Many statements on one line, before a long run of blanks.
        answered_in_time(&fill(piece, &" ".repeat(size / 2)));
    }
    // Statements on one line, and one long text.
    let s = state(&format!("stateDiagram-v2\n{}", "a b ".repeat(size / 4)));
    assert_eq!(s.states.len(), 2);
    let long = format!("stateDiagram-v2\n a : {}\n", "word ".repeat(size / 5));
    assert_eq!(state(&long).states.len(), 1);
    answered_in_time(&long);
    let long = format!(
        "stateDiagram-v2\n note left of a\n{} end note\n",
        "line of the note\n".repeat(size / 17)
    );
    assert_eq!(state(&long).notes.len(), 1);
    answered_in_time(&long);
}

/// What is accepted is whole: ends, parents and notes name states.
fn whole(s: &State) -> Result<(), TestCaseError> {
    let known = |id: &str| s.states.iter().any(|n| n.id == id);
    for t in &s.transitions {
        prop_assert!(known(&t.from) && known(&t.to));
    }
    for n in &s.notes {
        prop_assert!(known(&n.state));
    }
    for (i, n) in s.states.iter().enumerate() {
        prop_assert!(
            !s.states[..i].iter().any(|m| m.id == n.id),
            "{} twice",
            n.id
        );
        if let Some(p) = &n.parent {
            let parent = s.states.iter().find(|m| &m.id == p);
            prop_assert!(parent.is_some_and(|m| m.kind == StateKind::Composite));
        }
        if matches!(n.kind, StateKind::Start | StateKind::End) {
            prop_assert!(n.label.is_empty());
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any text after the header is answered, and an error names a line of the source.
    #[test]
    fn no_source_panics(body in "[ -~\\n\u{e9}\u{4e2d}]{0,120}") {
        let source = format!("stateDiagram-v2\n{body}");
        let lines = source.lines().count().max(1);
        match structure(&source) {
            Err(e) => prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines),
            Ok(Diagram::State(s)) => whole(&s)?,
            Ok(_) => prop_assert!(false),
        }
    }

    /// The same, from the pieces state diagrams are made of.
    #[test]
    fn no_soup_of_tokens_panics(pieces in prop::collection::vec(prop::sample::select(vec![
        "a", "b1", "c", " ", " ", "\n", "\n", ";", " --> ", "-->", "--", "-", "[*]", " : ", ":", ":::",
        "state ", "state \"T\" as ", "\"", " as ", " {", "{", "}", "\n}\n", "<<choice>>", " <<fork>>",
        " <<join>>", "[[fork]]", "<<", "note ", "left of ", "right of ", "end note", "\nend note\n",
        "direction ", "LR", "TB", "classDef ", "class ", "style ", "fill:#f00", ",", "default",
        "hide empty description", "scale 3 width", "accTitle: t", "accDescr {", "accDescr: t",
        "click ", "title ", "%%", "#", "#quot;", "<br>", "@", "@{", "\"`", "text", "root_start",
        "stateDiagram-v2", "\u{e9}", "\t", "\r",
    ]), 0..40)) {
        let source = format!("stateDiagram-v2\n{}", pieces.concat());
        let lines = source.lines().count().max(1);
        match structure(&source) {
            Err(e) => prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines),
            Ok(Diagram::State(s)) => whole(&s)?,
            Ok(_) => prop_assert!(false),
        }
    }
}
