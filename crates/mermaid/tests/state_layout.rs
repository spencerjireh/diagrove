//! The state diagram's layout against docs/specs/06-mermaid.md, "Roles (third round)"
//! and "Layout (third round)": the rules hold on sources written here and on
//! generated ones, the same source gives the same file, and a live block holds one.

use std::collections::HashMap;

use diagrove_geom::Rect;
use diagrove_mermaid::structure::{Direction, State, StateKind, StateNotePlacement};
use diagrove_mermaid::{live, render, Diagram, ROLE};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};
use proptest::prelude::*;

fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fn drawn(source: &str) -> (State, Page) {
    let r = render(source, fonts()).unwrap_or_else(|e| panic!("{e}\n{source}"));
    match r.structure {
        Diagram::State(s) => (s, r.page),
        _ => panic!("not a state diagram"),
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

/// The bounds of a shape on the page.
fn bounds(page: &Page, e: &Element) -> Rect {
    let mut r = e
        .geometry
        .as_ref()
        .map(|g| g.rect())
        .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    let mut at = e.parent.as_deref().and_then(|p| page.get(p));
    while let Some(p) = at {
        if let Some(g) = &p.geometry {
            r = Rect::new(r.x + g.x, r.y + g.y, r.width, r.height);
        }
        at = p.parent.as_deref().and_then(|p| page.get(p));
    }
    r
}

/// The one element with this role.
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

/// For every state, a number that two states share when each reaches the other.
fn cycles(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut reach = vec![vec![false; n]; n];
    for &(a, b) in edges {
        reach[a][b] = true;
    }
    for k in 0..n {
        for i in 0..n {
            if reach[i][k] {
                for j in 0..n {
                    if reach[k][j] {
                        reach[i][j] = true;
                    }
                }
            }
        }
    }
    (0..n)
        .map(|i| {
            (0..n)
                .find(|&j| j == i || (reach[i][j] && reach[j][i]))
                .unwrap()
        })
        .collect()
}

/// The rules of 06, "Roles (third round)" and "Layout (third round)", on one source.
/// `directed` also asks that transitions point in the diagram's direction, which
/// holds while no transition ends at a composite that holds states.
fn check(source: &str, directed: bool) {
    let (s, page) = drawn(source);
    let n = s.states.len();
    let index: HashMap<&str, usize> = s
        .states
        .iter()
        .enumerate()
        .map(|(i, st)| (st.id.as_str(), i))
        .collect();
    let parent: Vec<Option<usize>> = s
        .states
        .iter()
        .map(|st| st.parent.as_deref().map(|p| index[p]))
        .collect();
    let inside = |mut a: usize, b: usize| {
        while let Some(p) = parent[a] {
            if p == b {
                return true;
            }
            a = p;
        }
        false
    };

    // One page, one root, one layer; a role on every generated element.
    assert_eq!(page.root.as_deref(), Some("0"));
    assert_eq!(page.layers().len(), 1);
    let layer = page.layers()[0].id.clone();
    for e in page.elements() {
        if e.id == "0" || e.id == layer {
            continue;
        }
        let r = role(e).unwrap_or_else(|| panic!("{} has no role\n{source}", e.id));
        let known = [
            "state:",
            "transition:",
            "note:",
            "part:state:",
            "part:note:",
        ];
        assert!(known.iter().any(|k| r.starts_with(k)), "role {r}");
    }

    // The states: one shape each, labelled, in its composite.
    let elements: Vec<&Element> = s
        .states
        .iter()
        .map(|st| one(&page, &format!("state:{}", st.id)))
        .collect();
    let rect: Vec<Rect> = elements.iter().map(|e| bounds(&page, e)).collect();
    let text = TextStyle {
        size: 14.0,
        bold: false,
        italic: false,
    };
    for (i, st) in s.states.iter().enumerate() {
        let (e, r) = (elements[i], rect[i]);
        assert_eq!(e.kind, ElementKind::Shape);
        assert_eq!(e.label, st.label, "{source}");
        let expected = match parent[i] {
            Some(p) => elements[p].id.clone(),
            None => layer.clone(),
        };
        assert_eq!(e.parent.as_deref(), Some(expected.as_str()), "{}", st.id);
        assert!(r.width > 0.0 && r.height > 0.0);
        let sideways = matches!(s.direction, Direction::LR | Direction::RL);
        match st.kind {
            StateKind::Start => {
                assert!(e.style.has_token("ellipse"));
                assert_eq!(r.width, r.height);
                assert!(e.style.get("fillColor").is_some_and(|c| c != "none"));
                assert_eq!(e.style.get("shape"), None);
            }
            StateKind::End => {
                assert!(e.style.has_token("ellipse"));
                assert_eq!(e.style.get("shape"), Some("endState"));
                assert_eq!(r.width, r.height);
            }
            StateKind::Choice => assert!(e.style.has_token("rhombus")),
            StateKind::Fork | StateKind::Join => {
                assert!(e.style.get("fillColor").is_some_and(|c| c != "none"));
                let (long, thick) = if sideways {
                    (r.height, r.width)
                } else {
                    (r.width, r.height)
                };
                assert!(long >= 4.0 * thick, "{long} by {thick}\n{source}");
            }
            StateKind::State => assert_eq!(e.style.get("rounded"), Some("1")),
            StateKind::Composite => {}
        }
        // As wide as the label needs. A bar across a sideways diagram is thin.
        let bar = matches!(st.kind, StateKind::Fork | StateKind::Join);
        if !(bar && sideways) {
            let needs = fonts().layout(&st.label, &text, None).width;
            assert!(
                r.width >= needs,
                "{} is {} wide, needs {needs}",
                st.id,
                r.width
            );
        }
        if !st.descriptions.is_empty() {
            let parts: Vec<&Element> = page
                .elements()
                .iter()
                .filter(|p| role(p) == Some(&format!("part:state:{}", st.id)))
                .collect();
            let lines = st.descriptions.join("\n");
            let shown = parts
                .iter()
                .find(|p| p.label == lines)
                .unwrap_or_else(|| panic!("the descriptions of {} are not drawn", st.id));
            assert_eq!(shown.parent.as_deref(), Some(e.id.as_str()));
            let at = bounds(&page, shown);
            assert!(contains(r, at));
            // In a composite they stand clear of the states it holds.
            for (other, o) in rect.iter().enumerate() {
                if inside(other, i) {
                    assert!(
                        !overlap(at, *o),
                        "the descriptions of {} overlap {}\n{source}",
                        st.id,
                        s.states[other].id
                    );
                }
            }
            let small = TextStyle { size: 12.0, ..text };
            assert!(r.width >= fonts().layout(&lines, &small, None).width);
        }
    }

    // No two states overlap unless one contains the other; a composite contains its
    // states.
    for a in 0..n {
        for b in a + 1..n {
            if inside(a, b) {
                assert!(
                    contains(rect[b], rect[a]),
                    "{} in {}\n{source}",
                    s.states[a].id,
                    s.states[b].id
                );
            } else if inside(b, a) {
                assert!(
                    contains(rect[a], rect[b]),
                    "{} in {}\n{source}",
                    s.states[b].id,
                    s.states[a].id
                );
            } else {
                assert!(
                    !overlap(rect[a], rect[b]),
                    "{} and {} overlap: {:?} {:?}\n{source}",
                    s.states[a].id,
                    s.states[b].id,
                    rect[a],
                    rect[b]
                );
            }
        }
    }

    // The transitions: connected to their ends, labelled, pointing ahead.
    let pairs: Vec<(usize, usize)> = s
        .transitions
        .iter()
        .map(|t| (index[t.from.as_str()], index[t.to.as_str()]))
        .collect();
    let cycle = cycles(n, &pairs);
    for (i, t) in s.transitions.iter().enumerate() {
        let e = one(&page, &format!("transition:{i}"));
        let (a, b) = pairs[i];
        assert_eq!(e.kind, ElementKind::Edge);
        assert_eq!(e.source.as_deref(), Some(elements[a].id.as_str()));
        assert_eq!(e.target.as_deref(), Some(elements[b].id.as_str()));
        assert_eq!(e.label, t.label.clone().unwrap_or_default());
        assert_ne!(e.style.get("endArrow"), Some("none"));
        if directed && cycle[a] != cycle[b] {
            assert!(
                ahead(s.direction, rect[a], rect[b]) > 0.0,
                "{} --> {} runs against {:?}: {:?} {:?}\n{source}",
                t.from,
                t.to,
                s.direction,
                rect[a],
                rect[b]
            );
        }
    }

    // The notes: on their side, clear of every state and of each other, joined to
    // their state.
    let small = TextStyle { size: 12.0, ..text };
    let mut note_rects: Vec<Rect> = Vec::new();
    for (k, note) in s.notes.iter().enumerate() {
        let e = one(&page, &format!("note:{k}"));
        let r = bounds(&page, e);
        let st = index[note.state.as_str()];
        assert_eq!(e.label, note.text);
        assert!(r.width >= fonts().layout(&note.text, &small, None).width);
        match note.placement {
            StateNotePlacement::Left => assert!(
                r.x + r.width < rect[st].x,
                "note {k} is not left of {}\n{source}",
                note.state
            ),
            StateNotePlacement::Right => assert!(
                r.x > rect[st].x + rect[st].width,
                "note {k} is not right of {}\n{source}",
                note.state
            ),
        }
        for (other, &o) in rect.iter().enumerate() {
            if overlap(r, o) {
                // Only a composite around the note's state may hold the note.
                assert!(
                    inside(st, other) && contains(o, r),
                    "note {k} overlaps {}: {r:?} {o:?}\n{source}",
                    s.states[other].id
                );
            }
        }
        for (j, &o) in note_rects.iter().enumerate() {
            assert!(!overlap(r, o), "notes {j} and {k} overlap\n{source}");
        }
        note_rects.push(r);
        let link = one(&page, &format!("part:note:{k}"));
        assert_eq!(link.kind, ElementKind::Edge);
        let joined = [link.source.as_deref(), link.target.as_deref()];
        assert!(joined.contains(&Some(e.id.as_str())));
        assert!(joined.contains(&Some(elements[st].id.as_str())));
    }

    // The same source gives the same file, which reads back.
    let written = file(page);
    assert_eq!(written, file(drawn(source).1), "{source}");
    let read = diagrove_compat_drawio::import_str(&written).expect("the file reads back");
    assert_eq!(read.document.pages.len(), 1);
}

const MACHINE: &str = "stateDiagram-v2
    [*] --> Idle
    Idle --> Active : start
    state Active {
        [*] --> Running
        Running --> Paused : pause
        Paused --> Running : resume
        Running --> [*]
        state Deep {
            [*] --> x
            x --> [*]
        }
        Paused --> Deep
    }
    Active --> check
    state check <<choice>>
    check --> Idle : retry
    check --> forked : ok
    state forked <<fork>>
    forked --> A
    forked --> B
    state joined <<join>>
    A --> joined
    B --> joined
    joined --> Done
    Done : All work finished
    Done : second line
    Done --> [*]
    note right of Idle : waiting for input
    note left of Active
        a composite
        with a note
    end note
    note left of A : left note
    note left of A : another
    note right of Deep : deep inside
";

fn turned(source: &str, direction: &str) -> String {
    source.replacen('\n', &format!("\n    direction {direction}\n"), 1)
}

#[test]
fn a_whole_machine_in_every_direction() {
    for direction in ["TB", "BT", "LR", "RL"] {
        check(&turned(MACHINE, direction), false);
    }
}

#[test]
fn transitions_point_in_the_direction() {
    let source = "stateDiagram-v2
    [*] --> a
    a --> b : one
    a --> c
    b --> d
    c --> d
    state k <<choice>>
    d --> k
    k --> e : yes
    k --> f : no
    state C {
        [*] --> g
        g --> h
        h --> [*]
    }
    e --> g
    h --> f
    f --> [*]
    note left of b : beside b
    note right of g
        beside g
        on two lines
        or three
    end note
";
    for direction in ["TB", "BT", "LR", "RL"] {
        check(&turned(source, direction), true);
    }
    // Into and out of a composite that no other transition crosses.
    let source = "stateDiagram-v2
    [*] --> Work
    state Work {
        [*] --> a
        a --> b
        b --> [*]
    }
    Work --> Rest
    Rest --> [*]
    note right of Work : a note
";
    for direction in ["TB", "BT", "LR", "RL"] {
        check(&turned(source, direction), true);
    }
}

#[test]
fn start_end_choice_and_bars() {
    for (direction, wide) in [("TB", true), ("BT", true), ("LR", false), ("RL", false)] {
        let source = format!(
            "stateDiagram-v2\n direction {direction}\n state f <<fork>>\n state j <<join>>\n state c <<choice>>\n [*] --> f\n f --> a\n f --> b\n a --> j\n b --> j\n j --> c\n c --> [*]\n"
        );
        check(&source, true);
        let (_, page) = drawn(&source);
        for id in ["f", "j"] {
            let e = one(&page, &format!("state:{id}"));
            let r = bounds(&page, e);
            assert_eq!(r.width > r.height, wide, "{direction}");
            // Filled, and the name is not drawn over the bar.
            assert_eq!(e.style.get("fillColor"), Some("#333333"));
            assert!(e.style.flag("noLabel", false));
        }
        let start = one(&page, "state:root_start");
        assert!(start.style.has_token("ellipse"));
        assert_eq!(start.style.get("fillColor"), Some("#333333"));
        let end = one(&page, "state:root_end");
        assert_eq!(end.style.get("shape"), Some("endState"));
        assert!(one(&page, "state:c").style.has_token("rhombus"));
    }
}

#[test]
fn styles_map_to_draw_io() {
    let (_, page) = drawn(
        "stateDiagram-v2\n classDef hot fill:#f96,stroke:#933,stroke-width:2px,color:#fff,stroke-dasharray:4 2\n a:::hot --> b\n style b fill:#dfd\n state f <<fork>>\n class f hot\n b --> f\n [*]:::hot --> a\n",
    );
    let a = &one(&page, "state:a").style;
    assert_eq!(a.get("fillColor"), Some("#f96"));
    assert_eq!(a.get("strokeColor"), Some("#933"));
    assert_eq!(a.get("strokeWidth"), Some("2"));
    assert_eq!(a.get("fontColor"), Some("#fff"));
    assert_eq!(a.get("dashed"), Some("1"));
    assert_eq!(a.get("rounded"), Some("1"));
    assert_eq!(one(&page, "state:b").style.get("fillColor"), Some("#dfd"));
    // A bar and a start stay filled as they are.
    assert_eq!(
        one(&page, "state:f").style.get("fillColor"),
        Some("#333333")
    );
    assert_eq!(
        one(&page, "state:root_start").style.get("fillColor"),
        Some("#333333")
    );
}

#[test]
fn a_composite_is_a_container_of_its_states() {
    let (_, page) = drawn(
        "stateDiagram-v2\n state \"The outer one\" as Outer {\n  a --> b\n  state Inner {\n   c --> d\n  }\n  b --> c\n }\n state Empty {\n }\n Outer --> Empty\n",
    );
    let outer = one(&page, "state:Outer");
    assert_eq!(outer.label, "The outer one");
    assert_eq!(outer.style.get("container"), Some("1"));
    let inner = one(&page, "state:Inner");
    assert_eq!(inner.parent.as_deref(), Some(outer.id.as_str()));
    assert_eq!(
        one(&page, "state:c").parent.as_deref(),
        Some(inner.id.as_str())
    );
    // The container precedes what it holds, as draw.io expects.
    let position = |id: &str| page.elements().iter().position(|e| e.id == id).unwrap();
    assert!(position(&outer.id) < position(&inner.id));
    assert!(position(&inner.id) < position(&one(&page, "state:c").id));
    check(
        "stateDiagram-v2\n state Outer {\n  a --> b\n  state Inner {\n   c --> d\n  }\n  b --> c\n }\n state Empty {\n }\n Outer --> Empty\n",
        false,
    );
}

#[test]
fn a_composite_shows_its_descriptions() {
    let source = "stateDiagram-v2
    state Playing {
        [*] --> Loud
        Loud --> Quiet : turn down
        state Inner {
            x --> y
        }
        Quiet --> Inner
    }
    Playing : sound comes out
    Playing : and a much longer second line than the states need
    Inner : one line is the label
    state \"Named\" as Other {
        z
    }
    Other : described
    [*] --> Playing
    Playing --> Other
    note left of Playing : a note
";
    for direction in ["TB", "BT", "LR", "RL"] {
        let source = turned(source, direction);
        check(&source, false);
        let (s, page) = drawn(&source);
        let playing = s.states.iter().find(|st| st.id == "Playing").unwrap();
        assert_eq!(playing.label, "Playing");
        assert_eq!(playing.descriptions.len(), 2);
        let frame = one(&page, "state:Playing");
        let parts: Vec<&Element> = page
            .elements()
            .iter()
            .filter(|e| role(e) == Some("part:state:Playing"))
            .collect();
        let text = parts
            .iter()
            .find(|e| !e.label.is_empty())
            .expect("the descriptions are drawn");
        // Each description is a whole line, in order.
        assert_eq!(
            text.label,
            "sound comes out\nand a much longer second line than the states need"
        );
        assert_eq!(text.parent.as_deref(), Some(frame.id.as_str()));
        let small = TextStyle {
            size: 12.0,
            bold: false,
            italic: false,
        };
        let needs = fonts().layout(&text.label, &small, None);
        let at = bounds(&page, text);
        assert!(at.width >= needs.width && at.height >= needs.height);
        // Below the label's room, above the first state.
        assert!(at.y > bounds(&page, frame).y);
        let other = one(&page, "state:Other");
        assert_eq!(other.label, "Named");
        assert!(page
            .elements()
            .iter()
            .any(|e| role(e) == Some("part:state:Other") && e.label == "described"));
        // One description is the label and is not drawn twice.
        assert_eq!(one(&page, "state:Inner").label, "one line is the label");
        assert!(!page
            .elements()
            .iter()
            .any(|e| role(e) == Some("part:state:Inner")));
    }
}

#[test]
fn transitions_to_and_from_composites_are_drawn() {
    for source in [
        // To its own composite, a composite to itself, and to a state inside.
        "stateDiagram-v2\n state C {\n  a --> C : up\n  a --> b\n }\n C --> C : again\n x --> b\n C --> x\n",
        // Composites that share a start id with a state.
        "stateDiagram-v2\n C_start --> y\n state C {\n  [*] --> a\n }\n",
        // The same composite opened twice, and a composite inside itself by name.
        "stateDiagram-v2\n state C {\n  a\n }\n state C {\n  b --> a\n  state C {\n   c\n  }\n }\n",
        // Notes on a composite, on both sides, and on its states.
        "stateDiagram-v2\n direction LR\n state C {\n  a --> b\n  note left of a : in\n }\n note left of C : one\n note right of C : two\n note left of C : three\n z --> C\n C --> w\n b --> w\n",
        "stateDiagram-v2\n state C {\n  a --> b\n  note left of a : in\n }\n note left of C : one\n note right of C : two<br>lines<br>and<br>more<br>and<br>more<br>and<br>more\n z --> C\n C --> w\n b --> w\n",
        // Notes on a start by its id, a choice and a bar.
        "stateDiagram-v2\n [*] --> c\n state c <<choice>>\n state f <<fork>>\n c --> f\n note left of root_start : s\n note right of c : c\n note left of f : f\n note right of f : g\n",
    ] {
        for direction in ["TB", "BT", "LR", "RL"] {
            check(&turned(source, direction), false);
        }
    }
}

#[test]
fn a_structure_built_by_hand_is_drawn() {
    // Parents that are no composites, name each other or nothing, and ends and notes
    // that name no state: nothing fails, and what can be drawn is.
    let json = serde_json::json!({
        "type": "state", "direction": "LR",
        "states": [
            {"id": "a", "label": "A", "descriptions": [], "kind": "composite", "parent": "b", "classes": [], "style": {}},
            {"id": "b", "label": "B", "descriptions": ["x"], "kind": "composite", "parent": "a", "classes": [], "style": {}},
            {"id": "c", "label": "C", "descriptions": [], "kind": "state", "parent": "nobody", "classes": [], "style": {"fill": "a;b=c"}},
            {"id": "d", "label": "", "descriptions": [], "kind": "state", "parent": "c", "classes": [], "style": {}},
            {"id": "d", "label": "again", "descriptions": [], "kind": "fork", "parent": "d", "classes": [], "style": {}},
        ],
        "transitions": [{"from": "a", "to": "ghost", "label": "t"}, {"from": "c", "to": "d", "label": null}],
        "notes": [{"state": "ghost", "placement": "left", "text": "n"}, {"state": "a", "placement": "right", "text": "m"}],
    });
    let Diagram::State(s) = serde_json::from_value::<Diagram>(json).unwrap() else {
        panic!()
    };
    let page = diagrove_mermaid::state::layout(&s, fonts()).unwrap();
    assert!(page.elements().iter().any(|e| role(e) == Some("state:c")));
    assert!(page
        .elements()
        .iter()
        .any(|e| role(e) == Some("transition:1")));
    assert!(!page
        .elements()
        .iter()
        .any(|e| role(e) == Some("transition:0")));
    assert!(page.elements().iter().any(|e| role(e) == Some("note:1")));
    let _ = file(page);
}

#[test]
fn a_large_diagram_is_drawn() {
    let mut source = String::from("stateDiagram-v2\n direction LR\n");
    for i in 0..1500 {
        source.push_str(&format!("s{i} --> s{} : t{i}\n", (i * 7 + 3) % 1500));
        if i % 100 == 0 {
            source.push_str(&format!(
                "state g{i} {{\n [*] --> m{i}\n m{i} --> [*]\n}}\nnote left of s{i} : note {i}\n"
            ));
        }
    }
    let start = std::time::Instant::now();
    let (s, page) = drawn(&source);
    assert!(start.elapsed() < std::time::Duration::from_secs(60));
    let roles = page.elements().iter().filter(|e| role(e).is_some()).count();
    assert_eq!(
        roles,
        s.states.len() + s.transitions.len() + 2 * s.notes.len()
    );
    // The states outside composites keep apart.
    let rects: Vec<Rect> = s
        .states
        .iter()
        .filter(|st| st.parent.is_none())
        .map(|st| bounds(&page, one_of(&page, &format!("state:{}", st.id))))
        .collect();
    for (i, a) in rects.iter().enumerate() {
        assert!(a.width > 0.0 && a.height > 0.0);
        for b in &rects[i + 1..] {
            assert!(!overlap(*a, *b), "{a:?} {b:?}");
        }
    }
}

fn one_of<'a>(page: &'a Page, wanted: &str) -> &'a Element {
    page.elements()
        .iter()
        .find(|e| role(e) == Some(wanted))
        .unwrap_or_else(|| panic!("no {wanted}"))
}

#[test]
fn the_demo_sources_are_drawn() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/demo");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("state-") && name.ends_with(".mmd") {
            check(&std::fs::read_to_string(&path).unwrap(), false);
            seen += 1;
        }
    }
    assert!(seen >= 4, "{seen} state demo sources");
}

// ---- live blocks ------------------------------------------------------------------

fn block_page(source: &str, rect: (f64, f64, f64, f64)) -> Page {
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
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    page.push(Element {
        label: source.to_owned(),
        style: Style::parse("fillColor=none;strokeColor=none;"),
        metadata: vec![(ROLE.to_owned(), "block".to_owned())],
        geometry: Some(Geometry {
            x: rect.0,
            y: rect.1,
            width: rect.2,
            height: rect.3,
            ..Geometry::default()
        }),
        ..element("blk", Some("1"), ElementKind::Shape)
    });
    page
}

#[test]
fn a_live_block_holds_a_state_diagram() {
    let natural = live::check(MACHINE).expect("the source is accepted");
    assert!(natural.width > 0.0 && natural.height > 0.0);
    // Half the natural size: the diagram is scaled to fit and stays inside the block.
    let (w, h) = (natural.width / 2.0, natural.height / 2.0);
    let page = block_page(MACHINE, (100.0, 50.0, w, h));
    let expanded = live::expand(&page);
    let generated: Vec<&Element> = expanded
        .page
        .elements()
        .iter()
        .filter(|e| role(e).is_some_and(|r| r != "block"))
        .collect();
    let (s, _) = drawn(MACHINE);
    let states = generated
        .iter()
        .filter(|e| role(e).is_some_and(|r| r.starts_with("state:")))
        .count();
    assert_eq!(states, s.states.len());
    let frame = Rect::new(100.0, 50.0, w, h);
    for e in generated {
        assert!(!role(e).unwrap().starts_with("error"), "{:?}", role(e));
        if e.kind == ElementKind::Shape {
            let r = bounds(&expanded.page, e);
            assert!(
                r.x >= frame.x - 0.5
                    && r.y >= frame.y - 0.5
                    && r.x + r.width <= frame.x + frame.width + 0.5
                    && r.y + r.height <= frame.y + frame.height + 0.5,
                "{:?} leaves the block: {r:?}",
                role(e)
            );
        }
    }
    // The file form keeps the source and reads back to the same block.
    let written = diagrove_compat_drawio::export(&Document {
        pages: vec![page.clone()],
        ..Document::default()
    });
    assert!(written.contains("stateDiagram-v2"));
    let read = diagrove_compat_drawio::import_str(&written).unwrap();
    let again = live::expand(&read.document.pages[0]);
    assert_eq!(again.page.elements().len(), expanded.page.elements().len());
    // A refused state source is an error, not a drawing.
    assert!(live::check("stateDiagram-v2\n state A {\n a\n --\n b\n }\n").is_err());
}

// ---- generated diagrams -----------------------------------------------------------

#[derive(Clone, Debug)]
struct Shape {
    direction: &'static str,
    /// For each state, the composite it is in (an earlier composite) and its kind.
    states: Vec<(Option<usize>, u8)>,
    /// Composites: each with the composite it is in, if any (an earlier one).
    composites: Vec<Option<usize>>,
    edges: Vec<(usize, usize, bool)>,
    notes: Vec<(usize, bool, u8)>,
    /// Each composite: whether it has a start and an end of its own.
    stars: Vec<(bool, bool)>,
}

fn shape() -> impl Strategy<Value = Shape> {
    (1usize..9, 0usize..4).prop_flat_map(|(n, m)| {
        let composites: Vec<BoxedStrategy<Option<usize>>> = (0..m)
            .map(|c| {
                if c == 0 {
                    Just(None).boxed()
                } else {
                    prop::option::of(0..c).boxed()
                }
            })
            .collect();
        let state = if m == 0 {
            (Just(None), 0u8..8).boxed()
        } else {
            (prop::option::of(0..m), 0u8..8).boxed()
        };
        (
            prop::sample::select(vec!["TB", "BT", "LR", "RL"]),
            prop::collection::vec(state, n),
            composites,
            prop::collection::vec((0..n, 0..n, any::<bool>()), 0..12),
            prop::collection::vec((0..n, any::<bool>(), 0u8..3), 0..4),
            prop::collection::vec((any::<bool>(), any::<bool>()), m),
        )
            .prop_map(
                |(direction, states, composites, edges, notes, stars)| Shape {
                    direction,
                    states,
                    composites,
                    edges,
                    notes,
                    stars,
                },
            )
    })
}

fn source(s: &Shape) -> String {
    fn body(s: &Shape, at: Option<usize>, out: &mut String) {
        for (i, &(parent, kind)) in s.states.iter().enumerate() {
            if parent != at {
                continue;
            }
            match kind {
                0 => out.push_str(&format!("state s{i} <<choice>>\n")),
                1 => out.push_str(&format!("state s{i} <<fork>>\n")),
                2 => out.push_str(&format!("state \"A longer name {i}\" as s{i}\n")),
                3 => out.push_str(&format!("s{i} : first line\ns{i} : second\n")),
                _ => out.push_str(&format!("s{i}\n")),
            }
        }
        for (c, &parent) in s.composites.iter().enumerate() {
            if parent != at {
                continue;
            }
            if s.stars[c].0 != s.stars[c].1 {
                out.push_str(&format!("g{c} : described\ng{c} : on two lines\n"));
            }
            out.push_str(&format!("state g{c} {{\n"));
            body(s, Some(c), out);
            // A start and an end of the composite's own, on a state inside it.
            if let Some(i) = s.states.iter().position(|&(p, _)| p == Some(c)) {
                if s.stars[c].0 {
                    out.push_str(&format!("[*] --> s{i}\n"));
                }
                if s.stars[c].1 {
                    out.push_str(&format!("s{i} --> [*]\n"));
                }
            }
            out.push_str("}\n");
        }
    }
    let mut out = format!("stateDiagram-v2\ndirection {}\n", s.direction);
    body(s, None, &mut out);
    out.push_str("[*] --> s0\n");
    for &(a, b, label) in &s.edges {
        out.push_str(&format!("s{a} --> s{b}"));
        out.push_str(if label { " : goes on\n" } else { "\n" });
    }
    for &(i, left, lines) in &s.notes {
        let side = if left { "left" } else { "right" };
        match lines {
            0 => out.push_str(&format!("note {side} of s{i} : n\n")),
            1 => out.push_str(&format!("note {side} of s{i} : a longer note\n")),
            _ => out.push_str(&format!(
                "note {side} of s{i}\n one\n two\n three\n four\nend note\n"
            )),
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Transitions join states only, so they also point in the direction.
    #[test]
    fn the_layout_rules_hold(s in shape()) {
        check(&source(&s), true);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// Whatever parses is drawn: transitions may end at composites, composites may
    /// repeat, be empty or name each other, and notes may stand anywhere.
    #[test]
    fn whatever_parses_is_drawn(pieces in prop::collection::vec(prop::sample::select(vec![
        "a", "b", "c", "d", "g1", "g2", "g3", " --> ", " --> ", " --> ", "[*]", " : text", "\n", "\n", "\n",
        "state g1 {\n", "state g2 {\n", "state g3 {\n", "\n}\n", "\n}\n", "state a <<choice>>\n",
        "state b <<fork>>\n", "state \"Long text\" as c\n", "\nnote left of a : n\n",
        "\nnote right of g1 : m\n", "\nnote left of g2\n x\n y\nend note\n", "\nnote right of d : k\n",
        "\ndirection LR\n", "\ndirection BT\n", "\ndirection RL\n", "\nd : described\n", "\ng1 : first\n", "\ng1 : second\n", "\ng2 : only\n",
    ]), 0..40)) {
        let source = format!("stateDiagram-v2\n{}", pieces.concat());
        if diagrove_mermaid::structure(&source).is_ok() {
            check(&source, false);
        }
    }
}
