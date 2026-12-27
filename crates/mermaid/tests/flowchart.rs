//! The flowchart parser against docs/specs/06-mermaid.md, "Structure: flowchart" and
//! "Bad source". Every source here is written for this project.

use std::time::{Duration, Instant};

use diagrove_mermaid::structure::{
    Direction, Edge, EdgeEnd, EdgeLine, Flowchart, NodeShape, Subgraph,
};
use diagrove_mermaid::{structure, Diagram, Error, ErrorKind};
use proptest::prelude::*;

fn flow(source: &str) -> Flowchart {
    match structure(source) {
        Ok(Diagram::Flowchart(f)) => f,
        Ok(_) => panic!("not a flowchart: {source}"),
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

fn ids(f: &Flowchart) -> Vec<&str> {
    f.nodes.iter().map(|n| n.id.as_str()).collect()
}

fn ends(f: &Flowchart) -> Vec<(&str, &str)> {
    f.edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect()
}

fn only_edge(source: &str) -> Edge {
    let f = flow(source);
    assert_eq!(f.edges.len(), 1, "{source}");
    f.edges[0].clone()
}

fn sub<'a>(f: &'a Flowchart, id: &str) -> &'a Subgraph {
    f.subgraphs
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no subgraph {id}"))
}

// ---- header ---------------------------------------------------------------------

#[test]
fn directions() {
    for (text, direction) in [
        ("flowchart TB", Direction::TB),
        ("flowchart TD", Direction::TB),
        ("graph BT", Direction::BT),
        ("graph LR", Direction::LR),
        ("flowchart RL", Direction::RL),
        ("flowchart", Direction::TB),
        ("graph", Direction::TB),
        ("graph >", Direction::LR),
        ("graph <", Direction::RL),
        ("graph ^", Direction::BT),
        ("graph v", Direction::TB),
    ] {
        let f = flow(&format!("{text}\n  one --> two\n"));
        assert_eq!(f.direction, direction, "{text}");
        assert_eq!(ids(&f), ["one", "two"], "{text}");
    }
}

#[test]
fn statements_on_the_header_line() {
    let f = flow("graph LR; p --> q; q --> r");
    assert_eq!(f.direction, Direction::LR);
    assert_eq!(ends(&f), [("p", "q"), ("q", "r")]);
    parse_error("graph LR p --> q", 1);
    parse_error("flowchart sideways\n p --> q", 1);
    parse_error("flowchart TBX\n p --> q", 1);
}

// ---- nodes ----------------------------------------------------------------------

#[test]
fn all_fourteen_shapes() {
    let f = flow(
        "flowchart TD
            s1[Plain box]
            s2(Soft box)
            s3([Pill])
            s4[[Routine]]
            s5[(Store)]
            s6((Ring))
            s7>Banner]
            s8{Choice}
            s9{{Six sides}}
            s10[/Leaning right/]
            s11[\\Leaning left\\]
            s12[/Wide foot\\]
            s13[\\Wide head/]
            s14(((Target)))
        ",
    );
    let got: Vec<(&str, NodeShape)> = f
        .nodes
        .iter()
        .map(|n| (n.label.as_str(), n.shape))
        .collect();
    assert_eq!(
        got,
        [
            ("Plain box", NodeShape::Rect),
            ("Soft box", NodeShape::Round),
            ("Pill", NodeShape::Stadium),
            ("Routine", NodeShape::Subroutine),
            ("Store", NodeShape::Cylinder),
            ("Ring", NodeShape::Circle),
            ("Banner", NodeShape::Asymmetric),
            ("Choice", NodeShape::Diamond),
            ("Six sides", NodeShape::Hexagon),
            ("Leaning right", NodeShape::LeanRight),
            ("Leaning left", NodeShape::LeanLeft),
            ("Wide foot", NodeShape::Trapezoid),
            ("Wide head", NodeShape::InvTrapezoid),
            ("Target", NodeShape::DoubleCircle),
        ]
    );
}

#[test]
fn a_bare_id_is_its_own_label_and_a_later_label_replaces_it() {
    let f = flow("flowchart LR\n kettle --> cup\n kettle(Kettle on)\n cup\n");
    assert_eq!(ids(&f), ["kettle", "cup"]);
    assert_eq!(f.nodes[0].label, "Kettle on");
    assert_eq!(f.nodes[0].shape, NodeShape::Round);
    assert_eq!(f.nodes[1].label, "cup");
    assert_eq!(f.nodes[1].shape, NodeShape::Rect);
    // A later bare mention changes nothing.
    let f = flow("flowchart LR\n kettle{Hot?}\n kettle --> cup\n");
    assert_eq!(
        (f.nodes[0].label.as_str(), f.nodes[0].shape),
        ("Hot?", NodeShape::Diamond)
    );
}

#[test]
fn label_text() {
    let f = flow(
        "flowchart TD
            q1[\"Costs (net) [EUR]\"]
            q2[first<br>second<br/>third<BR />fourth]
            q3[\"Say #quot;hi#quot; to #35;7\"]
            q4[  padded  ]
            q5[\"a
b\"]
            q6[semi; colon: and - dashes]
        ",
    );
    let labels: Vec<&str> = f.nodes.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Costs (net) [EUR]",
            "first\nsecond\nthird\nfourth",
            "Say \"hi\" to #7",
            "padded",
            "a\nb",
            "semi; colon: and - dashes",
        ]
    );
}

#[test]
fn ids_take_many_characters() {
    let f = flow("flowchart LR\n step-1 --> step_2.b --> 3rd --> Ünïcode --> default\n");
    assert_eq!(ids(&f), ["step-1", "step_2.b", "3rd", "Ünïcode", "default"]);
    // `&` without blanks is part of an id.
    let f = flow("flowchart LR\n r&d --> ops\n");
    assert_eq!(ids(&f), ["r&d", "ops"]);
}

// ---- links ----------------------------------------------------------------------

#[test]
fn link_lines_and_ends() {
    use EdgeEnd::{Arrow, Circle, Cross, None as Open};
    use EdgeLine::{Dotted, Invisible, Normal, Thick};
    for (link, line, start, end, length) in [
        ("-->", Normal, Open, Arrow, 1),
        ("---", Normal, Open, Open, 1),
        ("--->", Normal, Open, Arrow, 2),
        ("----", Normal, Open, Open, 2),
        ("----->", Normal, Open, Arrow, 4),
        ("-.->", Dotted, Open, Arrow, 1),
        ("-.-", Dotted, Open, Open, 1),
        ("-..->", Dotted, Open, Arrow, 2),
        ("-...-", Dotted, Open, Open, 3),
        ("==>", Thick, Open, Arrow, 1),
        ("===", Thick, Open, Open, 1),
        ("====>", Thick, Open, Arrow, 3),
        ("~~~", Invisible, Open, Open, 1),
        ("--o", Normal, Open, Circle, 1),
        ("--x", Normal, Open, Cross, 1),
        ("<-->", Normal, Arrow, Arrow, 1),
        ("o--o", Normal, Circle, Circle, 1),
        ("x--x", Normal, Cross, Cross, 1),
        ("<-.->", Dotted, Arrow, Arrow, 1),
        ("<==>", Thick, Arrow, Arrow, 1),
        ("o==o", Thick, Circle, Circle, 1),
        ("x-.-x", Dotted, Cross, Cross, 1),
        ("<--->", Normal, Arrow, Arrow, 2),
    ] {
        let e = only_edge(&format!("flowchart LR\n  left {link} right\n"));
        assert_eq!(
            (e.line, e.start, e.end, e.length),
            (line, start, end, length),
            "{link}"
        );
        assert_eq!(
            (e.from.as_str(), e.to.as_str(), e.label),
            ("left", "right", None),
            "{link}"
        );
    }
}

#[test]
fn links_without_blanks() {
    let e = only_edge("flowchart LR\n A-->B\n");
    assert_eq!((e.from.as_str(), e.to.as_str()), ("A", "B"));
    let e = only_edge("flowchart LR\n A---oB\n");
    assert_eq!((e.to.as_str(), e.end), ("B", EdgeEnd::Circle));
    let e = only_edge("flowchart LR\n A--xB\n");
    assert_eq!((e.to.as_str(), e.end), ("B", EdgeEnd::Cross));
    // With a blank the `o` belongs to the id.
    let e = only_edge("flowchart LR\n A --- oB\n");
    assert_eq!((e.to.as_str(), e.end), ("oB", EdgeEnd::None));
}

#[test]
fn link_labels() {
    for (text, label, line, end, length) in [
        (
            "m -->|go on| n",
            "go on",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m -- go on --> n",
            "go on",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m -- go on --- n",
            "go on",
            EdgeLine::Normal,
            EdgeEnd::None,
            1,
        ),
        (
            "m -. go on .-> n",
            "go on",
            EdgeLine::Dotted,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m == go on ==> n",
            "go on",
            EdgeLine::Thick,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m ==>|go on| n",
            "go on",
            EdgeLine::Thick,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m -.->|go on| n",
            "go on",
            EdgeLine::Dotted,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m -- go on ---> n",
            "go on",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            2,
        ),
        (
            "m -->|\"a (b) | c\"| n",
            "a (b) | c",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m -- \"quoted --> text\" --> n",
            "quoted --> text",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            1,
        ),
        (
            "m --o|two<br>lines| n",
            "two\nlines",
            EdgeLine::Normal,
            EdgeEnd::Circle,
            1,
        ),
        (
            "m -- yes-no --> n",
            "yes-no",
            EdgeLine::Normal,
            EdgeEnd::Arrow,
            1,
        ),
    ] {
        let e = only_edge(&format!("flowchart TD\n  {text}\n"));
        assert_eq!(e.label.as_deref(), Some(label), "{text}");
        assert_eq!((e.line, e.end, e.length), (line, end, length), "{text}");
        assert_eq!((e.from.as_str(), e.to.as_str()), ("m", "n"), "{text}");
    }
    let e = only_edge("flowchart TD\n m <-- both --> n\n");
    assert_eq!(
        (e.start, e.end, e.label.as_deref()),
        (EdgeEnd::Arrow, EdgeEnd::Arrow, Some("both"))
    );
}

#[test]
fn chains_and_ampersands() {
    let f = flow("flowchart LR\n a --> b -.-> c ==> d\n");
    assert_eq!(ends(&f), [("a", "b"), ("b", "c"), ("c", "d")]);
    assert_eq!(
        f.edges.iter().map(|e| e.line).collect::<Vec<_>>(),
        [EdgeLine::Normal, EdgeLine::Dotted, EdgeLine::Thick]
    );
    let f = flow("flowchart LR\n a & b --> c & d\n");
    assert_eq!(ends(&f), [("a", "c"), ("a", "d"), ("b", "c"), ("b", "d")]);
    assert_eq!(ids(&f), ["a", "b", "c", "d"]);
    let f = flow("flowchart LR\n in[In] & aux --> mix{Mix} -->|out| left & right\n");
    assert_eq!(
        ends(&f),
        [
            ("in", "mix"),
            ("aux", "mix"),
            ("mix", "left"),
            ("mix", "right")
        ]
    );
    assert_eq!(f.edges[2].label.as_deref(), Some("out"));
    assert_eq!(f.edges[0].label, None);
}

#[test]
fn a_link_may_continue_on_the_next_line() {
    let f = flow("flowchart TD\n a -->\n b\n c\n --> d\n");
    assert_eq!(ends(&f), [("a", "b"), ("c", "d")]);
}

#[test]
fn self_loops_and_repeats_are_kept() {
    let f = flow("flowchart TD\n a --> a\n a --> b\n a --> b\n");
    assert_eq!(ends(&f), [("a", "a"), ("a", "b"), ("a", "b")]);
}

// ---- separators and comments ----------------------------------------------------

#[test]
fn semicolons_and_comments() {
    let f = flow(
        "%% a note before anything
flowchart LR
    a --> b; b --> c %% after a statement
    %% a line of its own
    c --> d;
    d[Last] %% d[Not this]
",
    );
    assert_eq!(ends(&f), [("a", "b"), ("b", "c"), ("c", "d")]);
    assert_eq!(f.nodes[3].label, "Last");
}

#[test]
fn click_and_accessibility_lines_are_ignored() {
    let f = flow(
        "flowchart LR
    accTitle: A title
    accDescr: What it shows
    a --> b
    click a \"https://example.org\" \"tip\"
    click b call doIt()
",
    );
    assert_eq!(ids(&f), ["a", "b"]);
    assert!(f.nodes.iter().all(|n| n.classes.is_empty()));
}

// ---- subgraphs ------------------------------------------------------------------

#[test]
fn subgraph_ids_and_titles() {
    let f = flow(
        "flowchart TB
    subgraph kitchen [The kitchen]
        oven
    end
    subgraph hall
        coat
    end
    subgraph \"Back garden\"
        shed
    end
    subgraph Two words
        pond
    end
",
    );
    let got: Vec<(&str, &str)> = f
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("kitchen", "The kitchen"),
            ("hall", "hall"),
            ("subGraph0", "Back garden"),
            ("subGraph1", "Two words"),
        ]
    );
    assert_eq!(sub(&f, "kitchen").nodes, ["oven"]);
    assert_eq!(sub(&f, "subGraph1").nodes, ["pond"]);
    assert_eq!(ids(&f), ["oven", "coat", "shed", "pond"]);
}

#[test]
fn nesting_direction_and_order() {
    let f = flow(
        "flowchart LR
    subgraph outer [Outer]
        direction TB
        subgraph inner
            direction RL
            x --> y
        end
        z
    end
    w --> x
",
    );
    // In the order of their `subgraph` keywords.
    assert_eq!(f.subgraphs[0].id, "outer");
    assert_eq!(f.subgraphs[1].id, "inner");
    assert_eq!(f.subgraphs[0].direction, Some(Direction::TB));
    assert_eq!(f.subgraphs[1].direction, Some(Direction::RL));
    assert_eq!(f.subgraphs[0].subgraphs, ["inner"]);
    assert_eq!(f.subgraphs[0].nodes, ["z"]);
    assert_eq!(f.subgraphs[1].nodes, ["x", "y"]);
    assert!(f.subgraphs[1].subgraphs.is_empty());
    assert_eq!(f.direction, Direction::LR);
}

#[test]
fn a_node_belongs_to_one_subgraph() {
    let f = flow(
        "flowchart TD
    subgraph first
        shared --> a
    end
    subgraph second
        shared --> b
    end
",
    );
    assert_eq!(sub(&f, "first").nodes, ["shared", "a"]);
    assert_eq!(sub(&f, "second").nodes, ["b"]);
}

#[test]
fn a_node_first_seen_outside_is_in_no_subgraph() {
    let f = flow(
        "flowchart TB
    a --> b
    subgraph group
        b --> c
    end
",
    );
    assert_eq!(sub(&f, "group").nodes, ["c"]);
    // The innermost subgraph open at the first appearance has it.
    let f = flow(
        "flowchart TB
    subgraph outer
        p --> q
        subgraph inner
            q --> r --> p
            s
        end
        r --> t
    end
    subgraph late
        t --> s --> u
    end
",
    );
    assert_eq!(sub(&f, "outer").nodes, ["p", "q", "t"]);
    assert_eq!(sub(&f, "inner").nodes, ["r", "s"]);
    assert_eq!(sub(&f, "late").nodes, ["u"]);
    assert_eq!(sub(&f, "outer").subgraphs, ["inner"]);
}

#[test]
fn members_are_listed_in_source_order() {
    let f = flow(
        "flowchart LR
    subgraph group
        a --> b
        c & d --> e --> f
        subgraph two
            x
        end
        g
        subgraph one
            y
        end
    end
",
    );
    assert_eq!(sub(&f, "group").nodes, ["a", "b", "c", "d", "e", "f", "g"]);
    assert_eq!(sub(&f, "group").subgraphs, ["two", "one"]);
}

#[test]
fn generated_ids_count_only_themselves_in_keyword_order() {
    let f = flow(
        "flowchart TB
    subgraph named
        n1
    end
    subgraph Not a single word
        n2
    end
    subgraph also
        n3
    end
    subgraph Again two words
        n4
    end
",
    );
    let got: Vec<(&str, &str)> = f
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("named", "named"),
            ("subGraph0", "Not a single word"),
            ("also", "also"),
            ("subGraph1", "Again two words"),
        ]
    );
    // The outer keyword comes first, so the outer one is numbered first.
    let f = flow(
        "flowchart TB
    subgraph Outer box
        subgraph Inner box
            k
        end
    end
    subgraph
        m
    end
",
    );
    let got: Vec<(&str, &str)> = f
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("subGraph0", "Outer box"),
            ("subGraph1", "Inner box"),
            ("subGraph2", "subGraph2"),
        ]
    );
    assert_eq!(f.subgraphs[0].subgraphs, ["subGraph1"]);
}

#[test]
fn a_quoted_word_is_the_id() {
    let f = flow(
        "flowchart TB\n subgraph \"Team\"\n  t1\n end\n subgraph crew [\"The crew\"]\n  t2\n end\n",
    );
    let got: Vec<(&str, &str)> = f
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(got, [("Team", "Team"), ("crew", "The crew")]);
}

#[test]
fn a_bare_click_is_an_error() {
    parse_error("flowchart LR\n a --> b\n click\n", 3);
    parse_error("flowchart LR\n a --> b\n click   %% nothing\n b --> c\n", 3);
    parse_error("flowchart LR\n a --> b; click\n", 2);
    let f = flow("flowchart LR\n a --> b\n click a href \"https://example.org\"\n");
    assert!(f.nodes[0].classes.is_empty());
}

#[test]
fn mixed_link_ends() {
    let e = only_edge("flowchart LR\n a o--> b\n");
    assert_eq!(
        (e.start, e.end, e.length),
        (EdgeEnd::Circle, EdgeEnd::Arrow, 1)
    );
    let e = only_edge("flowchart LR\n a x--o b\n");
    assert_eq!(
        (e.start, e.end, e.length),
        (EdgeEnd::Cross, EdgeEnd::Circle, 1)
    );
    let e = only_edge("flowchart LR\n a <-- text --x b\n");
    assert_eq!(
        (e.start, e.end, e.label.as_deref()),
        (EdgeEnd::Arrow, EdgeEnd::Cross, Some("text"))
    );
    let e = only_edge("flowchart LR\n a <==== b\n");
    assert_eq!(
        (e.start, e.end, e.line, e.length),
        (EdgeEnd::Arrow, EdgeEnd::None, EdgeLine::Thick, 2)
    );
    let e = only_edge(&format!("flowchart LR\n a {}> b\n", "-".repeat(14)));
    assert_eq!(e.length, 13);
}

#[test]
fn an_edge_may_end_at_a_subgraph() {
    let f = flow(
        "flowchart TD
    subgraph pool [Workers]
        w1
        w2
    end
    queue --> pool
",
    );
    assert_eq!(ends(&f), [("queue", "pool")]);
    // The subgraph is no node.
    assert_eq!(ids(&f), ["w1", "w2", "queue"]);
}

// ---- classes and styles ---------------------------------------------------------

#[test]
fn class_definitions_classes_and_styles() {
    let f = flow(
        "flowchart LR
    classDef warm fill:#fdd,stroke:#c33,stroke-width:2px
    classDef bold,loud color:#111
    a:::warm --> b --> c
    class b,c bold
    class nobody warm
    style c fill:#eef,stroke-dasharray: 4 2
    style lone stroke:#000
",
    );
    assert_eq!(ids(&f), ["a", "b", "c", "lone"]);
    let a = &f.nodes[0];
    assert_eq!(a.classes, ["warm"]);
    assert_eq!(a.style.get("fill").map(String::as_str), Some("#fdd"));
    assert_eq!(a.style.get("stroke").map(String::as_str), Some("#c33"));
    assert_eq!(a.style.get("stroke-width").map(String::as_str), Some("2px"));
    let b = &f.nodes[1];
    assert_eq!(b.classes, ["bold"]);
    assert_eq!(b.style.get("color").map(String::as_str), Some("#111"));
    assert_eq!(b.style.len(), 1);
    let c = &f.nodes[2];
    assert_eq!(c.style.get("fill").map(String::as_str), Some("#eef"));
    assert_eq!(
        c.style.get("stroke-dasharray").map(String::as_str),
        Some("4 2")
    );
    assert_eq!(c.style.get("color").map(String::as_str), Some("#111"));
    assert_eq!(
        f.nodes[3].style.get("stroke").map(String::as_str),
        Some("#000")
    );
}

#[test]
fn a_style_overrides_a_class_and_a_later_class_an_earlier_one() {
    let f = flow(
        "flowchart LR
    classDef one fill:#111,stroke:#111
    classDef two fill:#222
    n:::one
    class n two
    style n stroke:#333
",
    );
    let n = &f.nodes[0];
    assert_eq!(n.classes, ["one", "two"]);
    assert_eq!(n.style.get("fill").map(String::as_str), Some("#222"));
    assert_eq!(n.style.get("stroke").map(String::as_str), Some("#333"));
}

#[test]
fn the_default_class_applies_to_every_node() {
    let f = flow("flowchart LR\n classDef default fill:#fafafa\n a --> b\n style b fill:#000\n");
    assert_eq!(
        f.nodes[0].style.get("fill").map(String::as_str),
        Some("#fafafa")
    );
    assert_eq!(
        f.nodes[1].style.get("fill").map(String::as_str),
        Some("#000")
    );
}

#[test]
fn link_styles() {
    let f = flow(
        "flowchart LR
    a --> b --> c --> d
    linkStyle default stroke:#999
    linkStyle 1 stroke:#f00,stroke-width:4px
    linkStyle 0,2 color:blue
",
    );
    assert_eq!(
        f.edges[0].style.get("stroke").map(String::as_str),
        Some("#999")
    );
    assert_eq!(
        f.edges[0].style.get("color").map(String::as_str),
        Some("blue")
    );
    assert_eq!(
        f.edges[1].style.get("stroke").map(String::as_str),
        Some("#f00")
    );
    assert_eq!(
        f.edges[1].style.get("stroke-width").map(String::as_str),
        Some("4px")
    );
    assert_eq!(
        f.edges[2].style.get("color").map(String::as_str),
        Some("blue")
    );
}

// ---- errors ---------------------------------------------------------------------

#[test]
fn parse_errors_name_the_first_wrong_line() {
    // An unclosed label runs into the next line's bracket.
    parse_error("flowchart TD\n a[Open\n b{x}\n", 3);
    parse_error("flowchart TD\n a --> b\n c[never closed\n", 3);
    parse_error("flowchart TD\n a[one]]\n", 2);
    parse_error("flowchart TD\n a(one]\n", 2);
    parse_error("flowchart TD\n a[]\n", 2);
    parse_error("flowchart TD\n a[say \"hi\"]\n", 2);
    parse_error("flowchart TD\n a --> b\n\n b -->\n", 4);
    parse_error("flowchart TD\n a b\n", 2);
    parse_error("flowchart TD\n a --> b\n --> \n", 3);
    parse_error("flowchart TD\n\n\n a -- never ends\n b\n", 4);
    parse_error("flowchart TD\n a -->|open b\n", 2);
    parse_error("flowchart TD\n a --> b\n end\n", 3);
    parse_error("flowchart TD\n subgraph one\n a --> b\n", 2);
    parse_error("flowchart TD\n a --> end\n", 2);
    parse_error("flowchart TD\n a & --> b\n", 2);
    parse_error("flowchart TD\n a --> b\n linkStyle 1 stroke:#000\n", 3);
    parse_error("flowchart TD\n a --> b\n linkStyle x stroke:#000\n", 3);
    parse_error("flowchart TD\n style a\n", 2);
    parse_error("flowchart TD\n classDef hot\n", 2);
    parse_error("flowchart TD\n a ==> b\n a = b\n", 3);
    parse_error("flowchart TD\n a -> b\n", 2);
    parse_error("flowchart TD\n a[\"open string]\n b\n", 2);
}

#[test]
fn line_numbers_count_the_source_as_given() {
    parse_error(
        "---\ntitle: T\n---\n%% note\n\nflowchart TD\n  a --> b\n\n  %% more\n  b --> [x]\n",
        10,
    );
}

#[test]
fn syntax_that_is_not_built_is_unsupported() {
    unsupported("flowchart TD\n a@{ shape: cyl }\n", 2);
    unsupported("flowchart TD\n a --> b\n b e1@--> c\n", 3);
    unsupported("flowchart TD\n a[\"`**bold** text`\"]\n", 2);
    unsupported("flowchart TD\n a --> b\n b[fa:fa-car Drive]\n", 3);
    unsupported("flowchart TD\n a(-oval-)\n", 2);
}

#[test]
fn the_fixtures() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/fixtures/mermaid");
    let expected = std::fs::read_to_string(format!("{dir}/expected.tsv")).unwrap();
    let mut seen = 0;
    for row in expected.lines().skip(1) {
        let cells: Vec<&str> = row.split('\t').collect();
        if cells[1] != "flowchart" {
            continue;
        }
        let source = std::fs::read_to_string(format!("{dir}/{}", cells[0])).unwrap();
        seen += 1;
        if cells[0].starts_with("malformed") {
            let e = refused(&source);
            assert_eq!((e.kind, e.line), (ErrorKind::Parse, 2), "{}", cells[0]);
            continue;
        }
        let f = flow(&source);
        let counts = [f.nodes.len(), f.edges.len(), f.subgraphs.len()];
        let want: Vec<usize> = cells[2..5].iter().map(|c| c.parse().unwrap()).collect();
        assert_eq!(counts.as_slice(), want.as_slice(), "{}", cells[0]);
    }
    assert_eq!(seen, 5);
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
    let mut chain = String::from("flowchart TD\n");
    let mut i = 0;
    while chain.len() < size {
        chain.push_str(&format!("  n{i} -->|label {i}| n{}\n", i + 1));
        i += 1;
    }
    let f = flow(&chain);
    assert_eq!(f.edges.len(), i);
    answered_in_time(&chain);

    let fill = |piece: &str| {
        let mut s = String::from("flowchart TD\n");
        while s.len() < size {
            s.push_str(piece);
        }
        s
    };
    for piece in [
        "a & ",
        "a --> ",
        "a -- ",
        "a[",
        "a[\"",
        "subgraph s\n",
        "subgraph s\nend\n",
        "a -- x -- ",
        "-",
        "- ",
        "=",
        ".",
        "a--",
        "o",
        "x ",
        "a:::b:::",
        "((((",
        "a[x] & ",
        "classDef a b:c,",
        "linkStyle 0,",
        "#a;",
        "\"",
        "a@",
        "%%",
        "direction ",
        "end ",
        "a ---- ",
        "<br>",
        "a -.",
        "a\n-->\n",
        "style a fill:#fff;\n",
        "a & b --> c & d\n",
    ] {
        answered_in_time(&fill(piece));
    }
    // Many nodes on both sides of one link.
    let side = (0..3000)
        .map(|i| format!("p{i}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let wide = format!("flowchart TD\n {side} --> {side}\n");
    let e = refused(&wide);
    assert_eq!((e.kind, e.line), (ErrorKind::Unsupported, 2));
    // Many statements on one line.
    for piece in ["a --> b;", "a[x];", "c --> d; direction; ", "e ~~~ f;g;"] {
        let mut line = String::from("flowchart TB\n  ");
        while line.len() < size {
            line.push_str(piece);
        }
        line.push('\n');
        let start = Instant::now();
        let f = flow(&line);
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{piece}: {:?}",
            start.elapsed()
        );
        assert!(!f.nodes.is_empty());
    }
    // One long line.
    let long = format!("flowchart TD\n a[{}]\n", "word ".repeat(size / 5));
    assert_eq!(flow(&long).nodes.len(), 1);
    answered_in_time(&long);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any text after the header is answered, and an error names a line of the source.
    #[test]
    fn no_source_panics(body in "[ -~\\n\u{e9}\u{4e2d}]{0,120}") {
        let source = format!("flowchart TD\n{body}");
        let lines = source.lines().count().max(1);
        if let Err(e) = structure(&source) {
            prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines);
        }
    }

    /// The same, from the pieces flowcharts are made of.
    #[test]
    fn no_soup_of_tokens_panics(pieces in prop::collection::vec(prop::sample::select(vec![
        "a", "b1", " ", "\n", ";", "-->", "---", "-.->", "==>", "~~~", "--", "==", "-.", ".-",
        "o", "x", "<", ">", "|", "[", "]", "(", ")", "{", "}", "((", "))", "[[", "]]", "[(", ")]",
        "([", "])", "[/", "/]", "[\\", "\\]", "\"", "&", " & ", ":::", "subgraph ", "end", "\nend\n",
        "direction LR", "style ", "classDef ", "class ", "linkStyle ", "click ", "0", ",", ":",
        "fill:#f00", "%%", "#", "#quot;", "<br>", "@", "@{", "text", "default", "graph", "-", "=", ".",
    ]), 0..40)) {
        let source = format!("flowchart LR\n{}", pieces.concat());
        let lines = source.lines().count().max(1);
        match structure(&source) {
            Err(e) => prop_assert!(e.line >= 1 && e.line <= lines, "line {} of {}", e.line, lines),
            Ok(Diagram::Flowchart(f)) => {
                // What is accepted is whole: every edge end is a node or a subgraph.
                for e in &f.edges {
                    for id in [&e.from, &e.to] {
                        prop_assert!(
                            f.nodes.iter().any(|n| &n.id == id) || f.subgraphs.iter().any(|s| &s.id == id)
                        );
                    }
                }
            }
            Ok(_) => prop_assert!(false),
        }
    }
}

#[test]
fn a_quoted_text_that_ends_in_an_equals_sign_is_that_text() {
    // Upstream reads `n1["a="]` as the text `a=`: the quote after `=` closes it.
    let f = flow(
        "flowchart TB\n  n1[\"a=\"]\n  n2[\"=\"]\n  subgraph g1 [\"t =\"]\n    \
         n3((\"x=y=\"))\n  end\n  n1 -->|\"e=\"| n2\n  n2 -- \"f=\" --> n3\n  \
         n4{\"p=\"} --> n5[\"q\"]\n",
    );
    let labels: Vec<&str> = f.nodes.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(labels, ["a=", "=", "x=y=", "p=", "q"]);
    assert_eq!(f.subgraphs[0].title, "t =");
    assert_eq!(f.subgraphs[0].nodes, ["n3"]);
    let texts: Vec<_> = f.edges.iter().map(|e| e.label.as_deref()).collect();
    assert_eq!(texts, [Some("e="), Some("f="), None]);
    // In a tag, the quotes of an attribute value are still not the string's end.
    let f = flow("flowchart TB\n  a[\"<a href=\"x\">link</a>\"] --> b[\"c=\"]\n");
    assert_eq!(f.nodes[0].label, "<a href=\"x\">link</a>");
    assert_eq!(f.nodes[1].label, "c=");
}
