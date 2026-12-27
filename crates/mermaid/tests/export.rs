//! The export of native shapes against docs/specs/06-mermaid.md, "Contract (M5,
//! fourth round): export of native shapes". Every page and source here is written
//! for this project.

use diagrove_mermaid::export::{flowchart, Exported, HEADER};
use diagrove_mermaid::structure::{Direction, EdgeEnd, EdgeLine, Flowchart, NodeShape};
use diagrove_mermaid::{live, structure, Diagram, ROLE};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_style::Style;

fn element(id: &str, parent: Option<&str>, kind: ElementKind) -> Element {
    Element {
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
    }
}

fn shape(id: &str, parent: &str, label: &str, style: &str) -> Element {
    Element {
        label: label.to_owned(),
        style: Style::parse(style),
        ..element(id, Some(parent), ElementKind::Shape)
    }
}

fn edge(id: &str, parent: &str, ends: (&str, &str), label: &str, style: &str) -> Element {
    let end = |id: &str| (!id.is_empty()).then(|| id.to_owned());
    Element {
        label: label.to_owned(),
        style: Style::parse(style),
        source: end(ends.0),
        target: end(ends.1),
        ..element(id, Some(parent), ElementKind::Edge)
    }
}

fn layer(id: &str) -> Element {
    element(id, Some("0"), ElementKind::Structural)
}

/// A page with the root `0`, then `elements` as given.
fn bare(elements: Vec<Element>) -> Page {
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    for e in elements {
        assert!(page.push(e), "an ID twice");
    }
    page
}

/// A page with the root `0`, the layer `1`, then `elements`.
fn page(mut elements: Vec<Element>) -> Page {
    elements.insert(0, layer("1"));
    bare(elements)
}

fn source(elements: Vec<Element>) -> String {
    let Exported { source, left_out } = flowchart(&page(elements));
    assert_eq!(left_out, Vec::<String>::new());
    source
}

/// The lines after the header, without the indentation of the top level.
fn body(elements: Vec<Element>) -> Vec<String> {
    let source = source(elements);
    let mut lines = source.lines();
    assert_eq!(lines.next(), Some(HEADER));
    lines
        .map(|l| l.strip_prefix("  ").expect("two spaces").to_owned())
        .collect()
}

fn read(source: &str) -> Flowchart {
    match structure(source) {
        Ok(Diagram::Flowchart(f)) => f,
        Ok(_) => panic!("not a flowchart: {source}"),
        Err(e) => panic!("{e}\n{source}"),
    }
}

// ---- the source -----------------------------------------------------------------

#[test]
fn a_page_with_nothing_gives_the_header_alone() {
    assert_eq!(flowchart(&Page::default()).source, "flowchart TB\n");
    assert_eq!(source(Vec::new()), "flowchart TB\n");
    assert_eq!(flowchart(&bare(Vec::new())).source, "flowchart TB\n");
    assert_eq!(HEADER, "flowchart TB");
    let f = read(&source(Vec::new()));
    assert!(f.nodes.is_empty() && f.edges.is_empty() && f.subgraphs.is_empty());
}

#[test]
fn the_example_of_the_contract() {
    let got = source(vec![
        shape("start", "1", "Start", "rounded=0;whiteSpace=wrap;html=1;"),
        shape("checks", "1", "Checks", "swimlane;"),
        shape("valid", "checks", "Valid?", "rhombus;html=1;"),
        shape("inner", "checks", "", "container=1;"),
        shape("dot", "inner", "", "ellipse;"),
        edge("e1", "1", ("start", "valid"), "", "endArrow=classic;"),
        edge(
            "e2",
            "1",
            ("valid", "dot"),
            "no<br>retry",
            "html=1;dashed=1;",
        ),
    ]);
    assert_eq!(
        got,
        "flowchart TB\n\
         \x20 n1[\"Start\"]\n\
         \x20 subgraph g1 [\"Checks\"]\n\
         \x20   n2{\"Valid?\"}\n\
         \x20   subgraph g2 [\"g2\"]\n\
         \x20     n3((\"n3\"))\n\
         \x20   end\n\
         \x20 end\n\
         \x20 n1 --> n2\n\
         \x20 n2 -.->|\"no<br/>retry\"| n3\n"
    );
    let f = read(&got);
    assert_eq!(f.direction, Direction::TB);
    let nodes: Vec<_> = f
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.label.as_str(), n.shape))
        .collect();
    assert_eq!(
        nodes,
        [
            ("n1", "Start", NodeShape::Rect),
            ("n2", "Valid?", NodeShape::Diamond),
            ("n3", "n3", NodeShape::Circle),
        ]
    );
    assert_eq!(f.edges[1].label.as_deref(), Some("no\nretry"));
    assert_eq!(f.edges[1].line, EdgeLine::Dotted);
    assert_eq!(
        (f.edges[1].from.as_str(), f.edges[1].to.as_str()),
        ("n2", "n3")
    );
    assert_eq!(f.edges[0].length, 1);
    let subs: Vec<_> = f
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str(), &s.nodes, &s.subgraphs))
        .collect();
    assert_eq!(
        subs,
        [
            (
                "g1",
                "Checks",
                &vec!["n2".to_owned()],
                &vec!["g2".to_owned()]
            ),
            ("g2", "g2", &vec!["n3".to_owned()], &Vec::new()),
        ]
    );
}

#[test]
fn the_same_page_gives_the_same_bytes_and_clean_lines() {
    let elements = || {
        vec![
            shape("a", "1", " padded \n\n text ", ""),
            shape("g", "1", "", ""),
            shape("b", "g", "x", "rounded=1"),
            edge("e", "g", ("a", "b"), " y ", ""),
            edge("free", "1", ("a", ""), "", ""),
        ]
    };
    let one = flowchart(&page(elements()));
    assert_eq!(one, flowchart(&page(elements())));
    assert!(one.source.ends_with('\n') && !one.source.ends_with("\n\n"));
    for line in one.source.lines() {
        assert_eq!(line, line.trim_end(), "trailing spaces");
        assert!(!line.is_empty());
    }
    assert!(!one.source.contains('\r'));
}

// ---- what is exported -----------------------------------------------------------

#[test]
fn label_shapes_groups_and_nodes() {
    let lines = body(vec![
        shape("a", "1", "A", ""),
        shape("b", "1", "B", ""),
        // A shape whose only children are edges is a node.
        edge("e", "b", ("a", "b"), "own", ""),
        // A shape whose parent is an edge is a label shape: no node.
        shape("l", "e", "from the label", ""),
        // A group: a shape with a child that is a shape.
        shape("g", "1", "G", "ellipse;"),
        shape("c", "g", "C", ""),
    ]);
    assert_eq!(
        lines,
        [
            "n1[\"A\"]",
            "n2[\"B\"]",
            "subgraph g1 [\"G\"]",
            "  n3[\"C\"]",
            "end",
            "n1 -->|\"own<br/>from the label\"| n2",
        ]
    );
}

#[test]
fn a_live_block_is_a_node_with_no_text() {
    let mut block = shape(
        "blk",
        "1",
        "flowchart LR\n  a --> b\n",
        "fillColor=none;strokeColor=none;",
    );
    block
        .metadata
        .push((ROLE.to_owned(), live::BLOCK.to_owned()));
    assert!(live::is_block(&block));
    let lines = body(vec![
        shape("a", "1", "A", ""),
        block.clone(),
        edge("e", "1", ("a", "blk"), "", ""),
    ]);
    assert_eq!(lines, ["n1[\"A\"]", "n2[\"n2\"]", "n1 --> n2"]);

    // Its shape follows its style. It is a node whatever is under it: nothing below
    // it is exported, and an edge to what is below it is left out.
    block.style = Style::parse("ellipse;html=1;");
    assert_eq!(body(vec![block.clone()]), ["n1((\"n1\"))"]);
    let got = flowchart(&page(vec![
        block,
        shape("in", "blk", "In", ""),
        shape("deeper", "in", "Deeper", ""),
        shape("after", "1", "After", ""),
        edge("to in", "1", ("after", "in"), "", ""),
        edge("to deeper", "blk", ("deeper", "after"), "", ""),
        edge("to block", "in", ("after", "blk"), "", ""),
    ]));
    assert_eq!(
        got.source,
        "flowchart TB\n  n1((\"n1\"))\n  n2[\"After\"]\n  n2 --> n1\n"
    );
    assert_eq!(got.left_out, ["to in", "to deeper"]);
    // Any other value of the property is an ordinary shape.
    let mut generated = shape("x", "1", "X", "");
    generated
        .metadata
        .push((ROLE.to_owned(), "node:a".to_owned()));
    assert_eq!(body(vec![generated]), ["n1[\"X\"]"]);
}

#[test]
fn ids_count_nodes_and_groups_apart_in_document_order() {
    // The group's second child stands late in the document: it is numbered where it
    // stands and written where it belongs.
    let lines = body(vec![
        shape("g", "1", "", ""),
        shape("a", "g", "", ""),
        shape("h", "1", "", ""),
        shape("b", "h", "", ""),
        shape("c", "1", "", ""),
        shape("d", "g", "", ""),
        shape("i", "h", "", ""),
        shape("e", "i", "", ""),
    ]);
    assert_eq!(
        lines,
        [
            "subgraph g1 [\"g1\"]",
            "  n1[\"n1\"]",
            "  n4[\"n4\"]",
            "end",
            "subgraph g2 [\"g2\"]",
            "  n2[\"n2\"]",
            "  subgraph g3 [\"g3\"]",
            "    n5[\"n5\"]",
            "  end",
            "end",
            "n3[\"n3\"]",
        ]
    );
}

#[test]
fn visibility_and_collapsed_state_change_nothing() {
    let plain = || {
        vec![
            shape("g", "1", "G", ""),
            shape("a", "g", "A", ""),
            shape("b", "1", "B", ""),
            edge("e", "1", ("a", "b"), "t", ""),
        ]
    };
    let mut changed = plain();
    changed[0].collapsed = true;
    changed[1].visible = false;
    changed[2].connectable = false;
    changed[3].visible = false;
    let mut hidden = page(changed);
    hidden.get_mut("1").unwrap().visible = false;
    hidden.get_mut("1").unwrap().style.set("locked", "1");
    assert_eq!(flowchart(&hidden), flowchart(&page(plain())));
}

#[test]
fn layers_are_the_top_level_in_document_order() {
    // The children of the two layers stand mixed in the document.
    let p = bare(vec![
        layer("back"),
        layer("front"),
        shape("f1", "front", "F1", ""),
        shape("b1", "back", "B1", ""),
        shape("f2", "front", "F2", ""),
        shape("b2", "back", "B2", ""),
        edge("e", "front", ("f1", "b2"), "", ""),
    ]);
    assert_eq!(
        flowchart(&p).source,
        "flowchart TB\n  n2[\"B1\"]\n  n4[\"B2\"]\n  n1[\"F1\"]\n  n3[\"F2\"]\n  n1 --> n4\n"
    );
    // The label of a layer is not exported.
    let mut named = page(vec![shape("a", "1", "A", "")]);
    named.get_mut("1").unwrap().label = "Layer".to_owned();
    named.get_mut("0").unwrap().label = "Root".to_owned();
    assert_eq!(flowchart(&named).source, "flowchart TB\n  n1[\"A\"]\n");
}

#[test]
fn edges_follow_the_nodes_in_document_order_whatever_their_parent() {
    let lines = body(vec![
        edge("first", "1", ("b", "a"), "", ""),
        shape("g", "1", "", ""),
        shape("a", "g", "", ""),
        edge("inside", "g", ("a", "b"), "", ""),
        shape("b", "g", "", ""),
        edge("to group", "a", ("g", "a"), "", ""),
        edge("loop", "1", ("a", "a"), "", ""),
    ]);
    assert_eq!(
        lines,
        [
            "subgraph g1 [\"g1\"]",
            "  n1[\"n1\"]",
            "  n2[\"n2\"]",
            "end",
            "n2 --> n1",
            "n1 --> n2",
            "g1 --> n1",
            "n1 --> n1",
        ]
    );
}

#[test]
fn edges_with_an_end_that_is_no_node_or_group_are_left_out() {
    let p = page(vec![
        shape("a", "1", "A", ""),
        shape("b", "1", "B", ""),
        edge("free source", "1", ("", "b"), "", ""),
        edge("kept", "1", ("a", "b"), "", ""),
        shape("label", "kept", "L", ""),
        edge("free target", "1", ("a", ""), "", ""),
        edge("both free", "1", ("", ""), "", ""),
        edge("missing", "1", ("a", "nowhere"), "", ""),
        edge("to an edge", "1", ("a", "kept"), "", ""),
        edge("to a label", "1", ("label", "b"), "", ""),
        edge("to a layer", "1", ("a", "1"), "", ""),
        edge("to the root", "1", ("0", "a"), "", ""),
        edge("to itself", "1", ("to itself", "a"), "", ""),
    ]);
    let got = flowchart(&p);
    assert_eq!(
        got.source,
        "flowchart TB\n  n1[\"A\"]\n  n2[\"B\"]\n  n1 -->|\"L\"| n2\n"
    );
    assert_eq!(
        got.left_out,
        [
            "free source",
            "free target",
            "both free",
            "missing",
            "to an edge",
            "to a label",
            "to a layer",
            "to the root",
            "to itself",
        ]
    );
    // The label shape of an edge left out is no node either.
    let p = page(vec![
        edge("e", "1", ("", ""), "", ""),
        shape("l", "e", "L", ""),
    ]);
    assert_eq!(flowchart(&p).source, "flowchart TB\n");
}

// ---- text -----------------------------------------------------------------------

#[test]
fn html_labels_only_when_the_style_says_so() {
    let label = "<div>one</div><b>two</b>&nbsp;&amp;&lt;br&gt;<br/>three";
    assert_eq!(
        body(vec![
            shape("a", "1", label, "html=1;"),
            shape("b", "1", label, "html=0;"),
            shape("c", "1", label, ""),
            shape("d", "1", "<p>x</p>", "html=0;html=1"),
            shape("e", "1", "<p>x</p>", "html=1;html=0"),
            shape("f", "1", "<p>x</p>", "html"),
        ]),
        [
            "n1[\"one<br/>two #38;#60;br#62;<br/>three\"]",
            "n2[\"#60;div#62;one#60;/div#62;#60;b#62;two#60;/b#62;#38;nbsp;#38;amp;#38;lt;br#38;gt;#60;br/#62;three\"]",
            "n3[\"#60;div#62;one#60;/div#62;#60;b#62;two#60;/b#62;#38;nbsp;#38;amp;#38;lt;br#38;gt;#60;br/#62;three\"]",
            "n4[\"x\"]",
            "n5[\"#60;p#62;x#60;/p#62;\"]",
            "n6[\"#60;p#62;x#60;/p#62;\"]",
        ]
    );
}

#[test]
fn texts_are_cleaned_and_an_empty_one_is_the_id() {
    assert_eq!(
        body(vec![
            shape(
                "a",
                "1",
                "  two   words\t here \r\n\n  next\u{7} line  \n",
                ""
            ),
            shape("b", "1", " \t\n ", ""),
            shape("c", "1", "<br><p> </p>&nbsp;<style>x</style>", "html=1"),
            shape("g", "1", "<i></i>", "html=1"),
            shape("d", "g", "\u{0}\u{1f}\u{7f}", ""),
            shape("e", "1", "a\u{85}b\u{a0}", ""),
        ]),
        [
            "n1[\"two words here<br/>next line\"]",
            "n2[\"n2\"]",
            "n3[\"n3\"]",
            "subgraph g1 [\"g1\"]",
            "  n4[\"n4\"]",
            "end",
            "n5[\"a\u{85}b\u{a0}\"]",
        ]
    );
}

#[test]
fn the_text_of_an_edge_is_its_own_and_its_label_shapes() {
    let lines = body(vec![
        shape("a", "1", "", ""),
        shape("b", "1", "", ""),
        edge("none", "1", ("a", "b"), " \n ", ""),
        edge("own", "1", ("a", "b"), "<b>own</b>", "html=1"),
        edge("labels", "1", ("a", "b"), "", ""),
        shape("l1", "labels", "<i>first</i>", "html=1;edgeLabel;"),
        shape("l2", "labels", "  ", "edgeLabel;"),
        shape("l3", "labels", "third\nline", "edgeLabel;"),
        edge("both", "1", ("a", "b"), "own", ""),
        shape("l4", "both", "<i>raw</i>", ""),
        // An edge whose texts are all empty has no label: its ID is not its text.
        edge("empty labels", "1", ("a", "b"), "", ""),
        shape("l5", "empty labels", "", ""),
    ]);
    assert_eq!(
        lines[2..],
        [
            "n1 --> n2",
            "n1 -->|\"own\"| n2",
            "n1 -->|\"first<br/>third<br/>line\"| n2",
            "n1 -->|\"own<br/>#60;i#62;raw#60;/i#62;\"| n2",
            "n1 --> n2",
        ]
    );
}

#[test]
fn texts_are_quoted_and_escaped() {
    let text = "a # \" < > | & ` b";
    let lines = body(vec![
        shape("a", "1", text, ""),
        shape("g", "1", text, ""),
        shape(
            "b",
            "g",
            "[x] (y) {z} /w\\ ; : % ' -- --> end subgraph é 日本",
            "",
        ),
        edge("e", "1", ("a", "b"), text, ""),
    ]);
    let escaped = "\"a #35; #34; #60; #62; #124; #38; #96; b\"";
    assert_eq!(
        lines,
        [
            format!("n1[{escaped}]"),
            format!("subgraph g1 [{escaped}]"),
            "  n2[\"[x] (y) {z} /w\\ ; : % ' -- --#62; end subgraph é 日本\"]".to_owned(),
            "end".to_owned(),
            format!("n1 -->|{escaped}| n2"),
        ]
    );
    let f = read(&source(vec![
        shape("a", "1", text, ""),
        shape("g", "1", text, ""),
        shape(
            "b",
            "g",
            "[x] (y) {z} /w\\ ; : % ' -- --> end subgraph é 日本",
            "",
        ),
        edge("e", "1", ("a", "b"), text, ""),
    ]));
    assert_eq!(f.nodes[0].label, text);
    assert_eq!(
        f.nodes[1].label,
        "[x] (y) {z} /w\\ ; : % ' -- --> end subgraph é 日本"
    );
    assert_eq!(f.subgraphs[0].title, text);
    assert_eq!(f.edges[0].label.as_deref(), Some(text));
}

// ---- node shapes ----------------------------------------------------------------

const SHAPES: &[(&str, &str, NodeShape)] = &[
    ("rhombus;", "n1{\"t\"}", NodeShape::Diamond),
    ("shape=rhombus;", "n1{\"t\"}", NodeShape::Diamond),
    (
        "shape=doubleEllipse;",
        "n1(((\"t\")))",
        NodeShape::DoubleCircle,
    ),
    ("ellipse;", "n1((\"t\"))", NodeShape::Circle),
    ("shape=ellipse;", "n1((\"t\"))", NodeShape::Circle),
    ("shape=hexagon;", "n1{{\"t\"}}", NodeShape::Hexagon),
    ("shape=cylinder;", "n1[(\"t\")]", NodeShape::Cylinder),
    ("shape=cylinder3;", "n1[(\"t\")]", NodeShape::Cylinder),
    ("shape=datastore;", "n1[(\"t\")]", NodeShape::Cylinder),
    ("shape=process;", "n1[[\"t\"]]", NodeShape::Subroutine),
    ("shape=parallelogram;", "n1[/\"t\"/]", NodeShape::LeanRight),
    ("shape=trapezoid;", "n1[/\"t\"\\]", NodeShape::Trapezoid),
    ("rounded=1;", "n1(\"t\")", NodeShape::Round),
    ("", "n1[\"t\"]", NodeShape::Rect),
    ("rounded=0;", "n1[\"t\"]", NodeShape::Rect),
    ("shape=step;", "n1[\"t\"]", NodeShape::Rect),
    ("shape=cloud;rounded=1;", "n1(\"t\")", NodeShape::Round),
    ("triangle;", "n1[\"t\"]", NodeShape::Rect),
    // The first rule that matches.
    (
        "ellipse;shape=doubleEllipse;",
        "n1(((\"t\")))",
        NodeShape::DoubleCircle,
    ),
    ("ellipse;shape=rhombus;", "n1{\"t\"}", NodeShape::Diamond),
    (
        "rhombus;shape=doubleEllipse;",
        "n1{\"t\"}",
        NodeShape::Diamond,
    ),
    (
        "shape=hexagon;ellipse;rounded=1;",
        "n1((\"t\"))",
        NodeShape::Circle,
    ),
    (
        "shape=hexagon;rounded=1;",
        "n1{{\"t\"}}",
        NodeShape::Hexagon,
    ),
    (
        "shape=process;rounded=1;",
        "n1[[\"t\"]]",
        NodeShape::Subroutine,
    ),
    (
        "shape=trapezoid;rounded=1;flipV=1;",
        "n1[/\"t\"\\]",
        NodeShape::Trapezoid,
    ),
    // The last `shape` of a style is its shape; a key is no token.
    (
        "shape=ellipse;shape=process;",
        "n1[[\"t\"]]",
        NodeShape::Subroutine,
    ),
    ("shape=process;shape=cloud;", "n1[\"t\"]", NodeShape::Rect),
    ("rhombus=1;ellipse=1;", "n1[\"t\"]", NodeShape::Rect),
    ("shape=Rhombus;Ellipse;", "n1[\"t\"]", NodeShape::Rect),
    (
        "whiteSpace=wrap;html=1;rounded=1;arcSize=50;",
        "n1(\"t\")",
        NodeShape::Round,
    ),
    ("rounded=2;", "n1[\"t\"]", NodeShape::Rect),
];

#[test]
fn node_shapes_follow_the_table_in_order() {
    for &(style, written, shape_read) in SHAPES {
        let got = source(vec![shape("a", "1", "t", style)]);
        assert_eq!(got, format!("flowchart TB\n  {written}\n"), "{style}");
        let f = read(&got);
        assert_eq!(f.nodes.len(), 1, "{style}");
        assert_eq!(
            (
                f.nodes[0].id.as_str(),
                f.nodes[0].label.as_str(),
                f.nodes[0].shape
            ),
            ("n1", "t", shape_read),
            "{style}"
        );
    }
}

#[test]
fn a_group_is_a_subgraph_whatever_its_style() {
    for &(style, _, _) in SHAPES {
        assert_eq!(
            body(vec![shape("g", "1", "t", style), shape("a", "g", "", "")]),
            ["subgraph g1 [\"t\"]", "  n1[\"n1\"]", "end"],
            "{style}"
        );
    }
}

// ---- links ----------------------------------------------------------------------

const ARROWS: &[(&str, EdgeEnd)] = &[
    ("none", EdgeEnd::None),
    ("classic", EdgeEnd::Arrow),
    ("block", EdgeEnd::Arrow),
    ("open", EdgeEnd::Arrow),
    ("diamond", EdgeEnd::Arrow),
    ("", EdgeEnd::Arrow),
    ("None", EdgeEnd::Arrow),
    ("oval", EdgeEnd::Circle),
    ("circle", EdgeEnd::Circle),
    ("ovalThin", EdgeEnd::Circle),
    ("circleThin", EdgeEnd::Circle),
    ("cross", EdgeEnd::Cross),
];

fn letter(end: EdgeEnd, arrow: &'static str) -> &'static str {
    match end {
        EdgeEnd::None => "",
        EdgeEnd::Arrow => arrow,
        EdgeEnd::Circle => "o",
        EdgeEnd::Cross => "x",
    }
}

/// The link the contract's table gives, and whether the edge is turned round.
fn expected_link(start: EdgeEnd, end: EdgeEnd, dotted: bool) -> (String, bool) {
    let turned = start != EdgeEnd::None && end == EdgeEnd::None;
    let (start, end) = if turned {
        (EdgeEnd::None, start)
    } else if start == end {
        (start, end)
    } else {
        // A start mark of another kind than the end's is not written.
        (EdgeEnd::None, end)
    };
    let line = match (dotted, end) {
        (false, EdgeEnd::None) => "---",
        (false, _) => "--",
        (true, _) => "-.-",
    };
    (
        format!("{}{line}{}", letter(start, "<"), letter(end, ">")),
        turned,
    )
}

#[test]
fn links_follow_the_table() {
    for (written, start, end, dotted) in [
        ("---", EdgeEnd::None, EdgeEnd::None, false),
        ("-.-", EdgeEnd::None, EdgeEnd::None, true),
        ("-->", EdgeEnd::None, EdgeEnd::Arrow, false),
        ("--o", EdgeEnd::None, EdgeEnd::Circle, false),
        ("--x", EdgeEnd::None, EdgeEnd::Cross, false),
        ("-.->", EdgeEnd::None, EdgeEnd::Arrow, true),
        ("-.-o", EdgeEnd::None, EdgeEnd::Circle, true),
        ("-.-x", EdgeEnd::None, EdgeEnd::Cross, true),
        ("<-->", EdgeEnd::Arrow, EdgeEnd::Arrow, false),
        ("o--o", EdgeEnd::Circle, EdgeEnd::Circle, false),
        ("x--x", EdgeEnd::Cross, EdgeEnd::Cross, false),
        ("<-.->", EdgeEnd::Arrow, EdgeEnd::Arrow, true),
        ("o-.-o", EdgeEnd::Circle, EdgeEnd::Circle, true),
        ("x-.-x", EdgeEnd::Cross, EdgeEnd::Cross, true),
        // Marks of two kinds: the end mark alone.
        ("--x", EdgeEnd::Circle, EdgeEnd::Cross, false),
        ("--o", EdgeEnd::Cross, EdgeEnd::Circle, false),
        ("-->", EdgeEnd::Circle, EdgeEnd::Arrow, false),
        ("--x", EdgeEnd::Arrow, EdgeEnd::Cross, false),
        ("-.->", EdgeEnd::Cross, EdgeEnd::Arrow, true),
        ("-.-o", EdgeEnd::Arrow, EdgeEnd::Circle, true),
    ] {
        assert_eq!(
            expected_link(start, end, dotted),
            (written.to_owned(), false)
        );
    }
}

#[test]
fn every_pair_of_arrows_gives_its_link_and_reads_back() {
    let mut seen = std::collections::BTreeSet::new();
    for dashed in [None, Some("1"), Some("0")] {
        for start in std::iter::once(None).chain(ARROWS.iter().map(Some)) {
            for end in std::iter::once(None).chain(ARROWS.iter().map(Some)) {
                let mut style = String::from("edgeStyle=orthogonalEdgeStyle;strokeWidth=4;");
                if let Some(d) = dashed {
                    style.push_str(&format!("dashed={d};"));
                }
                if let Some((name, _)) = start {
                    style.push_str(&format!("startArrow={name};"));
                }
                if let Some((name, _)) = end {
                    style.push_str(&format!("endArrow={name};"));
                }
                // No `startArrow` is no mark; no `endArrow` is an arrow.
                let start = start.map_or(EdgeEnd::None, |a| a.1);
                let end = end.map_or(EdgeEnd::Arrow, |a| a.1);
                let dotted = dashed == Some("1");
                let (link, turned) = expected_link(start, end, dotted);
                let (from, to) = if turned { ("n2", "n1") } else { ("n1", "n2") };

                let got = source(vec![
                    shape("a", "1", "", ""),
                    shape("b", "1", "", ""),
                    edge("e", "1", ("a", "b"), "", &style),
                ]);
                assert_eq!(
                    got,
                    format!("flowchart TB\n  n1[\"n1\"]\n  n2[\"n2\"]\n  {from} {link} {to}\n"),
                    "{style}"
                );
                let f = read(&got);
                assert_eq!(f.edges.len(), 1, "{style}");
                let e = &f.edges[0];
                assert_eq!((e.from.as_str(), e.to.as_str()), (from, to), "{style}");
                assert_eq!(
                    e.line,
                    if dotted {
                        EdgeLine::Dotted
                    } else {
                        EdgeLine::Normal
                    },
                    "{style}"
                );
                let marks = if turned {
                    (EdgeEnd::None, start)
                } else if start == end {
                    (start, end)
                } else {
                    (EdgeEnd::None, end)
                };
                assert_eq!((e.start, e.end), marks, "{style}");
                assert_eq!((e.length, e.label.as_deref()), (1, None), "{style}");
                seen.insert(link);
            }
        }
    }
    // Every link of the table, and no other.
    assert_eq!(seen.len(), 2 * (1 + 3 + 3));
}

#[test]
fn an_edge_with_a_mark_only_at_its_start_is_turned_round() {
    let lines = body(vec![
        shape("a", "1", "A", ""),
        shape("g", "1", "G", ""),
        shape("b", "g", "B", ""),
        edge(
            "e1",
            "1",
            ("a", "b"),
            "t",
            "startArrow=classic;endArrow=none;",
        ),
        edge(
            "e2",
            "1",
            ("a", "g"),
            "",
            "startArrow=oval;endArrow=none;dashed=1;",
        ),
        edge("e3", "1", ("a", "b"), "", "startArrow=cross;endArrow=none;"),
        // Not turned: a mark at the end, or none at all.
        edge("e4", "1", ("a", "b"), "", "startArrow=classic;"),
        edge("e5", "1", ("a", "b"), "", "startArrow=none;endArrow=none;"),
        edge("e6", "1", ("a", "a"), "", "startArrow=block;endArrow=none;"),
        // Marks of two kinds: not turned, and the start mark is not written.
        edge(
            "e7",
            "1",
            ("a", "b"),
            "",
            "startArrow=oval;endArrow=classic;",
        ),
        edge(
            "e8",
            "1",
            ("a", "b"),
            "",
            "startArrow=cross;endArrow=oval;dashed=1;",
        ),
        edge(
            "e9",
            "1",
            ("a", "b"),
            "",
            "startArrow=oval;endArrow=circleThin;",
        ),
    ]);
    assert_eq!(
        lines[4..],
        [
            "n2 -->|\"t\"| n1",
            "g1 -.-o n1",
            "n2 --x n1",
            "n1 <--> n2",
            "n1 --- n2",
            "n1 --> n1",
            "n1 --> n2",
            "n1 -.-o n2",
            "n1 o--o n2",
        ]
    );
}

#[test]
fn the_line_is_dotted_only_for_dashed_1() {
    let lines = body(vec![
        shape("a", "1", "", ""),
        edge("e1", "1", ("a", "a"), "", "dashed=1;dashPattern=8 8;"),
        edge("e2", "1", ("a", "a"), "", "dashed=0;"),
        edge("e3", "1", ("a", "a"), "", "dashed=1;dashed=0;"),
        edge("e4", "1", ("a", "a"), "", "dashed=0;dashed=1;"),
        edge("e5", "1", ("a", "a"), "", "strokeWidth=5;dashed;"),
        edge("e6", "1", ("a", "a"), "", "dashed=true;"),
    ]);
    assert_eq!(
        lines[1..],
        [
            "n1 -.-> n1",
            "n1 --> n1",
            "n1 --> n1",
            "n1 -.-> n1",
            "n1 --> n1",
            "n1 --> n1",
        ]
    );
}

// ---- pages that are no tree -----------------------------------------------------

#[test]
fn nothing_below_a_label_shape_is_exported() {
    let got = flowchart(&page(vec![
        shape("a", "1", "A", ""),
        edge("e", "1", ("a", "b"), "", ""),
        shape("l", "e", "L", ""),
        shape("under", "l", "Under", ""),
        shape("deeper", "under", "Deeper", ""),
        edge("inner", "under", ("a", "b"), "inner", ""),
        shape("inner label", "inner", "of inner", ""),
        shape("b", "1", "B", ""),
        edge("to under", "1", ("a", "under"), "", ""),
        edge("from deeper", "1", ("deeper", "b"), "", ""),
    ]));
    // No ID and no line for `under` and `deeper`; an edge that stands below the
    // label shape is still an edge of the page.
    assert_eq!(
        got.source,
        "flowchart TB\n  n1[\"A\"]\n  n2[\"B\"]\n  n1 -->|\"L\"| n2\n  \
         n1 -->|\"inner<br/>of inner\"| n2\n"
    );
    assert_eq!(got.left_out, ["to under", "from deeper"]);
}

#[test]
fn shapes_under_no_layer_still_have_their_line() {
    // Under the root itself, under a missing parent, under nothing.
    let mut p = bare(vec![
        layer("1"),
        shape("a", "1", "A", ""),
        shape("at root", "0", "At root", ""),
        shape("lost", "nowhere", "Lost", ""),
        edge("e", "1", ("a", "lost"), "", ""),
    ]);
    let mut orphan = shape("orphan", "1", "Orphan", "");
    orphan.parent = None;
    p.push(orphan);
    let got = flowchart(&p);
    assert_eq!(
        got.source,
        "flowchart TB\n  n1[\"A\"]\n  n2[\"At root\"]\n  n3[\"Lost\"]\n  \
         n4[\"Orphan\"]\n  n1 --> n3\n"
    );
    assert_eq!(read(&got.source).nodes.len(), 4);
}

#[test]
fn groups_that_hold_each_other_are_written_once() {
    let p = page(vec![
        shape("a", "b", "A", ""),
        shape("b", "a", "B", ""),
        shape("self", "self", "Self", ""),
        shape("c", "a", "C", ""),
    ]);
    let got = flowchart(&p).source;
    assert_eq!(
        got,
        "flowchart TB\n  subgraph g3 [\"Self\"]\n  end\n  subgraph g1 [\"A\"]\n    \
         subgraph g2 [\"B\"]\n    end\n    n1[\"C\"]\n  end\n"
    );
    read(&got);
}

#[test]
fn a_page_without_a_root_exports_its_shapes() {
    let mut p = Page::default();
    p.push(shape("a", "1", "A", ""));
    p.push(shape("b", "a", "B", ""));
    p.push(edge("e", "a", ("b", "a"), "", ""));
    assert_eq!(
        flowchart(&p).source,
        "flowchart TB\n  subgraph g1 [\"A\"]\n    n1[\"B\"]\n  end\n  n1 --> g1\n"
    );
}

#[test]
fn deep_nesting_does_not_overflow() {
    let mut elements = vec![shape("s0", "1", "", "")];
    for i in 1..20_000 {
        elements.push(shape(&format!("s{i}"), &format!("s{}", i - 1), "", ""));
    }
    let got = source(elements);
    assert_eq!(got.lines().count(), 1 + 19_999 * 2 + 1);
    assert!(got.contains("\n  subgraph g1 [\"g1\"]\n    subgraph g2 [\"g2\"]\n"));
    assert!(got.ends_with("\n    end\n  end\n"));
}
