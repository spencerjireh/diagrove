//! A reference implementation of `diagrove to-mermaid` (06, "Contract (M5, fourth
//! round): export of native shapes"), inside the judge and for the judge only. It was
//! written from that section; it shares no code with the product's export. The judge
//! computes the source it expects with it (without a fault), and the seeded faults
//! each bend one of its rules.
//!
//! It reads the file with the judge's own reader (`cells.rs`), so plain pages only.

use super::fault::Faulty;
use crate::cells::{self, Cell, File, Kind};
use crate::structure::{Direction, Edge, End, Flowchart, Line, Node, Shape, Subgraph};
use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::path::Path;

pub const HEADER: &str = "flowchart TB";

/// What the export of a page gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    pub source: String,
    /// The IDs in the file of the edges left out, in document order.
    pub left_out: Vec<String>,
    /// What "What holds" says `diagrove mermaid --structure` reads from the source.
    pub structure: Flowchart,
}

// ---------------------------------------------------------------------------
// Text.

const BLOCKS: &[&str] = &["div", "p", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6"];

/// "every `<br>` ... is a line break; the end of a `div`, `p`, `li`, `tr` or `h1` to
/// `h6` element is a line break; all other tags are removed, with the content of
/// `style` and `script` elements".
fn without_tags(label: &str, fault: Faulty) -> String {
    let mut out = String::with_capacity(label.len());
    let mut rest = label;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(close) = after.find('>') else {
            // A `<` that starts no tag: not judged; kept.
            out.push('<');
            rest = after;
            continue;
        };
        let tag = &after[..close];
        rest = &after[close + 1..];
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let name: String = body
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if name == "br" {
            if fault.on("x-br-plain-only") && body != "br" {
                continue;
            }
            out.push(if fault.on("x-br-space") { ' ' } else { '\n' });
        } else if BLOCKS.contains(&name.as_str()) {
            let breaks = if fault.on("x-block-no-break") {
                false
            } else if fault.on("x-div-p-only") {
                closing && (name == "div" || name == "p")
            } else if fault.on("x-block-start-break") {
                true
            } else {
                closing
            };
            if breaks {
                out.push('\n');
            }
        } else if (name == "style" || name == "script") && !closing && !tag.ends_with('/') {
            let kept = (fault.on("x-style-content-kept") && name == "style")
                || (fault.on("x-script-content-kept") && name == "script");
            if !kept {
                let end = format!("</{name}");
                match rest.to_ascii_lowercase().find(&end) {
                    Some(e) => {
                        let tail = &rest[e..];
                        rest = match tail.find('>') {
                            Some(g) => &tail[g + 1..],
                            None => "",
                        };
                    }
                    None => rest = "",
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// "then the references `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&nbsp;` (a
/// space) and the numeric forms `&#NN;` and `&#xHH;` are decoded".
fn decoded(text: &str, fault: Faulty) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let found = after.find(';').filter(|&e| e <= 10).and_then(|e| {
            let name = &after[..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" if !fault.on("x-apos-kept") => Some('\''),
                "nbsp" => Some(if fault.on("x-nbsp-kept") {
                    '\u{a0}'
                } else {
                    ' '
                }),
                _ => {
                    if let Some(hex) = name.strip_prefix("#x") {
                        if fault.on("x-hex-kept")
                            || hex.is_empty()
                            || !hex.chars().all(|c| c.is_ascii_hexdigit())
                        {
                            None
                        } else {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                        }
                    } else if let Some(dec) = name.strip_prefix('#') {
                        if dec.is_empty() || !dec.chars().all(|c| c.is_ascii_digit()) {
                            None
                        } else {
                            dec.parse::<u32>().ok().and_then(char::from_u32)
                        }
                    } else {
                        None
                    }
                }
            };
            c.map(|c| (c, e))
        });
        match found {
            Some((c, e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// "Control characters other than the line break are removed (a tab is a space). Each
/// line loses the spaces at its ends, runs of spaces inside it become one space, and
/// empty lines are dropped."
pub fn tidy(text: &str, fault: Faulty) -> String {
    let mut clean = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' if fault.on("x-newline-space") => clean.push(' '),
            '\n' => clean.push('\n'),
            '\r' if fault.on("x-cr-break") => clean.push('\n'),
            '\t' if fault.on("x-tab-removed") => {}
            '\t' => clean.push(' '),
            c if c.is_control() => {
                if fault.on("x-control-kept") && c != '\r' {
                    clean.push(c);
                }
            }
            c => clean.push(c),
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for line in clean.split('\n') {
        let line = if fault.on("x-no-trim") {
            line
        } else {
            line.trim_matches(' ')
        };
        let mut one = String::with_capacity(line.len());
        let mut space = false;
        for c in line.chars() {
            if c == ' ' && space && !fault.on("x-no-collapse") {
                continue;
            }
            space = c == ' ';
            one.push(c);
        }
        if one.trim_matches(' ').is_empty() && !(fault.on("x-empty-lines-kept") && one.is_empty()) {
            continue;
        }
        lines.push(one);
    }
    if fault.on("x-empty-lines-kept") {
        // Only empty lines between others show; a text of nothing else stays empty.
        while lines.first().is_some_and(String::is_empty) {
            lines.remove(0);
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
    }
    lines.join("\n")
}

/// The text of a label (06, "Text").
pub fn text(label: &str, style: &str, fault: Faulty) -> String {
    let html = cells::style_value(style, "html").as_deref() == Some("1");
    let html = (html || fault.on("x-html-always")) && !fault.on("x-html-never");
    if !html {
        return tidy(label, fault);
    }
    let read = if fault.on("x-refs-kept") {
        without_tags(label, fault)
    } else if fault.on("x-refs-first") {
        without_tags(&decoded(label, fault), fault)
    } else if fault.on("x-refs-twice") {
        decoded(&decoded(&without_tags(label, fault), fault), fault)
    } else {
        decoded(&without_tags(label, fault), fault)
    };
    tidy(&read, fault)
}

/// "A text is written between double quotes, with `#` as `#35;` ... and a line break
/// as `<br/>`. Nothing else is changed."
pub fn quoted(text: &str, fault: Faulty) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '#' if !fault.on("x-esc-hash") => out.push_str("#35;"),
            '"' if fault.on("x-esc-quote-named") => out.push_str("#quot;"),
            '"' if !fault.on("x-esc-quote") => out.push_str("#34;"),
            '<' if !fault.on("x-esc-lt") => out.push_str("#60;"),
            '>' if !fault.on("x-esc-gt") => out.push_str("#62;"),
            '|' if !fault.on("x-esc-pipe") => out.push_str("#124;"),
            '&' if fault.on("x-esc-amp-html") => out.push_str("&amp;"),
            '&' if !fault.on("x-esc-amp") => out.push_str("#38;"),
            '`' if !fault.on("x-esc-backtick") => out.push_str("#96;"),
            '\n' if fault.on("x-esc-break-plain") => out.push_str("<br>"),
            '\n' => out.push_str("<br/>"),
            ';' if fault.on("x-esc-more") => out.push_str("#59;"),
            c => out.push(c),
        }
    }
    out.push('"');
    if fault.on("x-esc-hash-last") {
        // The hash is escaped after the others, so it escapes their codes too.
        let inner = out[1..out.len() - 1].replace('#', "#35;");
        return format!("\"{inner}\"");
    }
    out
}

// ---------------------------------------------------------------------------
// Shapes and links.

/// "Node shape, by the element's style, the first rule that matches".
pub fn shape(style: &str, fault: Faulty) -> Shape {
    let entries = cells::style_entries(style);
    let token = |t: &str| {
        !fault.on("x-shape-no-token") && entries.iter().any(|(k, v)| k == t && v.is_none())
    };
    let named = cells::style_value(style, "shape");
    let is = |names: &[&str]| named.as_deref().is_some_and(|n| names.contains(&n));
    let key = |names: &[&str]| !fault.on("x-shape-token-only") && is(names);
    let rounded = match cells::style_value(style, "rounded").as_deref() {
        Some("1") => true,
        Some(_) => fault.on("x-shape-rounded-any"),
        None => false,
    };
    if fault.on("x-shape-round-first") && rounded {
        return Shape::Round;
    }
    if fault.on("x-shape-circle-first") && (token("ellipse") || key(&["ellipse"])) {
        return Shape::Circle;
    }
    if token("rhombus") || key(&["rhombus"]) {
        Shape::Diamond
    } else if is(&["doubleEllipse"]) {
        Shape::DoubleCircle
    } else if token("ellipse") || key(&["ellipse"]) {
        Shape::Circle
    } else if is(&["hexagon"]) && !fault.on("x-shape-no-hexagon") {
        Shape::Hexagon
    } else if is(&["cylinder3"])
        || (is(&["cylinder"]) && !fault.on("x-shape-cylinder3-only"))
        || (is(&["datastore"])
            && !fault.on("x-shape-cylinder3-only")
            && !fault.on("x-shape-no-datastore"))
    {
        Shape::Cylinder
    } else if is(&["process"]) && !fault.on("x-shape-no-process") {
        Shape::Subroutine
    } else if is(&["parallelogram"]) {
        if fault.on("x-shape-leans-swapped") {
            Shape::Trapezoid
        } else {
            Shape::LeanRight
        }
    } else if is(&["trapezoid"]) {
        if fault.on("x-shape-leans-swapped") {
            Shape::LeanRight
        } else {
            Shape::Trapezoid
        }
    } else if rounded {
        if fault.on("x-shape-stadium") {
            Shape::Stadium
        } else {
            Shape::Round
        }
    } else {
        Shape::Rect
    }
}

/// A node's line without its indentation: the ID, then the text in the brackets of
/// the shape.
fn node_line(id: &str, shape: Shape, text: &str) -> String {
    let (open, close) = match shape {
        Shape::Diamond => ("{", "}"),
        Shape::DoubleCircle => ("(((", ")))"),
        Shape::Circle => ("((", "))"),
        Shape::Hexagon => ("{{", "}}"),
        Shape::Cylinder => ("[(", ")]"),
        Shape::Subroutine => ("[[", "]]"),
        Shape::LeanRight => ("[/", "/]"),
        Shape::Trapezoid => ("[/", "\\]"),
        Shape::Round => ("(", ")"),
        Shape::Stadium => ("([", "])"),
        _ => ("[", "]"),
    };
    format!("{id}{open}{text}{close}")
}

fn mark(value: Option<&str>, absent: End, fault: Faulty) -> End {
    match value {
        None => absent,
        Some("none") if fault.on("x-link-none-arrow") => End::Arrow,
        Some("none") => End::None,
        Some("oval" | "circle") if fault.on("x-link-oval-arrow") => End::Arrow,
        Some("oval" | "circle") => End::Circle,
        Some("ovalThin" | "circleThin") if fault.on("x-link-thin-arrow") => End::Arrow,
        Some("ovalThin" | "circleThin") => End::Circle,
        Some("cross") if fault.on("x-link-cross-arrow") => End::Arrow,
        Some("cross") => End::Cross,
        Some(_) => End::Arrow,
    }
}

fn link(line: Line, start: End, end: End, fault: Faulty) -> String {
    let head = match start {
        End::None => "",
        End::Arrow => "<",
        End::Circle => "o",
        End::Cross => "x",
    };
    let tail = match end {
        End::None => "",
        End::Arrow => ">",
        End::Circle => "o",
        End::Cross => "x",
    };
    match line {
        Line::Thick => format!("{head}=={}", if tail.is_empty() { "=" } else { tail }),
        Line::Dotted if fault.on("x-link-dotted-long") => format!("{head}-..-{tail}"),
        Line::Dotted => format!("{head}-.-{tail}"),
        _ => format!("{head}--{}", if tail.is_empty() { "-" } else { tail }),
    }
}

// ---------------------------------------------------------------------------
// The page.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Label,
    Group,
    Node,
    Edge,
    Other,
}

enum Step {
    Enter(usize, usize),
    End(usize),
}

/// The page as a flowchart source. The page is the document's (a live block's file
/// form already read: `stub::live::collapse`).
pub fn flowchart(file: &File, fault: Faulty) -> Exported {
    let cells: &[Cell] = &file.cells;
    let count = cells.len();
    let mut index: HashMap<&str, usize> = HashMap::with_capacity(count);
    for (i, c) in cells.iter().enumerate() {
        index.entry(c.id.as_str()).or_insert(i);
    }
    let at = |id: &Option<String>| id.as_deref().and_then(|p| index.get(p).copied());
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, c) in cells.iter().enumerate() {
        if let Some(p) = at(&c.parent) {
            if p != i {
                kids[p].push(i);
            }
        }
    }
    if fault.on("x-panic-deep") {
        // Depth by walking up, as a recursive export would overflow.
        for i in 0..count {
            let mut depth = 0;
            let mut up = at(&cells[i].parent);
            while let Some(p) = up {
                depth += 1;
                if depth > 300 {
                    panic!("nesting too deep");
                }
                up = at(&cells[p].parent);
            }
        }
    }
    // "Shapes anywhere below a label shape or below a live block are not exported".
    let below: Vec<bool> = (0..count)
        .map(|i| {
            if fault.on("x-below-counted") {
                return false;
            }
            let mut up = at(&cells[i].parent);
            let mut steps = 0;
            while let Some(p) = up {
                let label = cells[p].kind == Kind::Shape
                    && at(&cells[p].parent).is_some_and(|q| cells[q].kind == Kind::Edge);
                if label || cells[p].is_block() {
                    return true;
                }
                steps += 1;
                if steps > count {
                    return false;
                }
                up = at(&cells[p].parent);
            }
            false
        })
        .collect();
    let class: Vec<Class> = (0..count)
        .map(|i| {
            let c = &cells[i];
            match c.kind {
                Kind::Edge => Class::Edge,
                Kind::Structural => Class::Other,
                Kind::Shape if below[i] => Class::Other,
                Kind::Shape => {
                    let under_edge = at(&c.parent).is_some_and(|p| cells[p].kind == Kind::Edge);
                    let shapes = kids[i]
                        .iter()
                        .filter(|&&k| cells[k].kind == Kind::Shape)
                        .count();
                    if under_edge {
                        Class::Label
                    } else if c.is_block() && !fault.on("x-block-group") {
                        // "A live block is always a node, whatever is under it."
                        Class::Node
                    } else if fault.on("x-collapsed-leaf") && c.collapsed {
                        Class::Node
                    } else if shapes >= if fault.on("x-group-needs-two") { 2 } else { 1 }
                        || (fault.on("x-edge-children-group") && !kids[i].is_empty())
                    {
                        Class::Group
                    } else {
                        Class::Node
                    }
                }
            }
        })
        .collect();

    // The layers: the children of the root, in document order.
    let mut layers: Vec<usize> = Vec::new();
    for (i, c) in cells.iter().enumerate() {
        if c.parent.is_none() {
            layers.extend(kids[i].iter().copied());
        }
    }
    layers.sort_unstable();
    if fault.on("x-first-layer-only") {
        layers.truncate(1);
    }
    if fault.on("x-hidden-layer-skipped") {
        layers.retain(|&l| cells[l].visible);
    }
    if fault.on("x-locked-layer-skipped") {
        layers.retain(|&l| cells::style_value(&cells[l].style, "locked").as_deref() != Some("1"));
    }

    // The order of the lines: depth first from the layers.
    let mut order: Vec<Step> = Vec::new();
    {
        let mut work: Vec<Step> = Vec::new();
        for &l in layers.iter().rev() {
            for &k in kids[l].iter().rev() {
                work.push(Step::Enter(k, 1));
            }
        }
        let mut seen = vec![false; count];
        while let Some(step) = work.pop() {
            match step {
                Step::End(d) => order.push(Step::End(d)),
                Step::Enter(i, d) => {
                    if seen[i] || (fault.on("x-hidden-skipped") && !cells[i].visible) {
                        continue;
                    }
                    seen[i] = true;
                    match class[i] {
                        Class::Node => order.push(Step::Enter(i, d)),
                        Class::Group => {
                            order.push(Step::Enter(i, d));
                            work.push(Step::End(d));
                            for &k in kids[i].iter().rev() {
                                work.push(Step::Enter(k, d + 1));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // "Nodes are named `n1`, `n2`, ... in document order, counting nodes only; groups
    // `g1`, `g2`, ... in document order, counting groups only."
    let mut names: Vec<String> = vec![String::new(); count];
    {
        let first = if fault.on("x-ids-from-zero") { 0 } else { 1 };
        let (mut n, mut g) = (first, first);
        let numbering: Vec<usize> = if fault.on("x-ids-line-order") {
            order
                .iter()
                .filter_map(|s| match s {
                    Step::Enter(i, _) => Some(*i),
                    Step::End(_) => None,
                })
                .collect()
        } else {
            (0..count).collect()
        };
        for i in numbering {
            let counted = match class[i] {
                Class::Node => true,
                Class::Label => fault.on("x-label-shape-counted"),
                _ => false,
            };
            if fault.on("x-ids-of-file") {
                names[i] = cells[i].id.clone();
            } else if counted {
                names[i] = format!("n{n}");
                n += 1;
                if fault.on("x-ids-one-counter") {
                    g = n;
                }
            } else if class[i] == Class::Group {
                names[i] = format!("g{g}");
                g += 1;
                if fault.on("x-ids-one-counter") {
                    n = g;
                }
            }
        }
    }

    let own_text = |i: usize| -> String {
        let c = &cells[i];
        let t = if c.is_block() && !fault.on("x-block-text") {
            String::new()
        } else {
            text(&c.label, &c.style, fault)
        };
        if t.is_empty() && !fault.on("x-empty-text-empty") {
            names[i].clone()
        } else {
            t
        }
    };

    let mut lines: Vec<String> = Vec::new();
    let mut structure = Flowchart {
        direction: Direction::TB,
        nodes: Vec::new(),
        edges: Vec::new(),
        subgraphs: Vec::new(),
    };
    let indent = |d: usize| {
        let d = if fault.on("x-indent-flat") {
            d.min(2)
        } else {
            d
        };
        let d = if fault.on("x-top-not-indented") {
            d - 1
        } else {
            d
        };
        if fault.on("x-indent-four") {
            "    ".repeat(d)
        } else {
            "  ".repeat(d)
        }
    };
    let mut owners: Vec<usize> = Vec::new();
    for step in &order {
        match *step {
            Step::End(d) => {
                owners.pop();
                let mut line = format!("{}end", indent(d));
                if fault.on("x-trailing-space") {
                    line.push(' ');
                }
                lines.push(line);
            }
            Step::Enter(i, d) => {
                let t = own_text(i);
                if class[i] == Class::Node {
                    let s = shape(&cells[i].style, fault);
                    lines.push(format!(
                        "{}{}",
                        indent(d),
                        node_line(&names[i], s, &quoted(&t, fault))
                    ));
                    structure.nodes.push(Node {
                        id: names[i].clone(),
                        label: t,
                        shape: s,
                        classes: Vec::new(),
                        style: BTreeMap::new(),
                    });
                    if let Some(&o) = owners.last() {
                        structure.subgraphs[o].nodes.push(names[i].clone());
                    }
                } else {
                    let title = if fault.on("x-group-unquoted") {
                        t.clone()
                    } else {
                        quoted(&t, fault)
                    };
                    lines.push(format!(
                        "{}subgraph {}{}[{title}]",
                        indent(d),
                        names[i],
                        if fault.on("x-group-no-space") {
                            ""
                        } else {
                            " "
                        }
                    ));
                    if let Some(&o) = owners.last() {
                        structure.subgraphs[o].subgraphs.push(names[i].clone());
                    }
                    owners.push(structure.subgraphs.len());
                    structure.subgraphs.push(Subgraph {
                        id: names[i].clone(),
                        title: t,
                        direction: None,
                        nodes: Vec::new(),
                        subgraphs: Vec::new(),
                    });
                }
            }
        }
    }

    // "Then the exported edges, in document order".
    let mut left_out = Vec::new();
    let mut edge_lines: Vec<(String, String)> = Vec::new();
    for (i, c) in cells.iter().enumerate() {
        if class[i] != Class::Edge {
            continue;
        }
        let end = |id: &Option<String>| {
            at(id).filter(|&e| {
                class[e] == Class::Node
                    || (class[e] == Class::Group && !fault.on("x-edge-to-group-left-out"))
            })
        };
        let (Some(mut from), Some(mut to)) = (end(&c.source), end(&c.target)) else {
            left_out.push(c.id.clone());
            continue;
        };
        if fault.on("x-loop-left-out") && from == to {
            left_out.push(c.id.clone());
            continue;
        }
        let value = |key: &str| cells::style_value(&c.style, key);
        let mut line =
            if value("dashed").as_deref() == Some("1") && !fault.on("x-link-dashed-ignored") {
                Line::Dotted
            } else {
                Line::Normal
            };
        if fault.on("x-link-thick")
            && value("strokeWidth")
                .and_then(|w| w.parse::<f64>().ok())
                .is_some_and(|w| w > 1.0)
        {
            line = Line::Thick;
        }
        let mut finish = mark(
            value("endArrow").as_deref(),
            if fault.on("x-link-end-default-none") {
                End::None
            } else {
                End::Arrow
            },
            fault,
        );
        let mut begin = if fault.on("x-link-start-ignored") {
            End::None
        } else {
            mark(
                value("startArrow").as_deref(),
                if fault.on("x-link-start-default-arrow") {
                    End::Arrow
                } else {
                    End::None
                },
                fault,
            )
        };
        // "An edge with marks of two different kinds at its ends ... is written with
        // its end mark alone, as if it had no mark at its start".
        if begin != End::None
            && finish != End::None
            && begin != finish
            && !fault.on("x-link-both-kept")
        {
            begin = End::None;
        }
        if begin != End::None && finish == End::None && !fault.on("x-link-not-turned") {
            std::mem::swap(&mut from, &mut to);
            finish = if fault.on("x-link-turned-arrow") {
                End::Arrow
            } else {
                begin
            };
            begin = End::None;
        } else if fault.on("x-link-turned-always") && begin != End::None {
            std::mem::swap(&mut from, &mut to);
            std::mem::swap(&mut begin, &mut finish);
        }
        if fault.on("x-link-start-dropped") && finish != End::None {
            begin = End::None;
        }
        let mut parts: Vec<String> = Vec::new();
        let own = text(&c.label, &c.style, fault);
        let mut shapes: Vec<String> = Vec::new();
        if !fault.on("x-edge-label-shapes-ignored") {
            for &k in &kids[i] {
                if class[k] == Class::Label {
                    shapes.push(text(&cells[k].label, &cells[k].style, fault));
                }
            }
        }
        if fault.on("x-edge-label-shapes-reversed") {
            shapes.reverse();
        }
        if fault.on("x-edge-own-text-last") {
            parts.extend(shapes);
            parts.push(own);
        } else {
            parts.push(own);
            parts.extend(shapes);
        }
        parts.retain(|p| !p.is_empty());
        let label = if parts.is_empty() {
            None
        } else if fault.on("x-edge-first-text-only") {
            Some(parts.swap_remove(0))
        } else {
            Some(parts.join(if fault.on("x-edge-join-space") {
                " "
            } else {
                "\n"
            }))
        };
        let arrow = link(line, begin, finish, fault);
        let space = if fault.on("x-link-no-spaces") {
            ""
        } else {
            " "
        };
        let written = match &label {
            Some(l) if fault.on("x-edge-label-unquoted") => {
                format!("{}{space}{arrow}|{}|{space}{}", names[from], l, names[to])
            }
            Some(l) => format!(
                "{}{space}{arrow}|{}|{space}{}",
                names[from],
                quoted(l, fault),
                names[to]
            ),
            None if fault.on("x-edge-empty-label") => {
                format!("{}{space}{arrow}|\"\"|{space}{}", names[from], names[to])
            }
            None => format!("{}{space}{arrow}{space}{}", names[from], names[to]),
        };
        let top = if fault.on("x-top-not-indented") {
            ""
        } else if fault.on("x-indent-four") {
            "    "
        } else {
            "  "
        };
        edge_lines.push((names[from].clone(), format!("{top}{written}")));
        structure.edges.push(Edge {
            from: names[from].clone(),
            to: names[to].clone(),
            label,
            line,
            start: begin,
            end: finish,
            length: 1,
            style: BTreeMap::new(),
        });
    }
    if fault.on("x-edges-by-source") {
        edge_lines.sort_by(|a, b| a.0.cmp(&b.0));
    }
    let edge_lines: Vec<String> = edge_lines.into_iter().map(|(_, l)| l).collect();

    let header = if fault.on("x-header-td") {
        "flowchart TD"
    } else if fault.on("x-header-graph") {
        "graph TB"
    } else {
        HEADER
    };
    let mut all = vec![header.to_owned()];
    if fault.on("x-edges-first") {
        all.extend(edge_lines);
        all.extend(lines);
    } else {
        all.extend(lines);
        all.extend(edge_lines);
    }
    if fault.on("x-not-deterministic") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        all.push(format!("%% {now}"));
    }
    let empty = all.len() == 1;
    let mut source = all.join(if fault.on("x-crlf") { "\r\n" } else { "\n" });
    if !fault.on("x-no-final-newline") {
        source.push('\n');
    }
    if empty && fault.on("x-empty-nothing") {
        source.clear();
    }
    if empty && fault.on("x-empty-blank-line") {
        source.push('\n');
    }
    Exported {
        source,
        left_out,
        structure,
    }
}

/// The command `to-mermaid <file> [--page <n>] [-o <out.mmd>]`: the exit status.
pub fn run(input: &Path, page: usize, output: Option<&Path>, fault: Faulty) -> i32 {
    let failed = |message: String, status: i32| {
        eprintln!("error: {message}");
        if fault.on("x-failure-stdout") {
            println!("{HEADER}");
        }
        if fault.on("x-failure-writes-file") {
            if let Some(o) = output {
                let _ = std::fs::write(o, "");
            }
        }
        status
    };
    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            return failed(
                format!("cannot read {}: {e}", input.display()),
                if fault.on("x-missing-file-two") { 2 } else { 1 },
            )
        }
    };
    if fault.on("x-hang-large") && bytes.len() > 1_000_000 {
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
    if fault.on("x-crash-not-utf8") && std::str::from_utf8(&bytes).is_err() {
        std::process::abort();
    }
    let number = if fault.on("x-page-ignored") {
        1
    } else if fault.on("x-page-from-zero") {
        page + 1
    } else {
        page
    };
    let file = match cells::read_page(&bytes, number) {
        Ok(f) => f,
        Err(e) => {
            let no_page = e.starts_with("no page");
            if (no_page && fault.on("x-missing-page-header"))
                || (!no_page && fault.on("x-not-xml-header"))
            {
                println!("{HEADER}");
                return 0;
            }
            return failed(
                format!("{}: {e}", input.display()),
                if no_page && fault.on("x-missing-page-two") {
                    2
                } else {
                    1
                },
            );
        }
    };
    if fault.on("x-crash-own-parent")
        && file
            .cells
            .iter()
            .any(|c| c.parent.as_deref() == Some(c.id.as_str()))
    {
        std::process::abort();
    }
    let file = super::live::collapse(file, Faulty(None));
    let made = flowchart(&file, fault);
    let mut lines: Vec<String> = made
        .left_out
        .iter()
        .map(|id| {
            if fault.on("x-left-out-format") {
                format!("left out edge: {id}")
            } else {
                format!("left out edge {id}")
            }
        })
        .collect();
    if fault.on("x-left-out-reversed") {
        lines.reverse();
    }
    if fault.on("x-left-out-first-only") {
        lines.truncate(1);
    }
    if fault.on("x-left-out-silent") {
        lines.clear();
    }
    if fault.on("x-stderr-summary") {
        lines.push(format!("{} nodes", made.structure.nodes.len()));
    }
    let mut source = made.source;
    if fault.on("x-left-out-on-stdout") {
        for l in lines.drain(..) {
            source.push_str(&format!("%% {l}\n"));
        }
    }
    for l in &lines {
        eprintln!("{l}");
    }
    match output {
        Some(path) if !fault.on("x-o-ignored") => {
            let body = if fault.on("x-o-no-final-newline") {
                source.trim_end_matches('\n').to_owned()
            } else {
                source
            };
            if fault.on("x-o-also-stdout") {
                let _ = std::io::stdout().write_all(body.as_bytes());
            }
            if let Err(e) = std::fs::write(path, body) {
                eprintln!("error: cannot write {}: {e}", path.display());
                return 1;
            }
        }
        _ => {
            let _ = std::io::stdout().write_all(source.as_bytes());
        }
    }
    if fault.on("x-left-out-exit-one") && !made.left_out.is_empty() {
        return 1;
    }
    0
}
