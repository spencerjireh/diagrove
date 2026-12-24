//! M2 for flowcharts: the rules of 06 ("Roles", "Layout", flowchart) on the written
//! file. Each function is one area; the sentence it checks is in `super::AREAS`.

use crate::drawn::{role_of, shows, Drawn};
use crate::graph::{EndRef, FlowGraph};
use crate::structure::{Direction, End, Flowchart, Line, Shape, Styles};
use diagrove_geom::Rect;
use diagrove_model::{Element, ElementKind};
use diagrove_text::{Fonts, TextStyle};

/// Slack for comparing positions.
const EPS: f64 = 0.01;

/// The areas that say something about a flowchart with this structure.
pub fn applicable(f: &Flowchart) -> Vec<&'static str> {
    let g = FlowGraph::new(f);
    let directed: Vec<usize> = (0..f.edges.len()).filter(|&k| g.directed(k)).collect();
    let mut out = vec!["f-file", "f-roles", "f-labels", "f-size", "f-same"];
    if !f.edges.is_empty() {
        out.extend(["f-connect", "f-ends"]);
    }
    if !f.subgraphs.is_empty() {
        out.extend(["f-children", "f-contain"]);
    }
    if f.nodes.len() > 1 || !f.subgraphs.is_empty() {
        out.push("f-overlap");
    }
    if directed.iter().any(|&k| g.governing(k).1.is_none()) {
        out.push("f-direction");
    }
    if directed.iter().any(|&k| g.governing(k).1.is_some()) {
        out.push("f-own-direction");
    }
    let long = |k: &usize| f.edges[*k].length > 1;
    if directed.iter().filter(|k| long(k)).any(|&k| {
        directed
            .iter()
            .any(|&j| !long(&j) && g.governing(j) == g.governing(k))
    }) {
        out.push("f-length");
    }
    if f.nodes
        .iter()
        .any(|n| matches!(n.shape, Shape::Circle | Shape::DoubleCircle))
    {
        out.push("f-circle");
    }
    if f.nodes.iter().any(|n| shape_rule(n.shape).is_some()) {
        out.push("f-shapes");
    }
    if f.edges.iter().any(|e| e.line != Line::Normal) {
        out.push("f-lines");
    }
    let mapped = |s: &Styles| {
        [
            "fill",
            "stroke",
            "stroke-width",
            "color",
            "stroke-dasharray",
        ]
        .iter()
        .any(|k| s.contains_key(*k))
    };
    if f.nodes.iter().any(|n| mapped(&n.style)) || f.edges.iter().any(|e| mapped(&e.style)) {
        out.push("f-styles");
    }
    out
}

pub fn check(area: &str, f: &Flowchart, d: &Drawn, fonts: &Fonts) -> Result<(), String> {
    let g = FlowGraph::new(f);
    match area {
        "f-file" => file(d, &["node", "edge", "subgraph"]),
        "f-roles" => roles(f, d),
        "f-labels" => labels(f, d),
        "f-connect" => connect(f, &g, d),
        "f-children" => children(f, &g, d),
        "f-overlap" => overlap(f, &g, d),
        "f-contain" => contain(f, &g, d),
        "f-direction" => direction(f, &g, d, false),
        "f-own-direction" => direction(f, &g, d, true),
        "f-length" => length(f, &g, d),
        "f-size" => size(f, d, fonts),
        "f-circle" => circle(f, d),
        "f-shapes" => shapes(f, d),
        "f-lines" => lines(f, d),
        "f-ends" => ends(f, d),
        "f-styles" => styles(f, d),
        other => Err(format!("no such area {other}")),
    }
}

/// "a `.drawio` file of one page (a root, one layer, the generated elements)" and
/// "Every generated element carries the property `mermaid`". `kinds` are the roles
/// this diagram type has.
pub fn file(d: &Drawn, kinds: &[&str]) -> Result<(), String> {
    if d.pages != 1 {
        return Err(format!("the file has {} pages", d.pages));
    }
    if d.page.root.is_none() {
        return Err("the page has no root".to_owned());
    }
    if d.layers != 1 {
        return Err(format!("the page has {} layers", d.layers));
    }
    if let Some(id) = d.unmarked.first() {
        return Err(format!(
            "{} elements carry no mermaid property (the first: {id})",
            d.unmarked.len()
        ));
    }
    for role in d.roles.keys() {
        let (kind, rest) = role.split_once(':').unwrap_or((role, ""));
        if kind == "part" {
            if !d.has(rest) {
                return Err(format!("{role}: no element has the role {rest}"));
            }
        } else if !kinds.contains(&kind) || rest.is_empty() {
            return Err(format!("{role} is not a role of this diagram type"));
        }
    }
    Ok(())
}

/// Whether an invisible edge is "not drawn": it has no element, or its element is
/// hidden, or has no stroke.
fn undrawn(d: &Drawn, role: &str) -> Result<bool, String> {
    if !d.has(role) {
        return Ok(true);
    }
    let e = d.one(role)?;
    Ok(!d.page.is_effectively_visible(e)
        || e.style.get("strokeColor") == Some("none")
        || e.style.f64("opacity") == Some(0.0)
        || e.style.f64("strokeOpacity") == Some(0.0))
}

fn roles(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    let mut wanted: Vec<(String, ElementKind)> = Vec::new();
    for n in &f.nodes {
        wanted.push((format!("node:{}", n.id), ElementKind::Shape));
    }
    for s in &f.subgraphs {
        wanted.push((format!("subgraph:{}", s.id), ElementKind::Shape));
    }
    for (k, e) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        if e.line == Line::Invisible && !d.has(&role) {
            continue;
        }
        wanted.push((role, ElementKind::Edge));
    }
    for (role, kind) in &wanted {
        let e = d.one(role)?;
        if e.kind != *kind {
            return Err(format!(
                "{role} is not {}",
                if *kind == ElementKind::Edge {
                    "an edge"
                } else {
                    "a shape"
                }
            ));
        }
    }
    for role in d.roles.keys() {
        if !role.starts_with("part:") && !wanted.iter().any(|(w, _)| w == role) {
            return Err(format!("{role}: the structure has no such thing"));
        }
    }
    Ok(())
}

fn labels(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    for n in &f.nodes {
        let e = d.one(&format!("node:{}", n.id))?;
        if !shows(e, &n.label) {
            return Err(format!(
                "node:{} shows {:?}, not {:?}",
                n.id, e.label, n.label
            ));
        }
    }
    for s in &f.subgraphs {
        let e = d.one(&format!("subgraph:{}", s.id))?;
        if !shows(e, &s.title) {
            return Err(format!(
                "subgraph:{} shows {:?}, not {:?}",
                s.id, e.label, s.title
            ));
        }
    }
    for (k, edge) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        if edge.line == Line::Invisible && !d.has(&role) {
            continue;
        }
        let e = d.one(&role)?;
        // The label is the edge's own, or a label cell that is its child.
        let cells: Vec<&Element> = d.page.children(&e.id).collect();
        let wanted = edge.label.as_deref().unwrap_or("");
        let found = if wanted.is_empty() {
            shows(e, "") && cells.iter().all(|c| shows(c, ""))
        } else {
            shows(e, wanted) || cells.iter().any(|c| shows(c, wanted))
        };
        if !found {
            return Err(format!("{role} shows {:?}, not {:?}", e.label, wanted));
        }
    }
    Ok(())
}

fn end_role(g: &FlowGraph, id: &str) -> Result<String, String> {
    match g.end(id) {
        Some(EndRef::Node(_)) => Ok(format!("node:{id}")),
        Some(EndRef::Sub(_)) => Ok(format!("subgraph:{id}")),
        None => Err(format!("the structure has no node or subgraph {id}")),
    }
}

fn connect(f: &Flowchart, g: &FlowGraph, d: &Drawn) -> Result<(), String> {
    for (k, edge) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        if edge.line == Line::Invisible && !d.has(&role) {
            continue;
        }
        let e = d.one(&role)?;
        for (end, at, what) in [
            (&edge.from, &e.source, "source"),
            (&edge.to, &e.target, "target"),
        ] {
            let wanted = end_role(g, end)?;
            let shape = d.one(&wanted)?;
            if at.as_deref() != Some(shape.id.as_str()) {
                let got = at
                    .as_deref()
                    .and_then(|id| d.page.get(id))
                    .and_then(role_of)
                    .unwrap_or("nothing");
                return Err(format!("the {what} of {role} is {got}, not {wanted}"));
            }
        }
    }
    Ok(())
}

fn children(f: &Flowchart, g: &FlowGraph, d: &Drawn) -> Result<(), String> {
    for s in &f.subgraphs {
        let role = format!("subgraph:{}", s.id);
        let parent = d.one(&role)?;
        let inside = s
            .nodes
            .iter()
            .map(|n| format!("node:{n}"))
            .chain(s.subgraphs.iter().map(|c| format!("subgraph:{c}")));
        for child in inside {
            let e = d.one(&child)?;
            if e.parent.as_deref() != Some(parent.id.as_str()) {
                return Err(format!("{child} is not a child of {role}"));
            }
        }
    }
    // What is in no subgraph is on the layer.
    for (i, n) in f.nodes.iter().enumerate() {
        if g.node_parent[i].is_none() {
            let e = d.one(&format!("node:{}", n.id))?;
            if e.parent != d.layer {
                return Err(format!(
                    "node:{} is in no subgraph and not on the layer",
                    n.id
                ));
            }
        }
    }
    Ok(())
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() - EPS
        && b.x < a.right() - EPS
        && a.y < b.bottom() - EPS
        && b.y < a.bottom() - EPS
}

fn within(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x - EPS
        && inner.y >= outer.y - EPS
        && inner.right() <= outer.right() + EPS
        && inner.bottom() <= outer.bottom() + EPS
}

fn show(r: Rect) -> String {
    format!("{:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.width, r.height)
}

fn node_rects(f: &Flowchart, d: &Drawn) -> Result<Vec<Rect>, String> {
    f.nodes
        .iter()
        .map(|n| d.rect(&format!("node:{}", n.id)))
        .collect()
}

fn sub_rects(f: &Flowchart, d: &Drawn) -> Result<Vec<Rect>, String> {
    f.subgraphs
        .iter()
        .map(|s| d.rect(&format!("subgraph:{}", s.id)))
        .collect()
}

fn overlap(f: &Flowchart, g: &FlowGraph, d: &Drawn) -> Result<(), String> {
    let nodes = node_rects(f, d)?;
    let subs = sub_rects(f, d)?;
    for i in 0..nodes.len() {
        for j in i + 1..nodes.len() {
            if overlaps(nodes[i], nodes[j]) {
                return Err(format!(
                    "node:{} ({}) and node:{} ({}) overlap",
                    f.nodes[i].id,
                    show(nodes[i]),
                    f.nodes[j].id,
                    show(nodes[j])
                ));
            }
        }
        for (j, s) in subs.iter().enumerate() {
            if !g.inside(EndRef::Node(i), j) && overlaps(nodes[i], *s) {
                return Err(format!(
                    "node:{} ({}) overlaps subgraph:{} ({}), which it is not in",
                    f.nodes[i].id,
                    show(nodes[i]),
                    f.subgraphs[j].id,
                    show(*s)
                ));
            }
        }
    }
    Ok(())
}

fn contain(f: &Flowchart, g: &FlowGraph, d: &Drawn) -> Result<(), String> {
    let nodes = node_rects(f, d)?;
    let subs = sub_rects(f, d)?;
    for (j, s) in f.subgraphs.iter().enumerate() {
        for (i, n) in f.nodes.iter().enumerate() {
            if g.inside(EndRef::Node(i), j) && !within(nodes[i], subs[j]) {
                return Err(format!(
                    "subgraph:{} ({}) does not contain node:{} ({})",
                    s.id,
                    show(subs[j]),
                    n.id,
                    show(nodes[i])
                ));
            }
        }
        for (k, c) in f.subgraphs.iter().enumerate() {
            let nested = g.inside(EndRef::Sub(k), j);
            if nested && !within(subs[k], subs[j]) {
                return Err(format!(
                    "subgraph:{} ({}) does not contain subgraph:{} ({})",
                    s.id,
                    show(subs[j]),
                    c.id,
                    show(subs[k])
                ));
            }
            if k > j && !nested && !g.inside(EndRef::Sub(j), k) && overlaps(subs[j], subs[k]) {
                return Err(format!(
                    "subgraph:{} ({}) and subgraph:{} ({}) overlap and neither is inside the other",
                    s.id,
                    show(subs[j]),
                    c.id,
                    show(subs[k])
                ));
            }
        }
    }
    Ok(())
}

/// How far the target is past the source in a direction: for `TB` the target's top
/// less the source's bottom.
fn gap(dir: Direction, from: Rect, to: Rect) -> f64 {
    match dir {
        Direction::TB => to.y - from.bottom(),
        Direction::BT => from.y - to.bottom(),
        Direction::LR => to.x - from.right(),
        Direction::RL => from.x - to.right(),
    }
}

fn end_rect(g: &FlowGraph, d: &Drawn, id: &str) -> Result<Rect, String> {
    d.rect(&end_role(g, id)?)
}

fn direction(f: &Flowchart, g: &FlowGraph, d: &Drawn, own: bool) -> Result<(), String> {
    for (k, e) in f.edges.iter().enumerate() {
        if !g.directed(k) {
            continue;
        }
        let (dir, from_sub) = g.governing(k);
        if from_sub.is_some() != own {
            continue;
        }
        let (a, b) = (end_rect(g, d, &e.from)?, end_rect(g, d, &e.to)?);
        if gap(dir, a, b) < -EPS {
            let whose = match from_sub {
                Some(j) => format!("the direction of subgraph:{}", f.subgraphs[j].id),
                None => "the diagram's direction".to_owned(),
            };
            return Err(format!(
                "edge:{k} {} ({}) to {} ({}) does not point {dir:?}, {whose}",
                e.from,
                show(a),
                e.to,
                show(b)
            ));
        }
    }
    Ok(())
}

/// "the gap between the ends of an edge of `length` n is not smaller than that of an
/// edge of length 1 in the same diagram".
///
/// Reading: among the edges the direction rule speaks about and that the same
/// direction governs, no longer edge has a smaller gap than the smallest gap of an
/// edge of length 1.
fn length(f: &Flowchart, g: &FlowGraph, d: &Drawn) -> Result<(), String> {
    let mut gaps = Vec::new();
    for (k, e) in f.edges.iter().enumerate() {
        if g.directed(k) {
            let governing = g.governing(k);
            let (a, b) = (end_rect(g, d, &e.from)?, end_rect(g, d, &e.to)?);
            gaps.push((k, governing, gap(governing.0, a, b)));
        }
    }
    for &(k, governing, long) in &gaps {
        if f.edges[k].length <= 1 {
            continue;
        }
        let short = gaps
            .iter()
            .filter(|(j, gov, _)| f.edges[*j].length == 1 && *gov == governing)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some(&(j, _, short)) = short {
            if long < short - EPS {
                return Err(format!(
                    "edge:{k} of length {} has a gap of {long:.1}; edge:{j} of length 1 has {short:.1}",
                    f.edges[k].length
                ));
            }
        }
    }
    Ok(())
}

/// "A node is at least as large as its label needs".
///
/// Reading: its box is at least as wide as its widest line and as tall as its lines,
/// set in the element's own font size without line spacing; where the style wraps
/// text, as wide as its widest word. One unit of slack.
fn size(f: &Flowchart, d: &Drawn, fonts: &Fonts) -> Result<(), String> {
    for n in &f.nodes {
        let role = format!("node:{}", n.id);
        let e = d.one(&role)?;
        let r = d.rect(&role)?;
        let font = e.style.f64("fontSize").unwrap_or(12.0);
        let bits = e.style.f64("fontStyle").unwrap_or(0.0) as u32;
        let style = TextStyle {
            size: font,
            bold: bits & 1 != 0,
            italic: bits & 2 != 0,
        };
        let wraps = e.style.get("whiteSpace") == Some("wrap");
        let text = crate::drawn::texts(e).pop().unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').collect();
        let mut need_w: f64 = 0.0;
        for line in &lines {
            let pieces: Vec<&str> = if wraps {
                line.split_whitespace().collect()
            } else {
                vec![line]
            };
            for p in pieces {
                need_w = need_w.max(fonts.layout(p, &style, None).width);
            }
        }
        let need_h = lines.len() as f64 * font;
        if r.width < need_w - 1.0 || r.height < need_h - 1.0 {
            return Err(format!(
                "{role} is {:.0}x{:.0}; its label {:?} needs {need_w:.0}x{need_h:.0}",
                r.width, r.height, n.label
            ));
        }
    }
    Ok(())
}

fn circle(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    for n in &f.nodes {
        if matches!(n.shape, Shape::Circle | Shape::DoubleCircle) {
            let role = format!("node:{}", n.id);
            let r = d.rect(&role)?;
            if (r.width - r.height).abs() > 0.5 {
                return Err(format!(
                    "{role} is {:.1} wide and {:.1} tall",
                    r.width, r.height
                ));
            }
        }
    }
    Ok(())
}

/// What the style of a shape must hold: tokens, and keys with values.
type Rule = (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
);

fn shape_rule(shape: Shape) -> Option<Rule> {
    Some(match shape {
        Shape::Diamond => (&["rhombus"], &[]),
        Shape::Circle => (&["ellipse"], &[]),
        Shape::DoubleCircle => (&["ellipse"], &[("shape", "doubleEllipse")]),
        Shape::Cylinder => (&[], &[("shape", "cylinder3")]),
        Shape::Hexagon => (&[], &[("shape", "hexagon")]),
        Shape::LeanRight => (&[], &[("shape", "parallelogram")]),
        Shape::Trapezoid => (&[], &[("shape", "trapezoid")]),
        Shape::Subroutine => (&[], &[("shape", "process")]),
        Shape::Round => (&[], &[("rounded", "1")]),
        Shape::Stadium => (&[], &[("rounded", "1"), ("arcSize", "50")]),
        Shape::Rect | Shape::Asymmetric | Shape::LeanLeft | Shape::InvTrapezoid => return None,
    })
}

fn shapes(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    for n in &f.nodes {
        let Some((tokens, pairs)) = shape_rule(n.shape) else {
            continue;
        };
        let role = format!("node:{}", n.id);
        let e = d.one(&role)?;
        for t in tokens {
            // `rhombus` and `ellipse` are bare tokens, or the value of `shape` when
            // nothing else must be.
            let as_shape =
                pairs.iter().all(|(k, _)| *k != "shape") && e.style.get("shape") == Some(t);
            if !e.style.has_token(t) && !as_shape {
                return Err(format!(
                    "{role} is a {:?} and its style has no {t}: {}",
                    n.shape, e.style
                ));
            }
        }
        for (k, v) in pairs {
            if e.style.get(k) != Some(v) {
                return Err(format!(
                    "{role} is a {:?} and its style has no {k}={v}: {}",
                    n.shape, e.style
                ));
            }
        }
    }
    Ok(())
}

fn width(e: &Element) -> f64 {
    e.style.f64("strokeWidth").unwrap_or(1.0)
}

fn lines(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    // The width of a normal edge: of those drawn without a `stroke-width` of their
    // own, else draw.io's 1.
    let mut normal: f64 = 0.0;
    for (k, edge) in f.edges.iter().enumerate() {
        if edge.line == Line::Normal && !edge.style.contains_key("stroke-width") {
            normal = normal.max(width(d.one(&format!("edge:{k}"))?));
        }
    }
    if normal == 0.0 {
        normal = 1.0;
    }
    for (k, edge) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        match edge.line {
            Line::Normal => {}
            Line::Invisible => {
                if !undrawn(d, &role)? {
                    return Err(format!("{role} is invisible and is drawn"));
                }
            }
            Line::Dotted => {
                let e = d.one(&role)?;
                if !e.style.flag("dashed", false) {
                    return Err(format!("{role} is dotted and has no dashed=1: {}", e.style));
                }
            }
            Line::Thick => {
                let e = d.one(&role)?;
                if !edge.style.contains_key("stroke-width") && width(e) <= normal {
                    return Err(format!(
                        "{role} is thick with strokeWidth {}; a normal edge has {normal}",
                        width(e)
                    ));
                }
            }
        }
    }
    Ok(())
}

fn ends(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    for (k, edge) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        if edge.line == Line::Invisible {
            continue;
        }
        let e = d.one(&role)?;
        // draw.io draws an arrow at the end of an edge that names none.
        for (key, end, default) in [
            ("endArrow", edge.end, "classic"),
            ("startArrow", edge.start, "none"),
        ] {
            let got = e.style.get(key).unwrap_or(default);
            let ok = match end {
                End::None => got == "none",
                End::Arrow => got == "classic" || got == "block",
                End::Circle => got == "oval",
                End::Cross => got == "cross",
            };
            if !ok {
                return Err(format!("{role}: {key} is {got} for the end {end:?}"));
            }
        }
    }
    Ok(())
}

/// A colour for comparison: `#abc` as `#aabbcc`, lower case.
fn colour(s: &str) -> String {
    let s = s.trim().to_ascii_lowercase();
    let hex = s.strip_prefix('#').unwrap_or("");
    if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let wide: String = hex.chars().flat_map(|c| [c, c]).collect();
        return format!("#{wide}");
    }
    s
}

fn number(s: &str) -> Option<f64> {
    let digits: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().ok()
}

fn style_of(role: &str, style: &Styles, e: &Element, is_edge: bool) -> Result<(), String> {
    let colours: &[(&str, &str)] = if is_edge {
        &[("stroke", "strokeColor"), ("color", "fontColor")]
    } else {
        &[
            ("fill", "fillColor"),
            ("stroke", "strokeColor"),
            ("color", "fontColor"),
        ]
    };
    for (css, key) in colours {
        if let Some(v) = style.get(*css) {
            let got = e.style.get(key).unwrap_or("");
            if colour(got) != colour(v) {
                return Err(format!("{role}: {css}:{v} and {key} is {got:?}"));
            }
        }
    }
    if let Some(v) = style.get("stroke-width") {
        if let Some(n) = number(v) {
            if (width(e) - n).abs() > EPS || e.style.get("strokeWidth").is_none() {
                return Err(format!(
                    "{role}: stroke-width:{v} and strokeWidth is {:?}",
                    e.style.get("strokeWidth").unwrap_or("")
                ));
            }
        }
    }
    if style.contains_key("stroke-dasharray") && !e.style.flag("dashed", false) {
        return Err(format!("{role}: stroke-dasharray and no dashed=1"));
    }
    Ok(())
}

fn styles(f: &Flowchart, d: &Drawn) -> Result<(), String> {
    for n in &f.nodes {
        let role = format!("node:{}", n.id);
        style_of(&role, &n.style, d.one(&role)?, false)?;
    }
    for (k, edge) in f.edges.iter().enumerate() {
        let role = format!("edge:{k}");
        if edge.line == Line::Invisible && !d.has(&role) {
            continue;
        }
        style_of(&role, &edge.style, d.one(&role)?, true)?;
    }
    Ok(())
}
