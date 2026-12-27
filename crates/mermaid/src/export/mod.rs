//! Native shapes to a Mermaid flowchart source (docs/specs/06-mermaid.md, "Contract
//! (M5, fourth round): export of native shapes"): nodes, edges, texts and containment
//! only; positions, sizes and styling are dropped.

mod text;

use diagrove_model::{Element, ElementKind, Page};
use diagrove_style::Style;

use crate::live;

/// A page as a Mermaid source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The flowchart source: UTF-8, `\n` line ends, the last line ended too.
    pub source: String,
    /// The IDs (as in the document) of the edges left out, in document order.
    pub left_out: Vec<String>,
}

/// The first line of every exported source.
pub const HEADER: &str = "flowchart TB";

/// What an element is for the export ("What is exported").
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// The root, a layer, an edge, a label shape, or a shape below a label shape or
    /// a live block: nothing an edge can end at.
    Other,
    /// A shape with a shape among its children, with its number (`g1` is 1).
    Group(usize),
    /// Any other exported shape, a live block always, with its number (`n1` is 1).
    Node(usize),
}

impl Class {
    fn id(self) -> Option<String> {
        match self {
            Class::Other => None,
            Class::Group(n) => Some(format!("g{n}")),
            Class::Node(n) => Some(format!("n{n}")),
        }
    }
}

/// The mark at one end of a link.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Arrow,
    Circle,
    Cross,
}

fn mark(value: Option<&str>, absent: Mark) -> Mark {
    match value {
        None => absent,
        Some("none") => Mark::None,
        Some("oval" | "circle" | "ovalThin" | "circleThin") => Mark::Circle,
        Some("cross") => Mark::Cross,
        Some(_) => Mark::Arrow,
    }
}

/// The link of an edge with this style, and whether the edge is written from its
/// target to its source ("Links").
fn link(style: &Style) -> (String, bool) {
    let mut start = mark(style.get("startArrow"), Mark::None);
    let mut end = mark(style.get("endArrow"), Mark::Arrow);
    let turned = start != Mark::None && end == Mark::None;
    if turned {
        end = start;
        start = Mark::None;
    }
    // Upstream reads a start mark only when it is of the end's kind: one of another
    // kind is not written.
    if start != end {
        start = Mark::None;
    }
    let mut out = String::with_capacity(5);
    out.push_str(match start {
        Mark::None => "",
        Mark::Arrow => "<",
        Mark::Circle => "o",
        Mark::Cross => "x",
    });
    let dotted = style.flag("dashed", false);
    out.push_str(match (dotted, end) {
        (false, Mark::None) => "---",
        (true, Mark::None) => "-.-",
        (false, _) => "--",
        (true, _) => "-.-",
    });
    out.push_str(match end {
        Mark::None => "",
        Mark::Arrow => ">",
        Mark::Circle => "o",
        Mark::Cross => "x",
    });
    (out, turned)
}

/// The brackets of a node with this style: the first row of the table that matches.
fn brackets(style: &Style) -> (&'static str, &'static str) {
    let shape = style.get("shape");
    let named = |name: &str| shape == Some(name);
    if style.has_token("rhombus") || named("rhombus") {
        ("{", "}")
    } else if named("doubleEllipse") {
        ("(((", ")))")
    } else if style.has_token("ellipse") || named("ellipse") {
        ("((", "))")
    } else if named("hexagon") {
        ("{{", "}}")
    } else if named("cylinder") || named("cylinder3") || named("datastore") {
        ("[(", ")]")
    } else if named("process") {
        ("[[", "]]")
    } else if named("parallelogram") {
        ("[/", "/]")
    } else if named("trapezoid") {
        ("[/", "\\]")
    } else if style.flag("rounded", false) {
        ("(", ")")
    } else {
        ("[", "]")
    }
}

/// The cleaned text of an element's label; a live block has none.
fn text_of(element: &Element) -> String {
    if live::is_block(element) {
        return String::new();
    }
    text::text(&element.label, element.style.flag("html", false))
}

/// `page` as a flowchart source. Depends only on the page.
pub fn flowchart(page: &Page) -> Exported {
    let elements = page.elements();
    let count = elements.len();
    let parent: Vec<Option<usize>> = elements
        .iter()
        .map(|e| e.parent.as_deref().and_then(|p| page.position(p)))
        .collect();
    let is_shape = |i: usize| elements[i].kind == ElementKind::Shape;
    let is_edge = |i: usize| elements[i].kind == ElementKind::Edge;

    // Who is what, numbered in document order. Nothing below a label shape or a live
    // block is exported.
    let is_label = |i: usize| is_shape(i) && parent[i].is_some_and(is_edge);
    let closes = |i: usize| is_label(i) || live::is_block(&elements[i]);
    let below = below(&parent, closes);
    let mut holds_shape = vec![false; count];
    for (i, &p) in parent.iter().enumerate() {
        if let (true, Some(p)) = (is_shape(i), p) {
            holds_shape[p] = true;
        }
    }
    let mut class = vec![Class::Other; count];
    let (mut groups, mut nodes) = (0, 0);
    for i in 0..count {
        if !is_shape(i) || is_label(i) || below[i] {
            continue;
        }
        class[i] = if holds_shape[i] && !live::is_block(&elements[i]) {
            groups += 1;
            Class::Group(groups)
        } else {
            nodes += 1;
            Class::Node(nodes)
        };
    }
    let listed = |i: usize| class[i] != Class::Other;
    let is_group = |i: usize| matches!(class[i], Class::Group(_));

    // The nodes and groups under each element, and the label shapes of each edge.
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut labels: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, &p) in parent.iter().enumerate() {
        match p {
            Some(p) if listed(i) => members[p].push(i),
            Some(p) if is_label(i) => labels[p].push(i),
            _ => {}
        }
    }

    // The top level: the children of each layer, layers in document order. A shape
    // that is under neither a layer nor a group (a page that is no tree under its
    // layers) follows, so that every node and group has its line.
    let root = page.root.as_deref().and_then(|r| page.position(r));
    let mut top: Vec<usize> = Vec::new();
    let mut in_layer = vec![false; count];
    for (layer, e) in elements.iter().enumerate() {
        if e.kind == ElementKind::Structural && root.is_some() && parent[layer] == root {
            for &m in &members[layer] {
                in_layer[m] = true;
                top.push(m);
            }
        }
    }
    top.extend((0..count).filter(|&i| {
        listed(i) && !in_layer[i] && !parent[i].is_some_and(|p| is_group(p) && p != i)
    }));

    let mut source = String::from(HEADER);
    source.push('\n');
    let mut written = vec![false; count];
    // `Some(i)` opens element `i` at a depth; `None` closes a group there.
    let mut stack: Vec<(Option<usize>, usize)> = Vec::new();
    let mut write = |first: usize, source: &mut String, written: &mut Vec<bool>| {
        stack.push((Some(first), 1));
        while let Some((step, depth)) = stack.pop() {
            let indent = depth * 2;
            let Some(i) = step else {
                push_line(source, indent, "end");
                continue;
            };
            if written[i] {
                continue;
            }
            written[i] = true;
            let Some(id) = class[i].id() else {
                continue;
            };
            let mut shown = text_of(&elements[i]);
            if shown.is_empty() {
                shown.clone_from(&id);
            }
            let shown = text::quoted(&shown);
            if is_group(i) {
                push_line(source, indent, &format!("subgraph {id} [{shown}]"));
                stack.push((None, depth));
                stack.extend(members[i].iter().rev().map(|&m| (Some(m), depth + 1)));
            } else {
                let (open, close) = brackets(&elements[i].style);
                push_line(source, indent, &format!("{id}{open}{shown}{close}"));
            }
        }
    };
    for i in top {
        write(i, &mut source, &mut written);
    }
    // Groups that hold each other (a page that is no tree) are reached from no top.
    for i in 0..count {
        if listed(i) && !written[i] {
            write(i, &mut source, &mut written);
        }
    }

    let mut left_out = Vec::new();
    for (i, e) in elements.iter().enumerate() {
        if e.kind != ElementKind::Edge {
            continue;
        }
        let end = |id: &Option<String>| {
            id.as_deref()
                .and_then(|id| page.position(id))
                .and_then(|at| class[at].id())
        };
        let (Some(from), Some(to)) = (end(&e.source), end(&e.target)) else {
            left_out.push(e.id.clone());
            continue;
        };
        let mut label = text_of(e);
        for &l in &labels[i] {
            let more = text_of(&elements[l]);
            if !more.is_empty() {
                if !label.is_empty() {
                    label.push('\n');
                }
                label.push_str(&more);
            }
        }
        let (link, turned) = link(&e.style);
        let (from, to) = if turned { (to, from) } else { (from, to) };
        let line = if label.is_empty() {
            format!("{from} {link} {to}")
        } else {
            format!("{from} {link}|{}| {to}", text::quoted(&label))
        };
        push_line(&mut source, 2, &line);
    }

    Exported { source, left_out }
}

/// For each element, whether one of its ancestors is closed (`closes`): what stands
/// below a closed element is not exported. `parent` holds positions; a page whose
/// parents run in a circle is walked once.
fn below(parent: &[Option<usize>], closes: impl Fn(usize) -> bool) -> Vec<bool> {
    const UNKNOWN: u8 = 0;
    const WALKING: u8 = 1;
    const NO: u8 = 2;
    const YES: u8 = 3;
    let mut state = vec![UNKNOWN; parent.len()];
    let mut path = Vec::new();
    for start in 0..parent.len() {
        if state[start] != UNKNOWN {
            continue;
        }
        path.clear();
        path.push(start);
        state[start] = WALKING;
        let found = loop {
            let at = path[path.len() - 1];
            match parent[at] {
                None => break NO,
                Some(p) if closes(p) => break YES,
                Some(p) if state[p] == UNKNOWN => {
                    state[p] = WALKING;
                    path.push(p);
                }
                // A circle with nothing closed in it.
                Some(p) if state[p] == WALKING => break NO,
                Some(p) => break state[p],
            }
        };
        for &i in &path {
            state[i] = found;
        }
    }
    state.into_iter().map(|s| s == YES).collect()
}

fn push_line(source: &mut String, indent: usize, line: &str) {
    source.push_str(&" ".repeat(indent));
    source.push_str(line);
    source.push('\n');
}
