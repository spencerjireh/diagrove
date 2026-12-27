//! Properties of the export (docs/specs/06-mermaid.md, fourth round, "What holds"):
//! every exported source is accepted and reads back as the page says, and a flowchart
//! source keeps its structure through `render` and the export. The expectations are
//! worked out here apart from the code under test.

use std::collections::{BTreeMap, HashMap};

use diagrove_mermaid::export::flowchart;
use diagrove_mermaid::structure::{EdgeEnd, EdgeLine, Flowchart, NodeShape};
use diagrove_mermaid::{live, render, structure, Diagram, ROLE};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;
use proptest::prelude::*;

fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fn read(source: &str) -> Flowchart {
    match structure(source) {
        Ok(Diagram::Flowchart(f)) => f,
        Ok(_) => panic!("not a flowchart: {source}"),
        Err(e) => panic!("{e}\n{source}"),
    }
}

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

// ---- pages ----------------------------------------------------------------------

/// A label, whether it is HTML, and the text the contract gives it.
#[derive(Clone, Debug)]
struct Label {
    raw: String,
    html: bool,
    text: String,
}

/// The second step of "Text", written the long way round.
fn cleaned(text: &str) -> String {
    let no_tabs = text.replace('\t', " ");
    let kept: String = no_tabs
        .chars()
        .filter(|c| *c == '\n' || !(*c < ' ' || *c == '\u{7f}'))
        .collect();
    kept.split('\n')
        .map(|line| {
            line.split(' ')
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The escapes of "Text".
fn written(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '#' | '"' | '<' | '>' | '|' | '&' | '`' => out.push_str(&format!("#{};", c as u32)),
            '\n' => out.push_str("<br/>"),
            c => out.push(c),
        }
    }
    out + "\""
}

/// Pieces of text with what is hard for a flowchart source in them.
const WORDS: &[&str] = &[
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "a",
    "B",
    "9",
    "é",
    "日本",
    "#",
    "\"",
    "<",
    ">",
    "|",
    "&",
    "`",
    ";",
    ":",
    "%",
    "%%",
    "=",
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    "/",
    "\\",
    "-",
    "--",
    "-->",
    ".",
    "x",
    "o",
    "~~~",
    "@",
    "'",
    "end",
    "subgraph",
    "flowchart",
    "<br>",
    "<br/>",
    "#35;",
    "#quot;",
    "&amp;",
    "<b>",
    "</div>",
    "\u{0}",
    "\u{1b}",
    "\u{7f}",
    "\u{85}",
    "*",
    "_",
    "$",
    "^",
    ",",
    "!",
    "?",
    "+",
    "n1",
    "g1",
    "style",
    "class",
    "click",
    "\u{200b}",
    "\u{1F600}",
];

/// HTML pieces with what each stands for once the markup is taken out.
const HTML: &[(&str, &str)] = &[
    ("<b>", ""),
    ("</b>", ""),
    ("<br>", "\n"),
    ("<br/>", "\n"),
    ("<BR />", "\n"),
    ("<div>", ""),
    ("</div>", "\n"),
    ("<p style=\"a>b\">", ""),
    ("</P>", "\n"),
    ("</li>", "\n"),
    ("</tr>", "\n"),
    ("</h1>", "\n"),
    ("</h6>", "\n"),
    ("</td>", ""),
    ("<span class='x'>", ""),
    ("<img src=\"x.png\"/>", ""),
    ("<!-- <b> note -->", ""),
    ("<style>.a > .b { }</style>", ""),
    ("<script>if (a < b) { }</script>", ""),
    ("&amp;", "&"),
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&apos;", "'"),
    ("&nbsp;", " "),
    ("&#35;", "#"),
    ("&#x7C;", "|"),
    ("&#96;", "`"),
    ("&copy;", "&copy;"),
    ("word", "word"),
    ("two words", "two words"),
    (" ", " "),
    ("\n", "\n"),
    ("\t", " "),
    ("x", "x"),
    ("3 ", "3 "),
];

fn label() -> impl Strategy<Value = Label> {
    let plain = prop_oneof![
        prop::collection::vec(prop::sample::select(WORDS), 0..8).prop_map(|w| w.concat()),
        "\\PC{0,12}",
        any::<String>(),
    ]
    .prop_map(|raw| Label {
        text: cleaned(&raw),
        raw,
        html: false,
    });
    let html = prop::collection::vec(prop::sample::select(HTML), 0..10).prop_map(|pieces| Label {
        raw: pieces.iter().map(|p| p.0).collect(),
        html: true,
        text: cleaned(&pieces.iter().map(|p| p.1).collect::<String>()),
    });
    prop_oneof![3 => plain, 2 => html]
}

/// A text the flowchart parser of this crate refuses or reads back changed, for
/// reasons outside the export (06, fourth round, "Settled before integration"): an
/// icon form, and for the title of a group blanks other than the space at its ends.
/// The bytes written for such a text are still checked.
fn outside(text: &str, title: bool) -> bool {
    text.contains(":fa-") || (title && text.trim() != text)
}

const SHAPE_STYLES: &[(&str, NodeShape)] = &[
    ("rhombus;whiteSpace=wrap;", NodeShape::Diamond),
    ("shape=rhombus;", NodeShape::Diamond),
    ("ellipse;shape=doubleEllipse;", NodeShape::DoubleCircle),
    ("ellipse;", NodeShape::Circle),
    ("shape=ellipse;rounded=1;", NodeShape::Circle),
    ("shape=hexagon;size=0.25;", NodeShape::Hexagon),
    ("shape=cylinder;", NodeShape::Cylinder),
    ("shape=cylinder3;boundedLbl=1;", NodeShape::Cylinder),
    ("shape=datastore;", NodeShape::Cylinder),
    ("shape=process;", NodeShape::Subroutine),
    ("shape=parallelogram;", NodeShape::LeanRight),
    ("shape=trapezoid;", NodeShape::Trapezoid),
    ("rounded=1;arcSize=50;", NodeShape::Round),
    ("rounded=0;", NodeShape::Rect),
    ("", NodeShape::Rect),
    ("shape=cloud;", NodeShape::Rect),
    ("swimlane;container=1;", NodeShape::Rect),
];

const ARROWS: &[(Option<&str>, Option<EdgeEnd>)] = &[
    (None, None),
    (Some("none"), Some(EdgeEnd::None)),
    (Some("classic"), Some(EdgeEnd::Arrow)),
    (Some("blockThin"), Some(EdgeEnd::Arrow)),
    (Some("oval"), Some(EdgeEnd::Circle)),
    (Some("circleThin"), Some(EdgeEnd::Circle)),
    (Some("cross"), Some(EdgeEnd::Cross)),
];

#[derive(Clone, Debug)]
struct Spec {
    edge: bool,
    /// Picks the parent among the layers and the elements before this one.
    parent: usize,
    label: Label,
    shape: usize,
    /// Picks each end among nothing, the layers and every element.
    ends: (usize, usize),
    arrows: (usize, usize),
    dashed: bool,
    hidden: bool,
    /// A shape that is a live block.
    block: bool,
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        prop::bool::weighted(0.35),
        any::<usize>(),
        label(),
        0..SHAPE_STYLES.len(),
        (any::<usize>(), any::<usize>()),
        (0..ARROWS.len(), 0..ARROWS.len()),
        any::<bool>(),
        prop::bool::weighted(0.2),
        prop::bool::weighted(0.08),
    )
        .prop_map(
            |(edge, parent, label, shape, ends, arrows, dashed, hidden, block)| Spec {
                edge,
                parent,
                label,
                shape,
                ends,
                arrows,
                dashed,
                hidden,
                block,
            },
        )
}

const LAYERS: [&str; 2] = ["1", "2"];

fn id_of(i: usize) -> String {
    format!("e{i}")
}

/// The page of `specs`: a root, two layers, then one element for each spec, whose
/// parent stands before it.
fn page_of(specs: &[Spec]) -> Page {
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    for layer in LAYERS {
        page.push(element(layer, Some("0"), ElementKind::Structural));
    }
    for (i, s) in specs.iter().enumerate() {
        let parent = match s.parent % (LAYERS.len() + i) {
            p if p < LAYERS.len() => LAYERS[p].to_owned(),
            p => id_of(p - LAYERS.len()),
        };
        let kind = if s.edge {
            ElementKind::Edge
        } else {
            ElementKind::Shape
        };
        let mut e = element(&id_of(i), Some(&parent), kind);
        e.label.clone_from(&s.label.raw);
        e.visible = !s.hidden;
        e.collapsed = s.hidden;
        let mut style = String::new();
        if s.edge {
            let end = |pick: usize| match pick % (specs.len() + 4) {
                0 => None,
                1 => Some("nowhere".to_owned()),
                p if p < 4 => Some(LAYERS[p - 2].to_owned()),
                p => Some(id_of(p - 4)),
            };
            e.source = end(s.ends.0);
            e.target = end(s.ends.1);
            if let Some(a) = ARROWS[s.arrows.0].0 {
                style.push_str(&format!("startArrow={a};"));
            }
            if let Some(a) = ARROWS[s.arrows.1].0 {
                style.push_str(&format!("endArrow={a};"));
            }
            if s.dashed {
                style.push_str("dashed=1;");
            }
        } else {
            style.push_str(SHAPE_STYLES[s.shape].0);
            if s.block {
                e.metadata.push((ROLE.to_owned(), live::BLOCK.to_owned()));
            }
        }
        if s.label.html {
            style.push_str("html=1;");
        }
        e.style = Style::parse(&style);
        page.push(e);
    }
    page
}

/// What the contract says the source of a page holds.
#[derive(Debug, Default, PartialEq)]
struct Expected {
    /// The lines of the source after the header.
    lines: Vec<String>,
    /// ID, text and shape of each node, in the order of the lines.
    nodes: Vec<(String, String, NodeShape)>,
    /// ID, title, nodes and groups directly inside, in the order of the lines.
    groups: Vec<(String, String, Vec<String>, Vec<String>)>,
    /// From, to, label, line, start and end of each edge, in document order.
    edges: Vec<(String, String, Option<String>, EdgeLine, EdgeEnd, EdgeEnd)>,
    left_out: Vec<String>,
    /// A text outside what the parser reads back (see `outside`).
    outside: bool,
}

struct Reader<'a> {
    page: &'a Page,
    specs: &'a [Spec],
    names: HashMap<&'a str, String>,
    out: Expected,
}

impl Reader<'_> {
    fn spec(&self, e: &Element) -> &Spec {
        &self.specs[e.id[1..].parse::<usize>().unwrap()]
    }

    fn text(&self, e: &Element) -> String {
        if live::is_block(e) {
            return String::new();
        }
        self.spec(e).label.text.clone()
    }

    /// The line of the node or group `e` and of everything inside it.
    fn walk(&mut self, e: &Element, depth: usize) {
        let pad = "  ".repeat(depth);
        let name = self.names[e.id.as_str()].clone();
        let mut text = self.text(e);
        if text.is_empty() {
            text.clone_from(&name);
        }
        self.out.outside |= outside(&text, name.starts_with('g'));
        if name.starts_with('n') {
            let shape = SHAPE_STYLES[self.spec(e).shape].1;
            let (open, close) = match shape {
                NodeShape::Diamond => ("{", "}"),
                NodeShape::DoubleCircle => ("(((", ")))"),
                NodeShape::Circle => ("((", "))"),
                NodeShape::Hexagon => ("{{", "}}"),
                NodeShape::Cylinder => ("[(", ")]"),
                NodeShape::Subroutine => ("[[", "]]"),
                NodeShape::LeanRight => ("[/", "/]"),
                NodeShape::Trapezoid => ("[/", "\\]"),
                NodeShape::Round => ("(", ")"),
                _ => ("[", "]"),
            };
            self.out
                .lines
                .push(format!("{pad}{name}{open}{}{close}", written(&text)));
            self.out.nodes.push((name, text, shape));
            return;
        }
        self.out
            .lines
            .push(format!("{pad}subgraph {name} [{}]", written(&text)));
        let at = self.out.groups.len();
        self.out.groups.push((name, text, Vec::new(), Vec::new()));
        let page = self.page;
        for child in page.children(&e.id) {
            let Some(inner) = self.names.get(child.id.as_str()).cloned() else {
                continue;
            };
            if inner.starts_with('n') {
                self.out.groups[at].2.push(inner);
            } else {
                self.out.groups[at].3.push(inner);
            }
            self.walk(child, depth + 1);
        }
        self.out.lines.push(format!("{pad}end"));
    }
}

fn expected(page: &Page, specs: &[Spec]) -> Expected {
    let kind = |id: &str| page.get(id).map(|e| e.kind);
    let is_label = |e: &Element| {
        e.kind == ElementKind::Shape
            && e.parent.as_deref().and_then(kind) == Some(ElementKind::Edge)
    };
    let mut names: HashMap<&str, String> = HashMap::new();
    let (mut n, mut g) = (0, 0);
    for e in page.elements() {
        // Nothing below a label shape or a live block is exported.
        let closed = page
            .ancestors(&e.id)
            .any(|a| is_label(a) || live::is_block(a));
        if e.kind != ElementKind::Shape || is_label(e) || closed {
            continue;
        }
        let group =
            !live::is_block(e) && page.children(&e.id).any(|c| c.kind == ElementKind::Shape);
        let name = if group {
            g += 1;
            format!("g{g}")
        } else {
            n += 1;
            format!("n{n}")
        };
        names.insert(&e.id, name);
    }
    let mut reader = Reader {
        page,
        specs,
        names,
        out: Expected::default(),
    };
    for layer in LAYERS {
        for child in page.children(layer) {
            if reader.names.contains_key(child.id.as_str()) {
                reader.walk(child, 1);
            }
        }
    }
    for e in page.elements() {
        if e.kind != ElementKind::Edge {
            continue;
        }
        let end = |id: &Option<String>| id.as_deref().and_then(|id| reader.names.get(id)).cloned();
        let (Some(mut from), Some(mut to)) = (end(&e.source), end(&e.target)) else {
            reader.out.left_out.push(e.id.clone());
            continue;
        };
        let mut texts = vec![reader.text(e)];
        texts.extend(
            page.children(&e.id)
                .filter(|c| c.kind == ElementKind::Shape)
                .map(|c| reader.text(c)),
        );
        texts.retain(|t| !t.is_empty());
        let label = (!texts.is_empty()).then(|| texts.join("\n"));
        let s = reader.spec(e).clone();
        let mut start = ARROWS[s.arrows.0].1.unwrap_or(EdgeEnd::None);
        let mut end = ARROWS[s.arrows.1].1.unwrap_or(EdgeEnd::Arrow);
        if start != EdgeEnd::None && end == EdgeEnd::None {
            std::mem::swap(&mut from, &mut to);
            std::mem::swap(&mut start, &mut end);
        }
        // A start mark of another kind than the end's is not written.
        if start != end {
            start = EdgeEnd::None;
        }
        let letter = |end: EdgeEnd, arrow: &'static str| match end {
            EdgeEnd::None => "",
            EdgeEnd::Arrow => arrow,
            EdgeEnd::Circle => "o",
            EdgeEnd::Cross => "x",
        };
        let link = format!(
            "{}{}{}",
            letter(start, "<"),
            match (s.dashed, end) {
                (false, EdgeEnd::None) => "---",
                (false, _) => "--",
                (true, _) => "-.-",
            },
            letter(end, ">")
        );
        reader.out.lines.push(match &label {
            Some(t) => format!("  {from} {link}|{}| {to}", written(t)),
            None => format!("  {from} {link} {to}"),
        });
        if let Some(t) = &label {
            reader.out.outside |= outside(t, false);
        }
        let line = if s.dashed {
            EdgeLine::Dotted
        } else {
            EdgeLine::Normal
        };
        reader.out.edges.push((from, to, label, line, start, end));
    }
    reader.out
}

/// The bytes are well formed whatever the page: lines ended by `\n`, no trailing
/// spaces, an even indentation, the header first.
fn well_formed(source: &str) {
    assert!(source.starts_with("flowchart TB\n"));
    assert!(source.ends_with('\n'));
    for line in source.split_terminator('\n') {
        assert!(!line.is_empty() && !line.ends_with(' '), "{line:?}");
        assert!(!line.contains(['\r', '\t', '\u{0}']), "{line:?}");
        let indent = line.len() - line.trim_start_matches(' ').len();
        assert_eq!(indent % 2, 0, "{line:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    /// The source is what the contract says, line by line, and the parser reads the
    /// nodes, groups and edges back from it.
    #[test]
    fn a_page_exports_as_the_contract_says_and_reads_back(
        specs in prop::collection::vec(spec(), 0..24)
    ) {
        let page = page_of(&specs);
        let want = expected(&page, &specs);
        let got = flowchart(&page);
        well_formed(&got.source);
        prop_assert_eq!(&got, &flowchart(&page));
        let lines: Vec<&str> = got.source.lines().skip(1).collect();
        prop_assert_eq!(&lines, &want.lines);
        prop_assert_eq!(&got.left_out, &want.left_out);
        if want.outside {
            return Ok(());
        }

        let f = read(&got.source);
        let nodes: Vec<_> = f
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.label.clone(), n.shape))
            .collect();
        prop_assert_eq!(&nodes, &want.nodes);
        let groups: Vec<_> = f
            .subgraphs
            .iter()
            .map(|s| (s.id.clone(), s.title.clone(), s.nodes.clone(), s.subgraphs.clone()))
            .collect();
        prop_assert_eq!(&groups, &want.groups);
        let edges: Vec<_> = f
            .edges
            .iter()
            .map(|e| (e.from.clone(), e.to.clone(), e.label.clone(), e.line, e.start, e.end))
            .collect();
        prop_assert_eq!(&edges, &want.edges);
        prop_assert!(f.edges.iter().all(|e| e.length == 1));
    }

    /// Hidden layers and elements, and collapsed ones, change nothing.
    #[test]
    fn visibility_changes_nothing(specs in prop::collection::vec(spec(), 0..16)) {
        let page = page_of(&specs);
        let mut shown = page.clone();
        let ids: Vec<String> = shown.elements().iter().map(|e| e.id.clone()).collect();
        for id in ids {
            let e = shown.get_mut(&id).unwrap();
            e.visible = true;
            e.collapsed = false;
        }
        let mut hidden = page.clone();
        hidden.get_mut("1").unwrap().visible = false;
        prop_assert_eq!(&flowchart(&page), &flowchart(&shown));
        prop_assert_eq!(&flowchart(&page), &flowchart(&hidden));
    }
}

/// Any element under any other, cycles too: the export still ends, every node and
/// group has one line, and the source is well formed.
fn tangled() -> impl Strategy<Value = Page> {
    prop::collection::vec(
        (
            0..3u8,
            any::<usize>(),
            (any::<usize>(), any::<usize>()),
            "[a-c =]{0,3}",
        ),
        0..20,
    )
    .prop_map(|specs| {
        let count = specs.len();
        let name = |pick: usize| match pick % (count + 3) {
            0 => None,
            1 => Some("missing".to_owned()),
            2 => Some("0".to_owned()),
            p => Some(id_of(p - 3)),
        };
        let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
        page.root = Some("0".to_owned());
        page.push(element("0", None, ElementKind::Structural));
        for (i, (kind, parent, ends, label)) in specs.into_iter().enumerate() {
            let kind = [
                ElementKind::Shape,
                ElementKind::Edge,
                ElementKind::Structural,
            ][usize::from(kind)];
            let mut e = element(&id_of(i), name(parent).as_deref(), kind);
            if kind == ElementKind::Edge {
                e.source = name(ends.0);
                e.target = name(ends.1);
            }
            e.label = label;
            page.push(e);
        }
        page
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    #[test]
    fn a_page_that_is_no_tree_still_exports(page in tangled()) {
        let got = flowchart(&page);
        well_formed(&got.source);
        let is_label = |e: &Element| {
            e.kind == ElementKind::Shape
                && e.parent.as_deref().and_then(|p| page.get(p)).map(|p| p.kind)
                    == Some(ElementKind::Edge)
        };
        let shapes = page
            .elements()
            .iter()
            .filter(|e| {
                e.kind == ElementKind::Shape
                    && !is_label(e)
                    && !page.ancestors(&e.id).any(is_label)
            })
            .count();
        let edges = page.elements().iter().filter(|e| e.kind == ElementKind::Edge).count();
        let lines: Vec<&str> = got.source.lines().skip(1).map(str::trim_start).collect();
        let opened = lines.iter().filter(|l| l.starts_with("subgraph g")).count();
        let closed = lines.iter().filter(|l| **l == "end").count();
        let nodes = lines
            .iter()
            .filter(|l| l.starts_with('n') && !l.contains(" -"))
            .count();
        prop_assert_eq!(opened, closed);
        prop_assert_eq!(opened + nodes, shapes);
        prop_assert_eq!(lines.len() - opened - closed - nodes + got.left_out.len(), edges);
        let f = read(&got.source);
        prop_assert_eq!(f.nodes.len(), nodes);
        prop_assert_eq!(f.subgraphs.len(), opened);
    }
}

// ---- the round trip from a flowchart source -------------------------------------

const TEN: &[(&str, &str)] = &[
    ("[", "]"),
    ("(", ")"),
    ("[[", "]]"),
    ("[(", ")]"),
    ("((", "))"),
    ("(((", ")))"),
    ("{", "}"),
    ("{{", "}}"),
    ("[/", "/]"),
    ("[/", "\\]"),
];

/// Links of a source. None has marks of two kinds (`o--x`): the flowchart parser
/// reads both where upstream reads the end mark alone (06, open), and the export
/// writes the end mark alone.
const LINKS: &[&str] = &[
    "---", "-->", "--o", "--x", "<-->", "o--o", "x--x", "-.-", "-.->", "-.-o", "-.-x", "<-.->",
    "o-.-o", "x-.-x", "---->", "-..->", "-----",
];

const TEXTS: &[&str] = &[
    "Start",
    "two words",
    "a<br>b",
    "first<br/>second line",
    "100%",
    "it's",
    "x = y",
    "#35;1",
    "#quot;q#quot;",
    "a #amp; b",
    "(round) [square] {curly}",
    "é 日本",
    "to/from",
    "a-b",
    "end.",
    "<b>bold</b>",
    "q?",
    "semi; colon:",
    "#60;tag#62;",
    "p #124; q",
];

#[derive(Clone, Debug)]
struct Chart {
    direction: &'static str,
    /// Shape and text of each node, and the subgraph it is in.
    nodes: Vec<(usize, usize, Option<usize>)>,
    /// The subgraph each subgraph is in (one before it), and its title.
    subs: Vec<(Option<usize>, usize)>,
    /// Ends (nodes first, then subgraphs), link and text.
    edges: Vec<(usize, usize, usize, Option<usize>)>,
}

fn chart() -> impl Strategy<Value = Chart> {
    (1..8usize, 0..4usize)
        .prop_flat_map(|(nodes, subs)| {
            let subs = subs.min(nodes);
            (
                prop::sample::select(&["TB", "TD", "LR", "RL", "BT"][..]),
                prop::collection::vec((0..TEN.len(), 0..TEXTS.len(), any::<usize>()), nodes),
                prop::collection::vec((any::<usize>(), 0..TEXTS.len()), subs),
                prop::collection::vec(
                    (
                        0..nodes + subs,
                        0..nodes + subs,
                        0..LINKS.len(),
                        prop::option::of(0..TEXTS.len()),
                    ),
                    0..10,
                ),
            )
        })
        .prop_map(|(direction, nodes, subs, edges)| {
            let count = subs.len();
            Chart {
                direction,
                nodes: nodes
                    .into_iter()
                    .enumerate()
                    .map(|(i, (shape, text, pick))| {
                        // The first nodes fill the subgraphs, one each, so that none
                        // is empty.
                        let sub = if i < count {
                            Some(i)
                        } else {
                            match pick % (count + 1) {
                                0 => None,
                                p => Some(p - 1),
                            }
                        };
                        (shape, text, sub)
                    })
                    .collect(),
                subs: subs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (pick, title))| {
                        let parent = match pick % (i + 1) {
                            0 => None,
                            p => Some(p - 1),
                        };
                        (parent, title)
                    })
                    .collect(),
                edges,
            }
        })
}

impl Chart {
    /// Every text is told apart by a number in front, so that labels name the nodes.
    fn node_text(&self, i: usize) -> String {
        format!("N{i} {}", TEXTS[self.nodes[i].1])
    }

    fn sub_text(&self, i: usize) -> String {
        format!("S{i} {}", TEXTS[self.subs[i].1])
    }

    fn write_level(&self, sub: Option<usize>, depth: usize, out: &mut String) {
        let pad = "    ".repeat(depth);
        for (i, &(shape, _, parent)) in self.nodes.iter().enumerate() {
            if parent == sub {
                let (open, close) = TEN[shape];
                out.push_str(&format!(
                    "{pad}a{i}{open}\"{}\"{close}\n",
                    self.node_text(i)
                ));
            }
        }
        for (i, &(parent, _)) in self.subs.iter().enumerate() {
            if parent == sub {
                out.push_str(&format!("{pad}subgraph s{i} [\"{}\"]\n", self.sub_text(i)));
                self.write_level(Some(i), depth + 1, out);
                out.push_str(&format!("{pad}end\n"));
            }
        }
    }

    /// Whether the end `inner` is the subgraph `outer` or inside it.
    fn within(&self, inner: usize, outer: usize) -> bool {
        let Some(outer) = outer.checked_sub(self.nodes.len()) else {
            return false;
        };
        let mut at = match inner.checked_sub(self.nodes.len()) {
            Some(s) => Some(s),
            None => self.nodes[inner].2,
        };
        while let Some(s) = at {
            if s == outer {
                return true;
            }
            at = self.subs[s].0;
        }
        false
    }

    fn source(&self) -> String {
        let mut out = format!("flowchart {}\n", self.direction);
        self.write_level(None, 1, &mut out);
        let name = |end: usize| match end.checked_sub(self.nodes.len()) {
            Some(s) => format!("s{s}"),
            None => format!("a{end}"),
        };
        for &(from, to, link, text) in &self.edges {
            let link = LINKS[link];
            // `render` gives no label to an edge between a subgraph and what is
            // inside it (reported with this round): such an edge has none here.
            let text = text.filter(|_| !self.within(from, to) && !self.within(to, from));
            match text {
                Some(t) => out.push_str(&format!(
                    "    {} {link}|\"E {}\"| {}\n",
                    name(from),
                    TEXTS[t],
                    name(to)
                )),
                None => out.push_str(&format!("    {} {link} {}\n", name(from), name(to))),
            }
        }
        out
    }
}

/// What the round trip keeps: the nodes by label with their shape, the subgraphs by
/// title with what they hold, and the edges between labels, an edge with a mark only
/// at its start counted from its other end.
#[derive(Debug, PartialEq)]
struct Kept {
    nodes: BTreeMap<String, NodeShape>,
    subs: BTreeMap<String, (Vec<String>, Vec<String>)>,
    edges: Vec<(String, String, Option<String>, String)>,
    counts: (usize, usize, usize),
}

fn kept(f: &Flowchart) -> Kept {
    let mut names: HashMap<&str, &str> = f
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.label.as_str()))
        .collect();
    // An end that names a subgraph is the subgraph.
    for s in &f.subgraphs {
        names.insert(&s.id, &s.title);
    }
    let name = |id: &String| names[id.as_str()].to_owned();
    let sorted = |ids: &[String]| {
        let mut v: Vec<String> = ids.iter().map(name).collect();
        v.sort();
        v
    };
    let mut edges: Vec<_> = f
        .edges
        .iter()
        .map(|e| {
            let turned = e.start != EdgeEnd::None && e.end == EdgeEnd::None;
            let (from, to, start, end) = if turned {
                (&e.to, &e.from, e.end, e.start)
            } else {
                (&e.from, &e.to, e.start, e.end)
            };
            (
                name(from),
                name(to),
                e.label.clone(),
                format!("{:?} {start:?} {end:?}", e.line),
            )
        })
        .collect();
    edges.sort();
    Kept {
        nodes: f.nodes.iter().map(|n| (n.label.clone(), n.shape)).collect(),
        subs: f
            .subgraphs
            .iter()
            .map(|s| (s.title.clone(), (sorted(&s.nodes), sorted(&s.subgraphs))))
            .collect(),
        edges,
        counts: (f.nodes.len(), f.edges.len(), f.subgraphs.len()),
    }
}

fn round_trip(source: &str) -> (Flowchart, Flowchart) {
    let rendered = render(source, fonts()).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let Diagram::Flowchart(before) = rendered.structure else {
        panic!("not a flowchart");
    };
    let exported = flowchart(&rendered.page);
    assert_eq!(exported.left_out, Vec::<String>::new(), "{source}");
    well_formed(&exported.source);
    (before, read(&exported.source))
}

/// The page with one live block of `source`, detached as the operation `Detach`
/// leaves it: the generated elements real, the block an ordinary shape without text.
fn detached(source: &str) -> Page {
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    let mut block = element("block", Some("1"), ElementKind::Shape);
    block.label = source.to_owned();
    block.style = Style::parse("fillColor=none;strokeColor=none;");
    block.geometry = Some(Geometry {
        width: 400.0,
        height: 300.0,
        ..Geometry::default()
    });
    block
        .metadata
        .push((ROLE.to_owned(), live::BLOCK.to_owned()));
    page.push(block);
    let mut page = live::expand(&page).page.into_owned();
    let block = page.get_mut("block").unwrap();
    block.label.clear();
    block.metadata.retain(|(k, _)| k != ROLE);
    page
}

#[test]
fn the_round_trip_of_a_written_source() {
    let source = "flowchart LR\n    A[Start] --> B{Ok?}\n    subgraph one [First part]\n        \
                  B -.->|yes| C((Done))\n        subgraph two\n            D[(Store)] x--x \
                  E[[Sub]]\n        end\n    end\n    B -->|no| A\n    C --- two\n    \
                  F{{Hex}} <--> G[/In/]\n    G --> H[/Out\\]\n    H --> I(Round)\n    \
                  I --> J(((Twice)))\n";
    let (before, after) = round_trip(source);
    assert_eq!(kept(&after), kept(&before));
    assert_eq!(after.nodes.len(), 10);
    assert_eq!(after.subgraphs.len(), 2);
    assert_eq!(after.edges.len(), 9);
}

#[test]
fn a_detached_block_exports_inside_the_group_of_its_block() {
    let source = "flowchart TD\n    A[Start] --> B{Ok?}\n    subgraph one [First]\n        \
                  B -.->|yes| C((Done))\n    end\n    B --o A\n";
    let before = read(source);
    let exported = flowchart(&detached(source));
    assert_eq!(exported.left_out, Vec::<String>::new());
    let mut after = read(&exported.source);
    // The block itself is now a group around its diagram.
    let block = after.subgraphs.remove(0);
    assert_eq!((block.id.as_str(), block.title.as_str()), ("g1", "g1"));
    assert_eq!(block.subgraphs, ["g2"]);
    assert_eq!(block.nodes.len(), 2);
    assert_eq!(kept(&after), kept(&before));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(150))]

    /// The last bullet of "What holds".
    #[test]
    fn a_flowchart_source_keeps_its_structure(chart in chart()) {
        let source = chart.source();
        let (before, after) = round_trip(&source);
        prop_assert_eq!(before.nodes.len(), chart.nodes.len(), "{}", source);
        prop_assert_eq!(before.subgraphs.len(), chart.subs.len(), "{}", source);
        prop_assert_eq!(kept(&after), kept(&before), "{}", source);
        prop_assert!(after.edges.iter().all(|e| e.length == 1));
        prop_assert!(after
            .edges
            .iter()
            .all(|e| matches!(e.line, EdgeLine::Normal | EdgeLine::Dotted)));
    }

    /// The same after the block of the source is detached: the block is one more
    /// group, around everything.
    #[test]
    fn a_detached_block_keeps_its_structure(chart in chart()) {
        let source = chart.source();
        let before = read(&source);
        let exported = flowchart(&detached(&source));
        prop_assert_eq!(&exported.left_out, &Vec::<String>::new());
        let mut after = read(&exported.source);
        let block = after.subgraphs.remove(0);
        prop_assert_eq!(block.title.as_str(), "g1");
        prop_assert_eq!(kept(&after), kept(&before), "{}", source);
    }
}
