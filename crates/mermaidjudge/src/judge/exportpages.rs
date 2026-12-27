//! The pages M5 judges that are made here rather than kept as files: one rule of
//! "Contract (M5, fourth round)" each, the tables of the contract row by row, and
//! pages mixed from a fixed seed. The tables give what the contract says by hand
//! (`SHAPES`, `TEXTS`, `hand_link`); `cargo test` holds the judge's implementation to
//! them.

use super::export::{contract, Page};
use crate::cells::{self, Cell, File, Geo, Kind};

pub const BOX: &str = "rounded=0;whiteSpace=wrap;html=1;";
pub const PLAIN: &str = "rounded=0;whiteSpace=wrap;";
pub const EDGE: &str = "endArrow=classic;html=1;";
const LABEL: &str = "edgeLabel;html=1;align=center;verticalAlign=middle;resizable=0;points=[];";

/// A page being written: the root `0` and the layer `1` are there.
pub struct B {
    pub cells: Vec<Cell>,
}

impl Default for B {
    fn default() -> Self {
        B::new()
    }
}

impl B {
    pub fn new() -> B {
        B {
            cells: vec![
                Cell::new("0", None, Kind::Structural),
                Cell::new("1", Some("0"), Kind::Structural),
            ],
        }
    }

    pub fn layer(&mut self, id: &str) -> &mut Cell {
        self.cells.push(Cell::new(id, Some("0"), Kind::Structural));
        self.last()
    }

    fn last(&mut self) -> &mut Cell {
        let at = self.cells.len() - 1;
        &mut self.cells[at]
    }

    /// A shape.
    pub fn v(&mut self, id: &str, parent: &str, label: &str, style: &str) -> &mut Cell {
        let k = self.cells.len() as f64;
        let mut c = Cell::new(id, Some(parent), Kind::Shape);
        c.label = label.to_owned();
        c.style = style.to_owned();
        c.geo = Some(Geo {
            x: 20.0 + 30.0 * (k % 7.0),
            y: 20.0 + 25.0 * k,
            w: 120.0,
            h: 60.0,
            ..Geo::default()
        });
        self.cells.push(c);
        self.last()
    }

    /// An edge; an end that is `""` is not attached.
    pub fn e(
        &mut self,
        id: &str,
        parent: &str,
        source: &str,
        target: &str,
        label: &str,
        style: &str,
    ) -> &mut Cell {
        let mut c = Cell::new(id, Some(parent), Kind::Edge);
        c.label = label.to_owned();
        c.style = style.to_owned();
        c.source = (!source.is_empty()).then(|| source.to_owned());
        c.target = (!target.is_empty()).then(|| target.to_owned());
        c.geo = Some(Geo {
            relative: true,
            ..Geo::default()
        });
        self.cells.push(c);
        self.last()
    }

    /// A label shape of an edge.
    pub fn l(&mut self, id: &str, edge: &str, label: &str) -> &mut Cell {
        let c = self.v(id, edge, label, LABEL);
        c.connectable = false;
        c.geo = Some(Geo {
            relative: true,
            ..Geo::default()
        });
        c
    }

    pub fn file(self) -> File {
        File::new(self.cells)
    }

    pub fn text(self) -> String {
        cells::write(&self.file())
    }
}

fn page(area: &'static str, name: impl Into<String>, drawio: String) -> Page {
    let name = name.into();
    let expected = contract(&drawio, 1).unwrap_or_else(|e| panic!("{name}: {e}"));
    Page {
        name,
        area,
        drawio,
        expected,
        held: true,
    }
}

/// A page whose expected source is given by hand.
fn page_by_hand(
    area: &'static str,
    name: impl Into<String>,
    drawio: String,
    source: String,
) -> Page {
    let mut p = page(area, name, drawio);
    p.expected.source = source;
    p
}

// ---------------------------------------------------------------------------
// The shape table.

/// (name, style, what is written after `n1` for a node whose text is `S`), by hand
/// from the table "Node shape, by the element's style, the first rule that matches".
pub const SHAPES: &[(&str, &str, &str)] = &[
    (
        "rhombus-token",
        "rhombus;whiteSpace=wrap;html=1;",
        r#"{"S"}"#,
    ),
    (
        "rhombus-token-last",
        "whiteSpace=wrap;html=1;rhombus",
        r#"{"S"}"#,
    ),
    (
        "rhombus-shape",
        "shape=rhombus;whiteSpace=wrap;html=1;",
        r#"{"S"}"#,
    ),
    (
        "double-ellipse",
        "ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;aspect=fixed;",
        r#"((("S")))"#,
    ),
    (
        "double-ellipse-alone",
        "shape=doubleEllipse;whiteSpace=wrap;html=1;",
        r#"((("S")))"#,
    ),
    (
        "double-ellipse-before-token",
        "shape=doubleEllipse;ellipse;html=1;",
        r#"((("S")))"#,
    ),
    (
        "ellipse-token",
        "ellipse;whiteSpace=wrap;html=1;",
        r#"(("S"))"#,
    ),
    (
        "ellipse-token-last",
        "whiteSpace=wrap;html=1;aspect=fixed;ellipse",
        r#"(("S"))"#,
    ),
    (
        "ellipse-shape",
        "shape=ellipse;whiteSpace=wrap;html=1;",
        r#"(("S"))"#,
    ),
    (
        "hexagon",
        "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;fixedSize=1;",
        r#"{{"S"}}"#,
    ),
    (
        "cylinder",
        "shape=cylinder;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;",
        r#"[("S")]"#,
    ),
    (
        "cylinder3",
        "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;backgroundOutline=1;size=15;",
        r#"[("S")]"#,
    ),
    (
        "datastore",
        "shape=datastore;whiteSpace=wrap;html=1;",
        r#"[("S")]"#,
    ),
    (
        "process",
        "shape=process;whiteSpace=wrap;html=1;backgroundOutline=1;",
        r#"[["S"]]"#,
    ),
    (
        "parallelogram",
        "shape=parallelogram;perimeter=parallelogramPerimeter;whiteSpace=wrap;html=1;fixedSize=1;",
        r#"[/"S"/]"#,
    ),
    (
        "trapezoid",
        "shape=trapezoid;perimeter=trapezoidPerimeter;whiteSpace=wrap;html=1;fixedSize=1;",
        r#"[/"S"\]"#,
    ),
    ("rounded", "rounded=1;whiteSpace=wrap;html=1;", r#"("S")"#),
    (
        "rounded-last",
        "whiteSpace=wrap;html=1;rounded=1",
        r#"("S")"#,
    ),
    (
        "rounded-arc-50",
        "rounded=1;arcSize=50;whiteSpace=wrap;html=1;",
        r#"("S")"#,
    ),
    ("rect", "rounded=0;whiteSpace=wrap;html=1;", r#"["S"]"#),
    ("rect-no-style", "", r#"["S"]"#),
    (
        "rect-colours",
        "fillColor=#dae8fc;strokeColor=#6c8ebf;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-text",
        "text;html=1;align=center;verticalAlign=middle;",
        r#"["S"]"#,
    ),
    (
        "rect-triangle",
        "triangle;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-swimlane",
        "swimlane;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-shape-cube",
        "shape=cube;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-shape-of-a-library",
        "shape=mxgraph.flowchart.decision;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-shape-cylinder2",
        "shape=cylinder2;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-shape-document",
        "shape=document;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-shape-step",
        "shape=step;perimeter=stepPerimeter;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-hexagon-token",
        "hexagon;whiteSpace=wrap;html=1;",
        r#"["S"]"#,
    ),
    (
        "rect-rounded-0-dashed",
        "rounded=0;dashed=1;html=1;",
        r#"["S"]"#,
    ),
    (
        "ellipse-token-shape-cloud",
        "ellipse;shape=cloud;whiteSpace=wrap;html=1;",
        r#"(("S"))"#,
    ),
    (
        "rounded-shape-cube",
        "shape=cube;rounded=1;html=1;",
        r#"("S")"#,
    ),
];

/// The rows of the table as style parts that can stand together: (row, name, part,
/// whether the part is a `shape=` key, what is written).
const ROWS: &[(usize, &str, &str, bool, &str)] = &[
    (1, "rhombus", "rhombus", false, r#"{"S"}"#),
    (1, "shape-rhombus", "shape=rhombus", true, r#"{"S"}"#),
    (
        2,
        "double-ellipse",
        "shape=doubleEllipse",
        true,
        r#"((("S")))"#,
    ),
    (3, "ellipse", "ellipse", false, r#"(("S"))"#),
    (3, "shape-ellipse", "shape=ellipse", true, r#"(("S"))"#),
    (4, "hexagon", "shape=hexagon", true, r#"{{"S"}}"#),
    (5, "cylinder", "shape=cylinder", true, r#"[("S")]"#),
    (5, "cylinder3", "shape=cylinder3", true, r#"[("S")]"#),
    (5, "datastore", "shape=datastore", true, r#"[("S")]"#),
    (6, "process", "shape=process", true, r#"[["S"]]"#),
    (
        7,
        "parallelogram",
        "shape=parallelogram",
        true,
        r#"[/"S"/]"#,
    ),
    (8, "trapezoid", "shape=trapezoid", true, r#"[/"S"\]"#),
    (9, "rounded", "rounded=1", false, r#"("S")"#),
];

fn one_node(style: &str) -> String {
    let mut b = B::new();
    b.v("a", "1", "S", style);
    b.text()
}

fn shapes() -> Vec<Page> {
    let mut out: Vec<Page> = SHAPES
        .iter()
        .map(|(name, style, form)| {
            page_by_hand(
                "x-shapes",
                format!("shape-{name}"),
                one_node(style),
                format!("flowchart TB\n  n1{form}\n"),
            )
        })
        .collect();
    // "the first rule that matches": two rows in one style, in both orders.
    for (i, a) in ROWS.iter().enumerate() {
        for b in &ROWS[i + 1..] {
            if a.0 == b.0 || (a.3 && b.3) {
                continue;
            }
            for (first, second, order) in [(a, b, "then"), (b, a, "after")] {
                out.push(page_by_hand(
                    "x-shapes",
                    format!("first-match-{}-{order}-{}", a.1, b.1),
                    one_node(&format!("{};{};whiteSpace=wrap;html=1;", first.2, second.2)),
                    format!("flowchart TB\n  n1{}\n", a.4),
                ));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Links.

pub const ARROWS: &[Option<&str>] = &[
    None,
    Some("none"),
    Some("classic"),
    Some("block"),
    Some("open"),
    Some("oval"),
    Some("circle"),
    Some("ovalThin"),
    Some("circleThin"),
    Some("cross"),
    Some("diamond"),
];

/// By hand from "Links, by the edge's style": whether the edge is written the other
/// way round, and the link.
pub fn hand_link(dotted: bool, start: Option<&str>, end: Option<&str>) -> (bool, &'static str) {
    let kind = |v: Option<&str>, absent: char| match v {
        None => absent,
        Some("none") => '-',
        Some("oval" | "circle" | "ovalThin" | "circleThin") => 'o',
        Some("cross") => 'x',
        Some(_) => '>',
    };
    let (s, e) = (kind(start, '-'), kind(end, '>'));
    let turned = s != '-' && e == '-';
    let (s, e) = if turned { ('-', s) } else { (s, e) };
    // Marks of two different kinds: the end mark alone.
    let s = if s != '-' && s != e { '-' } else { s };
    let link = match (dotted, s, e) {
        (false, '-', '-') => "---",
        (false, '-', '>') => "-->",
        (false, '-', 'o') => "--o",
        (false, '-', 'x') => "--x",
        (false, '>', '>') => "<-->",
        (false, 'o', 'o') => "o--o",
        (false, 'x', 'x') => "x--x",
        (true, '-', '-') => "-.-",
        (true, '-', '>') => "-.->",
        (true, '-', 'o') => "-.-o",
        (true, '-', 'x') => "-.-x",
        (true, '>', '>') => "<-.->",
        (true, 'o', 'o') => "o-.-o",
        (true, 'x', 'x') => "x-.-x",
        _ => "?",
    };
    (turned, link)
}

fn edge_style(dashed: Option<&str>, start: Option<&str>, end: Option<&str>) -> String {
    let mut s = String::from("html=1;rounded=0;");
    if let Some(d) = dashed {
        s.push_str(&format!("dashed={d};"));
    }
    if let Some(a) = start {
        s.push_str(&format!("startArrow={a};startFill=1;"));
    }
    if let Some(a) = end {
        s.push_str(&format!("endArrow={a};endFill=1;"));
    }
    s
}

fn links() -> Vec<Page> {
    let mut out = Vec::new();
    for (dashed, dname) in [
        (None, "plain"),
        (Some("0"), "dashed-0"),
        (Some("1"), "dashed-1"),
    ] {
        for start in ARROWS {
            let mut b = B::new();
            b.v("a", "1", "A", BOX);
            b.v("b", "1", "B", BOX);
            let mut source = String::from("flowchart TB\n  n1[\"A\"]\n  n2[\"B\"]\n");
            for (k, end) in ARROWS.iter().enumerate() {
                b.e(
                    &format!("e{k}"),
                    "1",
                    "a",
                    "b",
                    "",
                    &edge_style(dashed, *start, *end),
                );
                let (turned, link) = hand_link(dashed == Some("1"), *start, *end);
                source.push_str(&if turned {
                    format!("  n2 {link} n1\n")
                } else {
                    format!("  n1 {link} n2\n")
                });
            }
            out.push(page_by_hand(
                "x-links",
                format!("links-{dname}-start-{}", start.unwrap_or("absent")),
                b.text(),
                source,
            ));
        }
    }
    let single = |name: &str, style: &str, label: &str, line: &str| {
        let mut b = B::new();
        b.v("a", "1", "A", BOX);
        b.v("b", "1", "B", BOX);
        b.e("e", "1", "a", "b", label, style);
        page_by_hand(
            "x-links",
            format!("link-{name}"),
            b.text(),
            format!("flowchart TB\n  n1[\"A\"]\n  n2[\"B\"]\n  {line}\n"),
        )
    };
    out.push(single("no-style", "", "", "n1 --> n2"));
    out.push(single(
        "stroke-width-3",
        "endArrow=classic;html=1;strokeWidth=3;",
        "",
        "n1 --> n2",
    ));
    out.push(single(
        "stroke-width-3-dashed",
        "endArrow=classic;html=1;strokeWidth=3;dashed=1;",
        "",
        "n1 -.-> n2",
    ));
    out.push(single(
        "stroke-width-10-no-end",
        "endArrow=none;html=1;strokeWidth=10;",
        "",
        "n1 --- n2",
    ));
    out.push(single(
        "dash-pattern-only",
        "endArrow=classic;html=1;dashPattern=1 4;",
        "",
        "n1 --> n2",
    ));
    out.push(single(
        "dashed-with-pattern",
        "endArrow=classic;html=1;dashed=1;dashPattern=8 8;",
        "",
        "n1 -.-> n2",
    ));
    out.push(single(
        "dashed-last",
        "html=1;endArrow=block;dashed=1",
        "",
        "n1 -.-> n2",
    ));
    out.push(single(
        "orthogonal",
        "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;",
        "",
        "n1 --> n2",
    ));
    out.push(single(
        "curved-no-ends",
        "curved=1;endArrow=none;startArrow=none;html=1;",
        "",
        "n1 --- n2",
    ));
    out.push(single(
        "end-fill-0",
        "endArrow=oval;endFill=0;html=1;",
        "",
        "n1 --o n2",
    ));
    out.push(single(
        "er-ends",
        "startArrow=ERmandOne;endArrow=ERmany;html=1;",
        "",
        "n1 <--> n2",
    ));
    out.push(single(
        "turned-with-text",
        "startArrow=classic;endArrow=none;html=1;",
        "back",
        "n2 -->|\"back\"| n1",
    ));
    out.push(single(
        "turned-circle-dotted-with-text",
        "startArrow=oval;endArrow=none;dashed=1;html=1;",
        "o",
        "n2 -.-o|\"o\"| n1",
    ));
    out.push(single(
        "both-with-text",
        "startArrow=cross;endArrow=oval;html=1;",
        "both",
        "n1 --o|\"both\"| n2",
    ));
    out.push(single(
        "not-turned-with-both",
        "startArrow=classic;endArrow=classic;html=1;",
        "",
        "n1 <--> n2",
    ));
    // A turned edge between a group and a node, and a loop with a start mark only.
    let mut b = B::new();
    b.v("g", "1", "G", BOX);
    b.v("in", "g", "In", BOX);
    b.v("out", "1", "Out", BOX);
    b.e(
        "e1",
        "1",
        "g",
        "out",
        "",
        "startArrow=classic;endArrow=none;html=1;",
    );
    b.e(
        "e2",
        "1",
        "out",
        "out",
        "",
        "startArrow=cross;endArrow=none;html=1;",
    );
    b.e(
        "e3",
        "1",
        "in",
        "g",
        "",
        "startArrow=oval;endArrow=none;dashed=1;html=1;",
    );
    out.push(page_by_hand(
        "x-links",
        "link-turned-group-and-loop",
        b.text(),
        "flowchart TB\n  subgraph g1 [\"G\"]\n    n1[\"In\"]\n  end\n  n2[\"Out\"]\n  n2 --> g1\n  n2 --x n2\n  g1 -.-o n1\n".to_owned(),
    ));
    out
}

// ---------------------------------------------------------------------------
// Texts.

/// (area, name, label, whether the style has `html=1`, the text as it is written
/// between the quotes; empty when the text is empty), by hand from "Text".
pub const TEXTS: &[(&str, &str, &str, bool, &str)] = &[
    // Every escaped character.
    ("x-escape", "hash", "a#b", false, "a#35;b"),
    ("x-escape", "quote", "a\"b", false, "a#34;b"),
    ("x-escape", "less", "a<b", false, "a#60;b"),
    ("x-escape", "greater", "a>b", false, "a#62;b"),
    ("x-escape", "pipe", "a|b", false, "a#124;b"),
    ("x-escape", "ampersand", "a&b", false, "a#38;b"),
    ("x-escape", "backtick", "a`b", false, "a#96;b"),
    ("x-escape", "break", "a\nb", false, "a<br/>b"),
    ("x-escape", "all-seven", "#\"<>|&`", false, "#35;#34;#60;#62;#124;#38;#96;"),
    ("x-escape", "doubled", "##\"\"&&", false, "#35;#35;#34;#34;#38;#38;"),
    ("x-escape", "alone-hash", "#", false, "#35;"),
    ("x-escape", "alone-quote", "\"", false, "#34;"),
    ("x-escape", "alone-pipe", "|", false, "#124;"),
    ("x-escape", "quoted-word", "\"word\"", false, "#34;word#34;"),
    ("x-escape", "a-code-as-text", "#35;", false, "#35;35;"),
    ("x-escape", "an-entity-as-text", "&amp;", false, "#38;amp;"),
    ("x-escape", "a-tag-as-text", "<br/>", false, "#60;br/#62;"),
    ("x-escape", "bold-as-text", "<b>x</b>", false, "#60;b#62;x#60;/b#62;"),
    ("x-escape", "backticks-around", "`code`", false, "#96;code#96;"),
    ("x-escape", "arrow-as-text", "a --> b", false, "a --#62; b"),
    ("x-escape", "pipes-around", "|a|b|", false, "#124;a#124;b#124;"),
    ("x-escape", "three-lines", "a\nb\nc", false, "a<br/>b<br/>c"),
    ("x-escape", "break-between-codes", "a#\n\"b", false, "a#35;<br/>#34;b"),
    ("x-escape", "decoded-ampersand", "a &amp; b", true, "a #38; b"),
    ("x-escape", "decoded-angles", "1 &lt; 2 &gt; 0", true, "1 #60; 2 #62; 0"),
    ("x-escape", "decoded-quotes", "&quot;q&quot;", true, "#34;q#34;"),
    ("x-escape", "decoded-hash", "&#35;1", true, "#35;1"),
    ("x-escape", "decoded-pipe-backtick", "&#124;&#96;", true, "#124;#96;"),
    ("x-escape", "html-break", "a<br>b", true, "a<br/>b"),
    // "Nothing else is changed."
    ("x-escape", "kept-apostrophe", "it's", false, "it's"),
    ("x-escape", "kept-semicolon", "a;b", false, "a;b"),
    ("x-escape", "kept-colon", "a: b", false, "a: b"),
    ("x-escape", "kept-braces", "{a}", false, "{a}"),
    ("x-escape", "kept-brackets", "[a]", false, "[a]"),
    ("x-escape", "kept-parentheses", "(a)", false, "(a)"),
    ("x-escape", "kept-backslash", "a\\b", false, "a\\b"),
    ("x-escape", "kept-slash", "a/b", false, "a/b"),
    ("x-escape", "kept-percent", "100%", false, "100%"),
    ("x-escape", "kept-at", "a@b", false, "a@b"),
    ("x-escape", "kept-dollar", "$5", false, "$5"),
    ("x-escape", "kept-stars", "*a* _b_ ~c~", false, "*a* _b_ ~c~"),
    ("x-escape", "kept-equals", "a=b", false, "a=b"),
    ("x-escape", "kept-equals-last", "a=", false, "a="),
    ("x-escape", "kept-equals-alone", "=", false, "="),
    ("x-escape", "kept-comma-dot", "a, b. c!", false, "a, b. c!"),
    ("x-escape", "kept-word-end", "end", false, "end"),
    ("x-escape", "kept-word-subgraph", "subgraph", false, "subgraph"),
    ("x-escape", "kept-comment-marker", "a %% b", false, "a %% b"),
    ("x-escape", "kept-comment-marker-first", "%% note", false, "%% note"),
    ("x-escape", "kept-accents", "caf\u{e9} \u{fc}ber", false, "caf\u{e9} \u{fc}ber"),
    ("x-escape", "kept-cjk", "\u{65e5}\u{672c}\u{8a9e}", false, "\u{65e5}\u{672c}\u{8a9e}"),
    ("x-escape", "kept-astral", "\u{1d11e} clef", false, "\u{1d11e} clef"),
    ("x-escape", "kept-closers", "] ) } \\] /]", false, "] ) } \\] /]"),
    ("x-escape", "kept-openers", "[ ( { [/ [(", false, "[ ( { [/ [("),
    // HTML labels: line breaks.
    ("x-html", "br", "a<br>b", true, "a<br/>b"),
    ("x-html", "br-slash", "a<br/>b", true, "a<br/>b"),
    ("x-html", "br-space-slash", "a<br />b", true, "a<br/>b"),
    ("x-html", "br-twice", "a<br><br>b", true, "a<br/>b"),
    ("x-html", "br-at-the-ends", "<br>a<br>", true, "a"),
    ("x-html", "br-three-lines", "a<br>b<br/>c", true, "a<br/>b<br/>c"),
    ("x-html", "div", "<div>a</div><div>b</div>", true, "a<br/>b"),
    ("x-html", "div-end-only", "a<div>b</div>c", true, "ab<br/>c"),
    ("x-html", "div-attributes", "<div style=\"text-align: left\">a</div>b", true, "a<br/>b"),
    ("x-html", "div-nested", "<div><div>a</div></div>b", true, "a<br/>b"),
    ("x-html", "p", "<p>a</p><p>b</p>", true, "a<br/>b"),
    ("x-html", "p-end-only", "a<p>b</p>c", true, "ab<br/>c"),
    ("x-html", "li", "<ul><li>a</li><li>b</li></ul>c", true, "a<br/>b<br/>c"),
    ("x-html", "ol-li", "<ol><li>one</li><li>two</li></ol>", true, "one<br/>two"),
    ("x-html", "tr", "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>", true, "ab<br/>c"),
    ("x-html", "h1", "<h1>a</h1>b", true, "a<br/>b"),
    ("x-html", "h2", "<h2>a</h2>b", true, "a<br/>b"),
    ("x-html", "h3", "<h3>a</h3>b", true, "a<br/>b"),
    ("x-html", "h4", "<h4>a</h4>b", true, "a<br/>b"),
    ("x-html", "h5", "<h5>a</h5>b", true, "a<br/>b"),
    ("x-html", "h6", "<h6>a</h6>b", true, "a<br/>b"),
    ("x-html", "div-and-br", "<div>a<br></div><div>b</div>", true, "a<br/>b"),
    // Other tags are removed.
    ("x-html", "span", "<span>a</span>b", true, "ab"),
    ("x-html", "bold-italic-underline", "<b>a</b> <i>b</i> <u>c</u>", true, "a b c"),
    ("x-html", "font", "<font color=\"#ff0000\" style=\"font-size: 14px\">red</font>", true, "red"),
    ("x-html", "anchor", "<a href=\"https://example.com/x?y=1\">link</a>", true, "link"),
    ("x-html", "image", "a<img src=\"x.png\"/>b", true, "ab"),
    ("x-html", "rule", "a<hr>b", true, "ab"),
    ("x-html", "blockquote", "<blockquote>a</blockquote>b", true, "ab"),
    ("x-html", "sub-sup", "x<sup>2</sup> + y<sub>1</sub>", true, "x2 + y1"),
    ("x-html", "nested-inline", "<b><i><u>deep</u></i></b>", true, "deep"),
    ("x-html", "style-element", "<style>p { color: red; }</style>a", true, "a"),
    ("x-html", "script-element", "a<script>alert(1)</script>b", true, "ab"),
    ("x-html", "style-with-attributes", "a<style type=\"text/css\">b { x: y }</style>c", true, "ac"),
    ("x-html", "style-attribute-kept-text", "<span style=\"color: red\">kept</span>", true, "kept"),
    // References.
    ("x-html", "amp", "Tom &amp; Jerry", true, "Tom #38; Jerry"),
    ("x-html", "lt-gt", "&lt;b&gt;", true, "#60;b#62;"),
    ("x-html", "quot", "say &quot;hi&quot;", true, "say #34;hi#34;"),
    ("x-html", "apos", "it&apos;s", true, "it's"),
    ("x-html", "nbsp", "a&nbsp;b", true, "a b"),
    ("x-html", "nbsp-twice", "a&nbsp;&nbsp;b", true, "a b"),
    ("x-html", "nbsp-at-the-ends", "&nbsp;a&nbsp;", true, "a"),
    ("x-html", "decimal", "&#65;&#66;", true, "AB"),
    ("x-html", "hexadecimal", "&#x41;&#x4a;&#x4B;", true, "AJK"),
    ("x-html", "decimal-accent", "caf&#233;", true, "caf\u{e9}"),
    ("x-html", "hexadecimal-astral", "&#x1D11E;", true, "\u{1d11e}"),
    ("x-html", "decoded-once", "&amp;lt;", true, "#38;lt;"),
    ("x-html", "amp-amp", "&amp;amp;", true, "#38;amp;"),
    ("x-html", "another-reference-stays", "&copy; 2026", true, "#38;copy; 2026"),
    ("x-html", "tags-before-references", "&lt;br&gt;", true, "#60;br#62;"),
    ("x-html", "numeric-angle-is-no-tag", "a&#60;br&#62;b", true, "a#60;br#62;b"),
    ("x-html", "numeric-line-feed", "a&#10;b", true, "a<br/>b"),
    ("x-html", "numeric-tab", "a&#9;b", true, "a b"),
    ("x-html", "line-feed-in-html", "a\nb", true, "a<br/>b"),
    ("x-html", "spaces-around-br", "a <br> b", true, "a<br/>b"),
    ("x-html", "spaces-in-html", "  a   b  ", true, "a b"),
    ("x-html", "a-card", "<div style=\"text-align: center\"><b>Order</b></div><div><i>id: int</i><br>total: &lt;money&gt;</div>", true, "Order<br/>id: int<br/>total: #60;money#62;"),
    // Empty after reading.
    ("x-html", "only-br", "<br>", true, ""),
    ("x-html", "only-div", "<div></div>", true, ""),
    ("x-html", "only-nbsp", "&nbsp;", true, ""),
    ("x-html", "only-bold", "<b></b>", true, ""),
    ("x-html", "only-style", "<style>x</style>", true, ""),
    ("x-html", "only-spaces-in-div", "<div>  </div><div><br></div>", true, ""),
    // "Otherwise the label is taken as it is."
    ("x-html", "plain-br", "a<br>b", false, "a#60;br#62;b"),
    ("x-html", "plain-div", "<div>a</div>", false, "#60;div#62;a#60;/div#62;"),
    ("x-html", "plain-reference", "a &lt; b", false, "a #38;lt; b"),
    ("x-html", "plain-numeric", "&#65;", false, "#38;#35;65;"),
    ("x-html", "plain-nbsp", "a&nbsp;b", false, "a#38;nbsp;b"),
    ("x-html", "plain-style-element", "<style>x</style>a", false, "#60;style#62;x#60;/style#62;a"),
    // Whitespace and control characters.
    ("x-space", "two-lines", "a\nb", false, "a<br/>b"),
    ("x-space", "empty-line-between", "a\n\nb", false, "a<br/>b"),
    ("x-space", "empty-lines-at-the-ends", "\n\na\n\n", false, "a"),
    ("x-space", "spaces-at-the-ends", "  a  ", false, "a"),
    ("x-space", "run-of-spaces", "a    b", false, "a b"),
    ("x-space", "runs-of-spaces", "a  b   c    d", false, "a b c d"),
    ("x-space", "tab-inside", "a\tb", false, "a b"),
    ("x-space", "tabs-at-the-ends", "\ta\t", false, "a"),
    ("x-space", "tab-among-spaces", "a \t b", false, "a b"),
    ("x-space", "carriage-return-line-feed", "a\r\nb", false, "a<br/>b"),
    ("x-space", "carriage-return-alone", "a\rb", false, "ab"),
    ("x-space", "spaces-around-lines", " a \n b ", false, "a<br/>b"),
    ("x-space", "line-of-spaces", "a\n   \nb", false, "a<br/>b"),
    ("x-space", "line-of-tabs", "a\n\t\t\nb", false, "a<br/>b"),
    ("x-space", "runs-on-each-line", "a  b\nc   d", false, "a b<br/>c d"),
    ("x-space", "delete-character", "a\u{7f}b", false, "ab"),
    ("x-space", "delete-among-spaces", "a \u{7f} b", false, "a b"),
    ("x-space", "control-1", "a&#1;b", true, "ab"),
    ("x-space", "control-8", "a&#8;b", true, "ab"),
    ("x-space", "control-11", "a&#11;b", true, "ab"),
    ("x-space", "control-12", "a&#12;b", true, "ab"),
    ("x-space", "control-13", "a&#13;b", true, "ab"),
    ("x-space", "control-27", "a&#x1b;b", true, "ab"),
    ("x-space", "control-31", "a&#31;b", true, "ab"),
    ("x-space", "control-127", "a&#127;b", true, "ab"),
    ("x-space", "control-among-spaces", "a &#7; b", true, "a b"),
    ("x-space", "unicode-kept", "\u{e9}t\u{e9} \u{4e2d}\u{6587}", false, "\u{e9}t\u{e9} \u{4e2d}\u{6587}"),
    // Empty texts.
    ("x-space", "empty", "", false, ""),
    ("x-space", "empty-html", "", true, ""),
    ("x-space", "only-a-space", " ", false, ""),
    ("x-space", "only-spaces", "     ", false, ""),
    ("x-space", "only-a-line-feed", "\n", false, ""),
    ("x-space", "only-a-tab", "\t", false, ""),
    ("x-space", "only-spaces-and-lines", " \n \t \n ", false, ""),
    ("x-space", "only-a-control", "&#2;", true, ""),
];

/// The page of a row of `TEXTS`: the label on a node, on a group and on an edge.
fn text_drawio(label: &str, html: bool) -> String {
    let mut b = B::new();
    b.v("a", "1", label, if html { BOX } else { PLAIN });
    b.v("g", "1", label, if html { BOX } else { PLAIN });
    b.v("in", "g", "in", BOX);
    b.e(
        "e",
        "1",
        "a",
        "in",
        label,
        if html { EDGE } else { "endArrow=classic;" },
    );
    b.text()
}

/// By hand: the source of such a page, for a text written as `w`.
pub fn text_source(w: &str) -> String {
    if w.is_empty() {
        "flowchart TB\n  n1[\"n1\"]\n  subgraph g1 [\"g1\"]\n    n2[\"in\"]\n  end\n  n1 --> n2\n"
            .to_owned()
    } else {
        format!("flowchart TB\n  n1[\"{w}\"]\n  subgraph g1 [\"{w}\"]\n    n2[\"in\"]\n  end\n  n1 -->|\"{w}\"| n2\n")
    }
}

fn texts() -> Vec<Page> {
    let mut out: Vec<Page> = TEXTS
        .iter()
        .map(|(area, name, label, html, written)| {
            page_by_hand(
                area,
                format!("{}-{name}", &area[2..]),
                text_drawio(label, *html),
                text_source(written),
            )
        })
        .collect();
    // A text of every escaped character in the brackets of every shape.
    let mut b = B::new();
    let mut source = String::from("flowchart TB\n");
    for (k, (_, _, part, _, form)) in ROWS.iter().enumerate() {
        b.v(
            &format!("s{k}"),
            "1",
            "a#\"<>|&`\nb ] ) } /",
            &format!("{part};whiteSpace=wrap;"),
        );
        source.push_str(&format!(
            "  n{}{}\n",
            k + 1,
            form.replace("\"S\"", "\"a#35;#34;#60;#62;#124;#38;#96;<br/>b ] ) } /\"")
        ));
    }
    out.push(page_by_hand(
        "x-escape",
        "escape-in-every-shape",
        b.text(),
        source,
    ));
    // `html=0` is not `html=1`, and neither is no `html` at all.
    for (name, style) in [
        ("html-0", "whiteSpace=wrap;html=0;"),
        ("html-absent", "whiteSpace=wrap;"),
        ("html-2", "whiteSpace=wrap;html=2;"),
    ] {
        let mut b = B::new();
        b.v("a", "1", "<b>x</b><br>&amp;", style);
        out.push(page_by_hand(
            "x-html",
            format!("html-not-on-{name}"),
            b.text(),
            "flowchart TB\n  n1[\"#60;b#62;x#60;/b#62;#60;br#62;#38;amp;\"]\n".to_owned(),
        ));
    }
    let mut b = B::new();
    b.v(
        "a",
        "1",
        "<b>x</b><br>&amp;",
        "whiteSpace=wrap;rounded=1;html=1",
    );
    out.push(page_by_hand(
        "x-html",
        "html-on-last-in-style",
        b.text(),
        "flowchart TB\n  n1(\"x<br/>#38;\")\n".to_owned(),
    ));
    out
}

// ---------------------------------------------------------------------------
// Classification, IDs, the form of the source, edges left out, edge texts.

fn chain(depth: usize) -> String {
    let mut b = B::new();
    let mut parent = "1".to_owned();
    for d in 0..depth {
        let id = format!("g{d}");
        b.v(
            &id,
            &parent,
            &format!("L{d}"),
            "swimlane;whiteSpace=wrap;html=1;",
        );
        parent = id;
    }
    b.v("leaf", &parent, "Leaf", BOX);
    b.e("e", "1", "leaf", "g0", "", EDGE);
    b.text()
}

fn block(b: &mut B, id: &str, parent: &str, source: &str, style: &str) {
    let c = b.v(id, parent, source, style);
    c.props = vec![("mermaid".to_owned(), "block".to_owned())];
}

fn rules() -> Vec<Page> {
    let mut out = Vec::new();
    let mut add = |area: &'static str, name: &str, b: B| out.push(page(area, name, b.text()));

    // What is exported.
    let mut b = B::new();
    b.v("g", "1", "G", "rhombus;whiteSpace=wrap;html=1;");
    b.v("a", "g", "A", BOX);
    add("x-classify", "classify-group-style-rhombus-is-a-group", b);
    let mut b = B::new();
    b.v("g", "1", "G", "ellipse;rounded=1;whiteSpace=wrap;html=1;");
    b.v("a", "g", "A", "ellipse;html=1;");
    add("x-classify", "classify-group-style-ellipse-is-a-group", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e("e1", "a", "a", "b", "", EDGE);
    b.e("e2", "a", "b", "a", "", EDGE);
    add("x-classify", "classify-only-edge-children-is-a-node", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("e1", "a", "a", "c", "", EDGE);
    b.v("c", "a", "C", BOX);
    add(
        "x-classify",
        "classify-edge-and-shape-children-is-a-group",
        b,
    );
    let mut b = B::new();
    b.v("a", "1", "A", BOX).visible = false;
    b.v("g", "1", "G", BOX).visible = false;
    b.v("c", "g", "C", BOX);
    b.e("e", "1", "a", "c", "hidden", EDGE).visible = false;
    add("x-classify", "classify-hidden-elements", b);
    let mut b = B::new();
    b.v("g", "1", "G", "swimlane;whiteSpace=wrap;html=1;")
        .collapsed = true;
    b.v("c", "g", "C", BOX);
    b.v("d", "g", "D", BOX);
    b.e("e", "g", "c", "d", "", EDGE);
    add("x-classify", "classify-collapsed-group", b);
    let mut b = B::new();
    b.cells[1].visible = false;
    b.v("a", "1", "A", BOX);
    b.layer("L2").style = "locked=1;".to_owned();
    b.v("c", "L2", "C", BOX);
    b.e("e", "L2", "c", "a", "", EDGE);
    add("x-classify", "classify-hidden-and-locked-layers", b);
    let mut b = B::new();
    b.layer("L2");
    b.layer("L3");
    b.v("c", "L3", "Third", BOX);
    b.v("b", "L2", "Second", BOX);
    b.v("a", "1", "First", BOX);
    b.e("e", "L3", "a", "c", "", EDGE);
    add("x-classify", "classify-three-layers-in-layer-order", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("e", "1", "a", "a", "", EDGE);
    b.l("t", "e", "loop");
    b.v("c", "1", "C", BOX);
    add("x-classify", "classify-label-shape-is-no-node", b);
    let mut b = B::new();
    block(
        &mut b,
        "blk",
        "1",
        "flowchart LR\n  x --> y\n",
        "fillColor=none;strokeColor=none;",
    );
    b.v("a", "1", "A", BOX);
    b.e("e", "1", "a", "blk", "", EDGE);
    add(
        "x-classify",
        "classify-live-block-is-a-node-without-text",
        b,
    );
    let mut b = B::new();
    block(
        &mut b,
        "blk",
        "1",
        "sequenceDiagram\n  A->>B: hi\n",
        "ellipse;fillColor=none;",
    );
    add("x-classify", "classify-live-block-shape-by-its-style", b);
    let mut b = B::new();
    block(
        &mut b,
        "blk",
        "1",
        "not a diagram at all",
        "rounded=1;html=1;",
    );
    b.e("e", "1", "blk", "blk", "", EDGE);
    add("x-classify", "classify-live-block-refused-source", b);
    // A block in its file form: the source in `mermaid-source`, generated children.
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    {
        let c = b.v("blk", "1", "", "fillColor=none;strokeColor=none;");
        c.props = vec![
            ("mermaid".to_owned(), "block".to_owned()),
            (
                "mermaid-source".to_owned(),
                "flowchart TD\n  x[One] --> y[Two]\n".to_owned(),
            ),
        ];
    }
    b.v("gx", "blk", "One", BOX).props = vec![("mermaid".to_owned(), "node:x".to_owned())];
    b.v("gy", "blk", "Two", BOX).props = vec![("mermaid".to_owned(), "node:y".to_owned())];
    b.e("ge", "blk", "gx", "gy", "", EDGE).props =
        vec![("mermaid".to_owned(), "edge:0".to_owned())];
    b.e("e", "1", "a", "gy", "into", EDGE);
    b.v("z", "1", "Z", BOX);
    add("x-classify", "classify-live-block-file-form", b);
    // Settled 2026-12-27: a live block is always a node; what is below a live block
    // or a label shape is not exported.
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    block(
        &mut b,
        "blk",
        "1",
        "flowchart TD\n  x --> y\n",
        "rounded=1;fillColor=none;",
    );
    b.v("k", "blk", "Kid", BOX);
    b.v("k2", "k", "Grandkid", BOX);
    b.v("c", "1", "C", BOX);
    b.e("e1", "1", "a", "blk", "to the block", EDGE);
    b.e("x1", "1", "a", "k", "", EDGE);
    b.e("x2", "1", "k2", "c", "", EDGE);
    b.e("e2", "1", "blk", "c", "", EDGE);
    add("x-classify", "classify-live-block-with-shapes-under-it", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("e", "1", "a", "c", "own", EDGE);
    b.l("t", "e", "label");
    b.v("u", "t", "Under the label", BOX);
    b.v("w", "u", "Deeper", BOX);
    b.v("c", "1", "C", BOX);
    b.e("x1", "1", "u", "c", "", EDGE);
    b.e("x2", "1", "a", "w", "", EDGE);
    b.v("d", "1", "D", BOX);
    add("x-classify", "classify-shapes-below-a-label-shape", b);
    let mut b = B::new();
    b.v("g", "1", "G", BOX);
    block(&mut b, "blk", "g", "flowchart TD\n  x\n", "fillColor=none;");
    b.v("k", "blk", "", BOX);
    b.v("h", "blk", "H", BOX);
    b.v("hk", "h", "", BOX);
    b.v("z", "g", "", BOX);
    add("x-ids", "ids-shapes-below-a-live-block-take-no-number", b);
    for depth in [1, 2, 3, 5, 8, 12, 40] {
        out.push(page(
            "x-classify",
            format!("classify-nesting-{depth}-deep"),
            chain(depth),
        ));
    }
    let mut add = |area: &'static str, name: &str, b: B| out.push(page(area, name, b.text()));
    let mut b = B::new();
    for (id, label) in [("a", "A"), ("b", "B")] {
        let c = b.v(id, "1", label, BOX);
        c.props = vec![
            ("link".to_owned(), "https://example.com".to_owned()),
            ("tooltip".to_owned(), "t".to_owned()),
        ];
    }
    b.e("e", "1", "a", "b", "with properties", EDGE).props =
        vec![("weight".to_owned(), "3".to_owned())];
    add("x-classify", "classify-elements-with-properties", b);
    let mut b = B::new();
    b.v("g", "1", "G", BOX);
    for k in 0..30 {
        b.v(&format!("c{k}"), "g", &format!("C{k}"), BOX);
    }
    add("x-classify", "classify-wide-group", b);
    let mut b = B::new();
    b.v("g1", "1", "", BOX);
    b.v("g2", "g1", "", BOX);
    b.v("g3", "g2", "", BOX);
    b.v("x", "g3", "", BOX);
    b.v("y", "g1", "", BOX);
    add("x-classify", "classify-nested-groups-without-texts", b);

    // IDs.
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("g", "1", "G", BOX);
    b.v("b", "1", "B", BOX);
    b.v("c", "g", "C", BOX);
    b.v("h", "1", "H", BOX);
    b.v("d", "g", "D", BOX);
    b.v("e", "h", "E", BOX);
    add("x-ids", "ids-children-after-later-shapes", b);
    let mut b = B::new();
    for k in 0..12 {
        b.v(&format!("g{k}"), "1", "", BOX);
    }
    for k in (0..12).rev() {
        b.v(&format!("c{k}"), &format!("g{k}"), "", BOX);
    }
    add("x-ids", "ids-past-nine", b);
    let mut b = B::new();
    b.layer("L2");
    b.v("p", "L2", "P", BOX);
    b.v("a", "1", "A", BOX);
    b.v("q", "L2", "Q", BOX);
    b.v("g", "1", "G", BOX);
    b.v("r", "L2", "R", BOX);
    b.v("c", "g", "C", BOX);
    b.e("e", "1", "p", "c", "", EDGE);
    add("x-ids", "ids-two-layers-interleaved", b);
    let mut b = B::new();
    b.v("n7", "1", "", BOX);
    b.v("g3", "1", "", BOX);
    b.v("n1", "g3", "n2", BOX);
    b.e("n2", "1", "n1", "n7", "", EDGE);
    add("x-ids", "ids-of-the-file-look-like-new-ones", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("e", "1", "a", "c", "", EDGE);
    b.l("t1", "e", "one");
    b.v("c", "1", "C", BOX);
    b.l("t2", "e", "two");
    b.v("d", "1", "D", BOX);
    add("x-ids", "ids-label-shapes-take-no-number", b);
    let mut b = B::new();
    b.v("g", "1", "G", BOX);
    b.v("h", "g", "H", BOX);
    b.v("a", "h", "A", BOX);
    b.v("i", "1", "I", BOX);
    b.v("b", "i", "B", BOX);
    add("x-ids", "ids-groups-count-apart-from-nodes", b);

    // The source.
    add("x-form", "form-empty-page", B::new());
    let mut b = B::new();
    b.cells.truncate(1);
    add("x-form", "form-no-layer", b);
    let mut b = B::new();
    b.layer("L2");
    b.layer("L3");
    add("x-form", "form-empty-layers", b);
    let mut b = B::new();
    b.v("a", "1", "Only", BOX);
    add("x-form", "form-one-node", b);
    let mut b = B::new();
    b.e("e1", "1", "c", "a", "first in the file", EDGE);
    b.v("a", "1", "A", BOX);
    b.v("g", "1", "G", BOX);
    b.e("e2", "g", "a", "c", "inside the group", EDGE);
    b.v("c", "g", "C", BOX);
    b.e("e3", "c", "c", "c", "under a node", EDGE);
    b.e("e4", "1", "g", "a", "", EDGE);
    add("x-form", "form-edges-after-everything-in-document-order", b);
    let mut b = B::new();
    b.e("e1", "1", "", "", "", EDGE);
    b.e("e2", "1", "e1", "", "", EDGE);
    add("x-form", "form-only-edges-left-out", b);
    let mut b = B::new();
    b.v("g", "1", "Outer", BOX);
    b.v("a", "g", "A", BOX);
    b.v("h", "g", "Inner", BOX);
    b.v("c", "h", "C", BOX);
    b.v("i", "h", "Innermost", BOX);
    b.v("d", "i", "D", BOX);
    b.v("z", "g", "Z", BOX);
    b.v("y", "1", "Y", BOX);
    add("x-form", "form-indentation-per-level", b);

    // Edges left out.
    let kinds: &[(&str, &str, &str)] = &[
        ("no-source", "", "b"),
        ("no-target", "a", ""),
        ("no-ends", "", ""),
        ("to-an-edge", "a", "ok"),
        ("from-an-edge", "ok", "b"),
        ("to-a-label-shape", "a", "t"),
        ("from-a-label-shape", "t", "b"),
        ("to-a-layer", "a", "1"),
        ("to-the-root", "a", "0"),
        ("to-nothing-in-the-file", "a", "ghost"),
        ("from-nothing-in-the-file", "ghost", "b"),
        ("between-edges", "ok", "ok"),
        ("to-itself", "a", "x"),
    ];
    for (name, source, target) in kinds {
        let mut b = B::new();
        b.v("a", "1", "A", BOX);
        b.v("b", "1", "B", BOX);
        b.e("ok", "1", "a", "b", "", EDGE);
        b.l("t", "ok", "kept");
        b.e("x", "1", source, target, "left out", EDGE);
        b.e("ok2", "1", "b", "a", "", EDGE);
        add("x-left-out", &format!("left-out-{name}"), b);
    }
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("z-last-by-name", "1", "a", "", "", EDGE);
    b.v("g", "1", "G", BOX);
    b.e("m", "g", "", "a", "", EDGE);
    b.v("c", "g", "C", BOX);
    b.e("good", "1", "a", "c", "", EDGE);
    b.e("a-first-by-name", "c", "c", "m", "", EDGE);
    b.e("10", "1", "", "", "", EDGE);
    b.e("9", "1", "ghost", "a", "", EDGE);
    add("x-left-out", "left-out-in-document-order", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("c", "1", "C", BOX);
    b.e("lost", "1", "a", "", "lost", EDGE);
    b.l("t1", "lost", "its label");
    b.l("t2", "lost", "another");
    b.v("d", "1", "D", BOX);
    b.e("kept", "1", "a", "d", "", EDGE);
    add("x-left-out", "left-out-with-label-shapes", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.e("edge with spaces", "1", "a", "", "", EDGE);
    b.e("k\u{e4}nte-\u{7dda}", "1", "", "a", "", EDGE);
    b.e("QmFzZTY0LWxpa2U_-17", "1", "", "", "", EDGE);
    b.e("e#\"<>|&`", "1", "", "", "", EDGE);
    add("x-left-out", "left-out-ids-as-they-are", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("g", "1", "G", BOX);
    b.v("c", "g", "C", BOX);
    b.e("e1", "1", "a", "g", "to a group", EDGE);
    b.e("e2", "1", "g", "c", "group to its own node", EDGE);
    b.e("e3", "1", "g", "g", "group to itself", EDGE);
    b.e("e4", "1", "c", "c", "node to itself", EDGE);
    add("x-left-out", "left-out-none-with-groups-and-loops", b);
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    for k in 0..25 {
        b.e(
            &format!("lost{k}"),
            "1",
            if k % 2 == 0 { "a" } else { "" },
            "",
            "",
            EDGE,
        );
    }
    add("x-left-out", "left-out-twenty-five", b);

    // Edge texts.
    let edge_text = |name: &str, own: &str, shapes: &[&str]| {
        let mut b = B::new();
        b.v("a", "1", "A", BOX);
        b.v("b", "1", "B", BOX);
        b.e("e", "1", "a", "b", own, EDGE);
        for (k, s) in shapes.iter().enumerate() {
            b.l(&format!("t{k}"), "e", s);
        }
        page("x-edge-text", format!("edge-text-{name}"), b.text())
    };
    out.push(edge_text("own-only", "own", &[]));
    out.push(edge_text("none", "", &[]));
    out.push(edge_text("one-label-shape-only", "", &["shape"]));
    out.push(edge_text("own-then-label-shape", "own", &["shape"]));
    out.push(edge_text("own-then-three", "own", &["one", "two", "three"]));
    out.push(edge_text("three-without-own", "", &["one", "two", "three"]));
    out.push(edge_text(
        "empty-ones-are-skipped",
        "own",
        &["", "two", " ", "four"],
    ));
    out.push(edge_text("all-empty", " ", &["", "<br>", "&nbsp;"]));
    out.push(edge_text(
        "lines-in-each",
        "a<br>b",
        &["c<div>d</div>e", "f"],
    ));
    out.push(edge_text(
        "escapes-in-each",
        "x|y",
        &["&quot;q&quot;", "#1 &amp; `2`"],
    ));
    out.push(edge_text("same-text-twice", "same", &["same", "same"]));
    out.push(edge_text("yes-no", "", &["yes", "no"]));
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e("e", "1", "a", "b", "own", EDGE);
    b.v("t0", "e", "plain <b>label</b>", "edgeLabel;align=center;")
        .connectable = false;
    b.l("t1", "e", "html <b>label</b>");
    out.push(page(
        "x-edge-text",
        "edge-text-label-shape-html-by-its-own-style",
        b.text(),
    ));
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e("e1", "1", "a", "b", "first", EDGE);
    b.e("e2", "1", "b", "a", "second", EDGE);
    b.l("t2a", "e2", "of the second");
    b.l("t1a", "e1", "of the first");
    b.v("c", "1", "C", BOX);
    b.l("t2b", "e2", "second again");
    b.l("t1b", "e1", "first again");
    out.push(page(
        "x-edge-text",
        "edge-text-label-shapes-interleaved",
        b.text(),
    ));
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e(
        "e",
        "1",
        "a",
        "b",
        "turned",
        "startArrow=classic;endArrow=none;html=1;",
    );
    b.l("t", "e", "with a label shape");
    out.push(page("x-edge-text", "edge-text-on-a-turned-edge", b.text()));
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e("e", "1", "a", "b", "plain <i>own</i>", "endArrow=classic;");
    b.l("t", "e", "html <i>shape</i>");
    out.push(page(
        "x-edge-text",
        "edge-text-own-plain-shape-html",
        b.text(),
    ));
    out
}

// ---------------------------------------------------------------------------
// Pages mixed from a seed.

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: &str) -> Rng {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Rng(h | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

const MIX_STYLES: &[&str] = &[
    BOX,
    BOX,
    PLAIN,
    "",
    "rounded=1;whiteSpace=wrap;html=1;",
    "rhombus;whiteSpace=wrap;html=1;",
    "ellipse;whiteSpace=wrap;html=1;",
    "ellipse;shape=doubleEllipse;whiteSpace=wrap;html=1;",
    "shape=hexagon;perimeter=hexagonPerimeter2;whiteSpace=wrap;html=1;",
    "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;",
    "shape=datastore;whiteSpace=wrap;",
    "shape=process;whiteSpace=wrap;html=1;",
    "shape=parallelogram;whiteSpace=wrap;html=1;",
    "shape=trapezoid;whiteSpace=wrap;",
    "swimlane;whiteSpace=wrap;html=1;",
    "rounded=1;shape=hexagon;html=1;",
    "shape=cloud;whiteSpace=wrap;html=1;",
];

const MIX_LABELS: &[&str] = &[
    "Start",
    "Stop",
    "Check <b>input</b>",
    "one<br>two",
    "",
    "  spaced   out  ",
    "Tom &amp; Jerry",
    "x|y",
    "say \"hi\"",
    "#1",
    "<div>first</div><div>second</div>",
    "l\u{ed}nea",
    "top\nbottom",
    "`tick`",
    "1 < 2",
    "end",
    "Save",
    "Load file",
    "&lt;T&gt;",
    " ",
];

const MIX_EDGES: &[&str] = &[
    EDGE,
    EDGE,
    "",
    "endArrow=none;html=1;",
    "endArrow=classic;dashed=1;html=1;",
    "endArrow=oval;startArrow=oval;html=1;",
    "startArrow=classic;endArrow=none;html=1;",
    "startArrow=oval;endArrow=none;dashed=1;",
    "startArrow=block;endArrow=block;html=1;strokeWidth=2;",
    "endArrow=cross;dashed=0;",
    "edgeStyle=orthogonalEdgeStyle;endArrow=open;html=1;",
];

fn mixed(seed: usize) -> Page {
    let mut r = Rng::new(&format!("mixed-{seed}"));
    let mut b = B::new();
    let mut layers = vec!["1".to_owned()];
    for k in 0..r.below(3) {
        let id = format!("L{}", k + 2);
        let c = b.layer(&id);
        match r.below(4) {
            0 => c.visible = false,
            1 => c.style = "locked=1;".to_owned(),
            _ => {}
        }
        layers.push(id);
    }
    // Shapes, each under a layer or an earlier shape.
    let count = 2 + r.below(13);
    let mut shapes: Vec<String> = Vec::new();
    let mut has_child = vec![false; count];
    for k in 0..count {
        let id = format!("s{k}");
        let parent = if shapes.is_empty() || r.below(100) < 45 {
            layers[r.below(layers.len())].clone()
        } else {
            let p = r.below(shapes.len());
            has_child[p] = true;
            shapes[p].clone()
        };
        let (label, style) = (r.pick(MIX_LABELS), r.pick(MIX_STYLES));
        let c = b.v(&id, &parent, label, style);
        if r.below(10) == 0 {
            c.visible = false;
        }
        if r.below(10) == 0 {
            c.collapsed = true;
        }
        shapes.push(id);
    }
    // Some of the shapes without children are live blocks.
    for (k, parent) in has_child.iter().enumerate() {
        if !parent && r.below(12) == 0 {
            if let Some(c) = b.cells.iter_mut().find(|c| c.id == format!("s{k}")) {
                c.label = "flowchart LR\n  p --> q\n".to_owned();
                c.props = vec![("mermaid".to_owned(), "block".to_owned())];
            }
        }
    }
    // Edges, put anywhere in the file after the layers and their own parent.
    let edges = r.below(11);
    let labels = r.below(6);
    for k in 0..edges {
        let end = |r: &mut Rng| -> String {
            match r.below(100) {
                0..=74 => shapes[r.below(shapes.len())].clone(),
                75..=82 => String::new(),
                83..=88 => format!("e{}", r.below(edges)),
                89..=93 => "ghost".to_owned(),
                _ => format!("t{}", r.below(labels.max(1))),
            }
        };
        let parent = if r.below(5) == 0 {
            shapes[r.below(shapes.len())].clone()
        } else {
            layers[r.below(layers.len())].clone()
        };
        let (source, target) = (end(&mut r), end(&mut r));
        let mut c = Cell::new(&format!("e{k}"), Some(&parent), Kind::Edge);
        c.label = r.pick(MIX_LABELS).to_owned();
        c.style = r.pick(MIX_EDGES).to_owned();
        c.source = (!source.is_empty()).then_some(source);
        c.target = (!target.is_empty()).then_some(target);
        c.geo = Some(Geo {
            relative: true,
            ..Geo::default()
        });
        let after = b
            .cells
            .iter()
            .position(|x| x.id == parent)
            .unwrap_or(0)
            .max(layers.len());
        let at = after + 1 + r.below(b.cells.len() - after);
        b.cells.insert(at, c);
    }
    // Label shapes, each somewhere after its edge.
    if edges > 0 {
        for k in 0..labels {
            let edge = format!("e{}", r.below(edges));
            let mut c = Cell::new(&format!("t{k}"), Some(&edge), Kind::Shape);
            c.label = r.pick(MIX_LABELS).to_owned();
            c.style = if r.below(3) == 0 {
                "edgeLabel;".to_owned()
            } else {
                LABEL.to_owned()
            };
            c.connectable = false;
            c.geo = Some(Geo {
                relative: true,
                ..Geo::default()
            });
            let after = b.cells.iter().position(|x| x.id == edge).unwrap_or(0);
            let at = after + 1 + r.below(b.cells.len() - after);
            b.cells.insert(at, c);
        }
    }
    page("x-mixed", format!("mixed-{seed:03}"), b.text())
}

pub const MIXED: usize = 120;

/// Every generated page.
pub fn generated() -> Vec<Page> {
    let mut out = rules();
    out.extend(shapes());
    out.extend(links());
    out.extend(texts());
    out.extend((0..MIXED).map(mixed));
    out
}

// ---------------------------------------------------------------------------
// Files for the command's cases.

/// A file of three pages that give three different sources; the second leaves an
/// edge out.
pub fn three_pages() -> String {
    let mut first = B::new();
    first.v("a", "1", "First page", BOX);
    first.v("b", "1", "B", "rhombus;whiteSpace=wrap;html=1;");
    first.e("e", "1", "a", "b", "", EDGE);
    let mut second = B::new();
    second.v("g", "1", "Second page", "swimlane;whiteSpace=wrap;html=1;");
    second.v("a", "g", "A", BOX);
    second.v("b", "g", "B", "ellipse;whiteSpace=wrap;html=1;");
    second.e("e", "1", "a", "b", "over", "endArrow=none;dashed=1;html=1;");
    second.e("loose", "1", "a", "", "", EDGE);
    let mut third = B::new();
    third.v(
        "only",
        "1",
        "Third page",
        "shape=hexagon;whiteSpace=wrap;html=1;",
    );
    let mut pages: Vec<File> = vec![first.file(), second.file(), third.file()];
    for (k, p) in pages.iter_mut().enumerate() {
        p.key = format!("page-{}", k + 1);
        p.name = format!("Page-{}", k + 1);
    }
    cells::write_pages(&pages)
}

pub fn left_out_page() -> String {
    let mut b = B::new();
    b.v("a", "1", "A", BOX);
    b.v("b", "1", "B", BOX);
    b.e("e1", "1", "a", "b", "", EDGE);
    b.e("lost-1", "1", "a", "", "", EDGE);
    b.e("lost-2", "1", "", "b", "", EDGE);
    b.e("e2", "1", "b", "a", "", EDGE);
    b.e("lost-3", "1", "e1", "b", "", EDGE);
    b.e("lost-4", "1", "", "", "", EDGE);
    b.text()
}

/// A bare `<mxGraphModel>`, which is a `.drawio` file of one page (04, "Container").
pub fn bare_model() -> String {
    let mut b = B::new();
    b.v("a", "1", "Bare", BOX);
    b.v("b", "1", "Model", "rounded=1;html=1;");
    b.e("e", "1", "a", "b", "", EDGE);
    let whole = b.text();
    let start = whole.find("<mxGraphModel>").unwrap_or(0);
    let end = whole.find("</diagram>").unwrap_or(whole.len());
    whole[start..end].to_owned()
}

// ---------------------------------------------------------------------------
// Malformed and huge files.

/// Pages whose bytes follow the rules but that "What holds" does not cover (06,
/// "Settled before integration (2026-12-27)": "a text with an icon form (`fa:fa-name`
/// and the like, which the flowchart parser refuses)"): the source is not read back.
pub fn not_read_back() -> Vec<Page> {
    let mut out = Vec::new();
    for (name, label, written) in [
        ("icon-form", "fa:fa-car Car", "fa:fa-car Car"),
        (
            "icon-form-in-html",
            "<b>fa:fa-user</b> &amp; fab:fa-x",
            "fa:fa-user #38; fab:fa-x",
        ),
    ] {
        out.push(page_by_hand(
            "x-escape",
            format!("escape-{name}"),
            text_drawio(label, true),
            text_source(written),
        ));
    }
    out
}

pub struct Odd {
    pub name: String,
    /// Judged with the longer limit and without reading the source back.
    pub huge: bool,
    pub make: Box<dyn Fn() -> Vec<u8> + Send + Sync>,
}

fn odd(name: &str, make: impl Fn() -> Vec<u8> + Send + Sync + 'static) -> Odd {
    Odd {
        name: name.to_owned(),
        huge: false,
        make: Box::new(make),
    }
}

fn huge(name: &str, make: impl Fn() -> Vec<u8> + Send + Sync + 'static) -> Odd {
    Odd {
        name: name.to_owned(),
        huge: true,
        make: Box::new(make),
    }
}

fn wrap(cells: &str) -> Vec<u8> {
    format!("<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>").into_bytes()
}

fn sample() -> String {
    mixed(7).drawio
}

pub fn odd_files() -> Vec<Odd> {
    let mut out: Vec<Odd> = Vec::new();
    let fixed: &[(&str, &str)] = &[
        ("empty-file", ""),
        ("only-spaces", "  \n\t\n"),
        ("one-angle", "<"),
        ("open-mxfile", "<mxfile>"),
        ("mxfile-without-pages", "<mxfile/>"),
        ("empty-diagram", "<mxfile><diagram id=\"a\" name=\"A\"/></mxfile>"),
        ("diagram-of-text", "<mxfile><diagram id=\"a\" name=\"A\">this is not base64 !!</diagram></mxfile>"),
        ("diagram-of-base64-not-deflate", "<mxfile><diagram id=\"a\" name=\"A\">aGVsbG8gd29ybGQgaGVsbG8gd29ybGQ=</diagram></mxfile>"),
        ("model-without-root", "<mxfile><diagram id=\"a\" name=\"A\"><mxGraphModel/></diagram></mxfile>"),
        ("empty-root", "<mxfile><diagram id=\"a\" name=\"A\"><mxGraphModel><root/></mxGraphModel></diagram></mxfile>"),
        ("root-cell-only", "<mxfile><diagram id=\"a\" name=\"A\"><mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel></diagram></mxfile>"),
        ("another-document", "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>"),
        ("a-web-page", "<!doctype html><html><body><p>hello</body></html>"),
        ("json", "{\"cells\": []}"),
        ("two-roots-of-xml", "<mxfile/><mxfile/>"),
        ("entities-expanding", "<?xml version=\"1.0\"?><!DOCTYPE mxfile [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\"><!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;\">]><mxfile><diagram id=\"a\" name=\"A\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"2\" value=\"&e;\" vertex=\"1\" parent=\"1\"/></root></mxGraphModel></diagram></mxfile>"),
    ];
    for (name, text) in fixed {
        out.push(odd(name, move || text.as_bytes().to_vec()));
    }
    let cells: &[(&str, &str)] = &[
        ("duplicate-ids", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"a\" value=\"B\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\"/>"),
        ("cells-without-ids", "<mxCell value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell value=\"B\" vertex=\"1\" parent=\"1\"/><mxCell edge=\"1\" parent=\"1\"/>"),
        ("own-parent", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"a\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"1\"/>"),
        ("parents-in-a-ring-of-two", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"b\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"a\"/><mxCell id=\"c\" value=\"C\" vertex=\"1\" parent=\"1\"/>"),
        ("parents-in-a-ring-of-three", "<mxCell id=\"a\" vertex=\"1\" parent=\"c\"/><mxCell id=\"b\" vertex=\"1\" parent=\"a\"/><mxCell id=\"c\" vertex=\"1\" parent=\"b\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"/>"),
        ("parent-not-in-the-file", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"nowhere\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"/>"),
        ("shape-without-parent", "<mxCell id=\"a\" value=\"A\" vertex=\"1\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"a\"/>"),
        ("shape-as-a-layer", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"0\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"a\"/><mxCell id=\"e\" edge=\"1\" parent=\"0\" source=\"a\" target=\"b\"/>"),
        ("edge-as-a-layer", "<mxCell id=\"x\" edge=\"1\" parent=\"0\"/><mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"x\"/>"),
        ("child-before-its-parent", "<mxCell id=\"c\" value=\"C\" vertex=\"1\" parent=\"g\"/><mxCell id=\"g\" value=\"G\" vertex=\"1\" parent=\"1\"/>"),
        ("layer-after-its-shapes", "<mxCell id=\"c\" value=\"C\" vertex=\"1\" parent=\"L\"/><mxCell id=\"L\" parent=\"0\"/>"),
        ("edge-from-itself", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"e\" target=\"a\"/>"),
        ("edge-from-its-own-label-shape", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"t\" target=\"a\"/><mxCell id=\"t\" value=\"T\" vertex=\"1\" parent=\"e\"/>"),
        ("edge-under-an-edge", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/><mxCell id=\"f\" edge=\"1\" parent=\"e\" source=\"a\" target=\"a\"/>"),
        ("vertex-and-edge-at-once", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/>"),
        ("neither-vertex-nor-edge", "<mxCell id=\"a\" value=\"A\" parent=\"1\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"a\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"/>"),
        ("shape-under-a-label-shape", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/><mxCell id=\"t\" value=\"T\" vertex=\"1\" parent=\"e\"/><mxCell id=\"u\" value=\"U\" vertex=\"1\" parent=\"t\"/><mxCell id=\"f\" edge=\"1\" parent=\"1\" source=\"u\" target=\"a\"/>"),
        ("live-block-with-shape-children", "<object label=\"flowchart TD&#10; a --> b\" mermaid=\"block\" id=\"blk\"><mxCell style=\"fillColor=none;\" vertex=\"1\" parent=\"1\"/></object><mxCell id=\"k\" value=\"K\" vertex=\"1\" parent=\"blk\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"k\" target=\"blk\"/>"),
        ("live-block-under-an-edge", "<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/><object label=\"flowchart TD&#10; a --> b\" mermaid=\"block\" id=\"blk\"><mxCell vertex=\"1\" parent=\"e\"/></object>"),
        ("block-in-a-block-file-form", "<object label=\"\" mermaid=\"block\" mermaid-source=\"flowchart TD&#10; a\" id=\"b1\"><mxCell vertex=\"1\" parent=\"1\"/></object><object label=\"\" mermaid=\"block\" mermaid-source=\"flowchart TD&#10; b\" id=\"b2\"><mxCell vertex=\"1\" parent=\"b1\"/></object><object label=\"x\" mermaid=\"node:a\" id=\"n\"><mxCell vertex=\"1\" parent=\"b2\"/></object>"),
        ("source-without-a-block", "<object label=\"L\" mermaid-source=\"flowchart TD&#10; a\" id=\"b1\"><mxCell vertex=\"1\" parent=\"1\"/></object>"),
        ("object-without-a-cell", "<object label=\"L\" id=\"o\"/><mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"o\" target=\"a\"/>"),
        ("second-root-cell", "<mxCell id=\"r2\"/><mxCell id=\"l2\" parent=\"r2\"/><mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"l2\"/><mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"1\"/>"),
        ("unknown-elements", "<foo bar=\"1\"/><mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"><bar/><mxGeometry as=\"geometry\"><baz/></mxGeometry></mxCell><!-- a comment --><?pi here?>"),
        ("html-never-closed", "<mxCell id=\"a\" value=\"&lt;b\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/><mxCell id=\"b\" value=\"&lt;&lt;&lt;&gt;&gt;&gt;\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/><mxCell id=\"c\" value=\"&lt;style&gt;never closed\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/><mxCell id=\"d\" value=\"&lt;div&gt;&lt;p&gt;open\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" value=\"a &lt; b &gt; c\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/>"),
        ("references-out-of-range", "<mxCell id=\"a\" value=\"&amp;#xFFFFFFFF; &amp;#99999999999; &amp;#xD800; &amp;#0; &amp;; &amp;#; &amp;#x; &amp;amp &amp;bogus;\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/>"),
        ("upper-case-tags", "<mxCell id=\"a\" value=\"A&lt;BR&gt;B&lt;DIV&gt;C&lt;/DIV&gt;&lt;STYLE&gt;x&lt;/STYLE&gt;\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/>"),
        ("odd-styles", "<mxCell id=\"a\" value=\"A\" style=\";;;;\" vertex=\"1\" parent=\"1\"/><mxCell id=\"b\" value=\"B\" style=\"=;==;=x;shape=;rounded=;html=\" vertex=\"1\" parent=\"1\"/><mxCell id=\"c\" value=\"C\" style=\"shape=hexagon;shape=process;SHAPE=Rhombus; ellipse ;rounded = 1\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" style=\"endArrow=;startArrow=;dashed=;dashed=1;dashed=0\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"/>"),
        ("odd-spaces", "<mxCell id=\"a\" value=\"a&#xa0;b&#x2003;c&#x200b;d&#x85;e&#x2028;f\" vertex=\"1\" parent=\"1\"/>"),
        ("texts-that-are-syntax", "<mxCell id=\"b\" value=\"%% not a comment\" vertex=\"1\" parent=\"1\"/><mxCell id=\"c\" value=\"@{ shape: rect }\" vertex=\"1\" parent=\"1\"/><mxCell id=\"d\" value=\"click a href\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" value=\"---&#10;title: x&#10;---\" vertex=\"1\" parent=\"1\"/>"),
    ];
    for (name, body) in cells {
        out.push(odd(name, move || wrap(body)));
    }
    out.push(odd("label-of-nested-divs", || {
        let label = format!(
            "{}x{}",
            "&lt;div&gt;".repeat(5000),
            "&lt;/div&gt;".repeat(5000)
        );
        wrap(&format!(
            "<mxCell id=\"a\" value=\"{label}\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/>"
        ))
    }));
    out.push(odd("not-utf-8-in-a-label", || {
        let mut bytes = wrap("<mxCell id=\"a\" value=\"AXB\" vertex=\"1\" parent=\"1\"/>");
        if let Some(at) = bytes.iter().position(|&b| b == b'X') {
            bytes[at] = 0xff;
        }
        bytes
    }));
    out.push(odd("nul-in-a-label", || {
        let mut bytes = wrap("<mxCell id=\"a\" value=\"AXB\" vertex=\"1\" parent=\"1\"/>");
        if let Some(at) = bytes.iter().position(|&b| b == b'X') {
            bytes[at] = 0;
        }
        bytes
    }));
    out.push(odd("utf-16", || {
        let mut bytes = vec![0xff, 0xfe];
        for unit in sample().encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        bytes
    }));
    out.push(odd("byte-order-mark", || {
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(sample().into_bytes());
        bytes
    }));
    for k in 1..=12 {
        out.push(odd(&format!("cut-at-{k}-of-13"), move || {
            let whole = sample().into_bytes();
            whole[..whole.len() * k / 13].to_vec()
        }));
    }
    for k in 0..24 {
        out.push(odd(&format!("mutated-{k:02}"), move || {
            let mut r = Rng::new(&format!("mutated-{k}"));
            let mut bytes = mixed(20 + k).drawio.into_bytes();
            for _ in 0..1 + r.below(4) {
                let at = r.below(bytes.len());
                match r.below(4) {
                    0 => bytes[at] = b"<>\"&=/ ;"[r.below(8)],
                    1 => {
                        bytes.remove(at);
                    }
                    2 => {
                        let b = bytes[r.below(bytes.len())];
                        bytes.insert(at, b);
                    }
                    _ => {
                        let end = (at + 1 + r.below(40)).min(bytes.len());
                        let piece: Vec<u8> = bytes[at..end].to_vec();
                        let to = r.below(bytes.len());
                        for (i, b) in piece.into_iter().enumerate() {
                            bytes.insert(to + i, b);
                        }
                    }
                }
            }
            bytes
        }));
    }
    out.push(odd("a-thousand-empty-pages", || {
        let mut s = String::from("<mxfile>");
        for k in 0..1000 {
            s.push_str(&format!("<diagram id=\"p{k}\" name=\"P{k}\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram>"));
        }
        s.push_str("</mxfile>");
        s.into_bytes()
    }));
    out.push(odd("nesting-90-deep", || chain(90).into_bytes()));
    out.push(huge("nesting-300-deep", || chain(300).into_bytes()));

    // Huge pages.
    out.push(huge("twenty-thousand-nodes-and-edges", || {
        let mut s = String::new();
        for k in 0..20_000 {
            s.push_str(&format!("<mxCell id=\"n{k}\" value=\"Node {k}\" style=\"rounded=1;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>", k % 100 * 140, k / 100 * 80));
        }
        for k in 0..20_000 {
            s.push_str(&format!("<mxCell id=\"e{k}\" style=\"endArrow=classic;html=1;\" edge=\"1\" parent=\"1\" source=\"n{k}\" target=\"n{}\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>", (k * 7919 + 1) % 20_000));
        }
        wrap(&s)
    }));
    out.push(huge("thirty-thousand-edges-left-out", || {
        let mut s = String::from("<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/>");
        for k in 0..30_000 {
            s.push_str(&format!(
                "<mxCell id=\"e{k}\" edge=\"1\" parent=\"1\" source=\"a\"/>"
            ));
        }
        wrap(&s)
    }));
    out.push(huge("a-label-of-two-megabytes", || {
        let label = "&lt;b&gt;word&lt;/b&gt; &amp;amp; &lt;br&gt;".repeat(50_000);
        wrap(&format!(
            "<mxCell id=\"a\" value=\"{label}\" style=\"html=1;\" vertex=\"1\" parent=\"1\"/>"
        ))
    }));
    out.push(huge("nesting-3000-deep", || chain(3000).into_bytes()));
    out.push(huge("a-group-of-thirty-thousand", || {
        let mut s = String::from("<mxCell id=\"g\" value=\"G\" vertex=\"1\" parent=\"1\"/>");
        for k in 0..30_000 {
            s.push_str(&format!(
                "<mxCell id=\"c{k}\" value=\"C\" vertex=\"1\" parent=\"g\"/>"
            ));
        }
        wrap(&s)
    }));
    out.push(huge("thirty-thousand-label-shapes", || {
        let mut s = String::from("<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"/><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"a\" target=\"a\"/>");
        for k in 0..30_000 {
            s.push_str(&format!("<mxCell id=\"t{k}\" value=\"t{k}\" vertex=\"1\" parent=\"e\"/>"));
        }
        wrap(&s)
    }));
    out.push(huge("two-megabytes-of-noise", || {
        let mut r = Rng::new("noise");
        (0..2_000_000).map(|_| (r.next() >> 24) as u8).collect()
    }));
    out.push(huge("three-megabytes-of-other-xml", || {
        let mut s = String::from("<catalogue>");
        for k in 0..60_000 {
            s.push_str(&format!("<item id=\"{k}\"><name>thing {k}</name></item>"));
        }
        s.push_str("</catalogue>");
        s.into_bytes()
    }));
    out.push(huge("two-hundred-pages-of-a-hundred", || {
        let mut s = String::from("<mxfile>");
        for p in 0..200 {
            s.push_str(&format!("<diagram id=\"p{p}\" name=\"P{p}\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>"));
            for k in 0..100 {
                s.push_str(&format!("<mxCell id=\"n{k}\" value=\"N{k}\" vertex=\"1\" parent=\"1\"/>"));
            }
            s.push_str("</root></mxGraphModel></diagram>");
        }
        s.push_str("</mxfile>");
        s.into_bytes()
    }));
    out
}
