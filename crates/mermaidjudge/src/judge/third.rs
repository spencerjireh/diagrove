//! M2 for class, state and ER diagrams: the rules of 06 ("Roles (third round)",
//! "Layout (third round)") on the written file. A diagram of any of the three is
//! first put as a `View` (its boxes, the rows inside them, its links and its notes,
//! each with the role and label the contract gives it); the rules the three share are
//! checked on the view, the others on the structure. The sentence each area checks is
//! in `super::AREAS`; the judge's readings are marked "Reading:".

use crate::drawn::{role_of, shows, texts, Drawn};
use crate::graph::FlowGraph;
use crate::structure::{
    Cardinality, ClassDiagram, Classifier, Diagram, Direction, Edge, End, ErDiagram, Flowchart,
    Line, MemberKind, MessageLine, Node, RelationEnd, Shape, Side, StateDiagram, StateKind, Styles,
    Subgraph,
};
use diagrove_geom::Rect;
use diagrove_model::{Element, ElementKind};
use diagrove_text::{Fonts, TextStyle};

/// Slack for comparing positions.
const EPS: f64 = 0.01;

pub struct Row {
    pub role: String,
    pub label: String,
}

pub struct Item {
    pub role: String,
    pub label: String,
    /// The box it is a child of: a class's namespace, a state's composite.
    pub parent: Option<usize>,
    /// A namespace or a composite state.
    pub container: bool,
    /// A fork or a join: a bar, not a box that holds its label.
    pub bar: bool,
    /// Its members or attributes, in the order they stand from the top.
    pub rows: Vec<Row>,
}

pub struct Link {
    pub role: String,
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
}

pub struct Note {
    pub role: String,
    pub text: String,
}

pub struct View {
    /// `c`, `t` or `e`: the first letter of the areas.
    pub prefix: &'static str,
    pub dir: Direction,
    /// The roles this diagram type has.
    pub kinds: &'static [&'static str],
    pub boxes: Vec<Item>,
    pub links: Vec<Link>,
    pub notes: Vec<Note>,
}

pub fn view(d: &Diagram) -> Option<View> {
    match d {
        Diagram::Class(c) => Some(class_view(c)),
        Diagram::State(s) => Some(state_view(s)),
        Diagram::Er(e) => Some(er_view(e)),
        Diagram::Flowchart(_) | Diagram::Sequence(_) => None,
    }
}

fn class_view(c: &ClassDiagram) -> View {
    let n = c.classes.len();
    let at = |id: &str| {
        c.classes
            .iter()
            .position(|k| k.id == id)
            .unwrap_or(usize::MAX)
    };
    let mut boxes: Vec<Item> = c
        .classes
        .iter()
        .map(|k| {
            // "its label is the annotations, each as `«text»` on a line of its own,
            // then the class's `label`".
            let mut label: Vec<String> = k
                .annotations
                .iter()
                .map(|a| format!("\u{ab}{a}\u{bb}"))
                .collect();
            label.push(k.label.clone());
            // "in the order attributes then methods, each group in source order".
            let mut order: Vec<usize> = (0..k.members.len()).collect();
            order.sort_by_key(|&m| k.members[m].kind != MemberKind::Attribute);
            Item {
                role: format!("class:{}", k.id),
                label: label.join("\n"),
                parent: k
                    .namespace
                    .as_ref()
                    .and_then(|ns| c.namespaces.iter().position(|x| &x.id == ns))
                    .map(|j| n + j),
                container: false,
                bar: false,
                rows: order
                    .into_iter()
                    .map(|m| Row {
                        role: format!("member:{}:{m}", k.id),
                        // "its label is the visibility (when it has one) followed by
                        // `text`".
                        label: format!(
                            "{}{}",
                            k.members[m].visibility.as_deref().unwrap_or(""),
                            k.members[m].text
                        ),
                    })
                    .collect(),
            }
        })
        .collect();
    for ns in &c.namespaces {
        boxes.push(Item {
            role: format!("namespace:{}", ns.id),
            label: ns.id.clone(),
            parent: None,
            container: true,
            bar: false,
            rows: Vec::new(),
        });
    }
    View {
        prefix: "c",
        dir: c.direction,
        kinds: &["class", "member", "relation", "namespace", "note"],
        boxes,
        links: c
            .relations
            .iter()
            .enumerate()
            .map(|(k, r)| Link {
                role: format!("relation:{k}"),
                from: at(&r.from),
                to: at(&r.to),
                label: r.label.clone(),
            })
            .collect(),
        notes: c
            .notes
            .iter()
            .enumerate()
            .map(|(k, note)| Note {
                role: format!("note:{k}"),
                text: note.text.clone(),
            })
            .collect(),
    }
}

fn state_view(s: &StateDiagram) -> View {
    let at = |id: &str| {
        s.states
            .iter()
            .position(|k| k.id == id)
            .unwrap_or(usize::MAX)
    };
    View {
        prefix: "t",
        dir: s.direction,
        kinds: &["state", "transition", "note"],
        boxes: s
            .states
            .iter()
            .map(|st| Item {
                role: format!("state:{}", st.id),
                label: st.label.clone(),
                parent: st.parent.as_deref().map(at),
                container: st.kind == StateKind::Composite,
                bar: matches!(st.kind, StateKind::Fork | StateKind::Join),
                rows: Vec::new(),
            })
            .collect(),
        links: s
            .transitions
            .iter()
            .enumerate()
            .map(|(k, t)| Link {
                role: format!("transition:{k}"),
                from: at(&t.from),
                to: at(&t.to),
                label: t.label.clone(),
            })
            .collect(),
        notes: s
            .notes
            .iter()
            .enumerate()
            .map(|(k, note)| Note {
                role: format!("note:{k}"),
                text: note.text.clone(),
            })
            .collect(),
    }
}

/// "its label is the type, the name, the keys joined by `,` and the comment,
/// separated by single spaces, leaving out what is absent".
pub fn attribute_label(a: &crate::structure::Attribute) -> String {
    let mut parts = vec![a.kind.clone(), a.name.clone()];
    if !a.keys.is_empty() {
        parts.push(a.keys.join(","));
    }
    if let Some(c) = &a.comment {
        parts.push(c.clone());
    }
    parts.join(" ")
}

fn er_view(e: &ErDiagram) -> View {
    let at = |id: &str| {
        e.entities
            .iter()
            .position(|k| k.id == id)
            .unwrap_or(usize::MAX)
    };
    View {
        prefix: "e",
        dir: e.direction,
        kinds: &["entity", "attribute", "relationship"],
        boxes: e
            .entities
            .iter()
            .map(|x| Item {
                role: format!("entity:{}", x.id),
                label: x.label.clone(),
                parent: None,
                container: false,
                bar: false,
                rows: x
                    .attributes
                    .iter()
                    .enumerate()
                    .map(|(k, a)| Row {
                        role: format!("attribute:{}:{k}", x.id),
                        label: attribute_label(a),
                    })
                    .collect(),
            })
            .collect(),
        links: e
            .relationships
            .iter()
            .enumerate()
            .map(|(k, r)| Link {
                role: format!("relationship:{k}"),
                from: at(&r.from),
                to: at(&r.to),
                label: r.label.clone(),
            })
            .collect(),
        notes: Vec::new(),
    }
}

impl View {
    fn ok(&self) -> Result<(), String> {
        let n = self.boxes.len();
        let bad = self.links.iter().any(|l| l.from >= n || l.to >= n)
            || self.boxes.iter().any(|b| b.parent.is_some_and(|p| p >= n));
        if bad {
            return Err(
                "the structure names a class, state or entity that it does not list".to_owned(),
            );
        }
        Ok(())
    }

    /// The boxes around a box, innermost first. Stops if the structure nests a box
    /// in itself.
    fn around(&self, i: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = self.boxes[i].parent;
        while let Some(p) = at {
            if p == i || out.contains(&p) || p >= self.boxes.len() {
                break;
            }
            out.push(p);
            at = self.boxes[p].parent;
        }
        out
    }

    /// The view as a flowchart, for what `FlowGraph` says about cycles: a container
    /// is a subgraph, so a link that ends at a composite state stands for a link to
    /// every state inside it (the first round's reading).
    fn graph(&self) -> Flowchart {
        let children = |p: usize, containers: bool| -> Vec<String> {
            self.boxes
                .iter()
                .filter(|b| b.parent == Some(p) && b.container == containers)
                .map(|b| b.role.clone())
                .collect()
        };
        Flowchart {
            direction: self.dir,
            nodes: self
                .boxes
                .iter()
                .filter(|b| !b.container)
                .map(|b| Node {
                    id: b.role.clone(),
                    label: String::new(),
                    shape: Shape::Rect,
                    classes: Vec::new(),
                    style: Styles::new(),
                })
                .collect(),
            edges: self
                .links
                .iter()
                .map(|l| Edge {
                    from: self.boxes[l.from].role.clone(),
                    to: self.boxes[l.to].role.clone(),
                    label: None,
                    line: Line::Normal,
                    start: End::None,
                    end: End::Arrow,
                    length: 1,
                    style: Styles::new(),
                })
                .collect(),
            subgraphs: self
                .boxes
                .iter()
                .enumerate()
                .filter(|(_, b)| b.container)
                .map(|(i, b)| Subgraph {
                    id: b.role.clone(),
                    title: String::new(),
                    direction: None,
                    nodes: children(i, false),
                    subgraphs: children(i, true),
                })
                .collect(),
        }
    }

    /// The links the direction rule speaks about.
    fn directed(&self) -> Vec<usize> {
        if self.ok().is_err() {
            return Vec::new();
        }
        let f = self.graph();
        let g = FlowGraph::new(&f);
        (0..self.links.len()).filter(|&k| g.directed(k)).collect()
    }
}

/// The areas that say something about a diagram with this structure.
pub fn applicable(d: &Diagram) -> Vec<String> {
    let Some(v) = view(d) else {
        return Vec::new();
    };
    let mut out = vec!["file", "roles", "labels", "same"];
    if !v.links.is_empty() {
        out.push("connect");
    }
    let has_rows = v.boxes.iter().any(|b| !b.rows.is_empty());
    let nested = v.boxes.iter().any(|b| b.parent.is_some());
    if has_rows || nested {
        out.push("children");
    }
    if nested {
        out.push("contain");
    }
    if v.boxes.len() + v.notes.len() > 1 {
        out.push("overlap");
    }
    if !v.directed().is_empty() {
        out.push("direction");
    }
    if has_rows || v.boxes.iter().any(|b| !b.label.is_empty()) {
        out.push("size");
    }
    match d {
        Diagram::Class(c) => {
            if has_rows {
                out.push("members");
            }
            if !c.classes.is_empty() {
                out.push("style");
            }
            if !c.relations.is_empty() {
                out.push("ends");
            }
            if c.relations.iter().any(|r| r.line == MessageLine::Dotted) {
                out.push("lines");
            }
            if c.notes.iter().any(|n| n.of.is_some()) {
                out.push("notes");
            }
            if c.relations
                .iter()
                .any(|r| r.from_cardinality.is_some() || r.to_cardinality.is_some())
            {
                out.push("cardinality");
            }
        }
        Diagram::State(s) => {
            if s.states.iter().any(|st| st.kind != StateKind::Composite) {
                out.push("shapes");
            }
            if !s.notes.is_empty() {
                out.push("notes");
            }
            if s.states.iter().any(|st| !st.descriptions.is_empty()) {
                out.push("descriptions");
            }
        }
        Diagram::Er(e) => {
            if has_rows {
                out.push("attributes");
            }
            if !e.relationships.is_empty() {
                out.push("ends");
            }
            if e.relationships.iter().any(|r| !r.identifying) {
                out.push("lines");
            }
        }
        _ => {}
    }
    out.into_iter()
        .map(|k| format!("{}-{k}", v.prefix))
        .collect()
}

pub fn check(area: &str, diagram: &Diagram, d: &Drawn, fonts: &Fonts) -> Result<(), String> {
    let v = view(diagram).ok_or("not a class, state or ER diagram")?;
    v.ok()?;
    let rule = area
        .strip_prefix(v.prefix)
        .and_then(|a| a.strip_prefix('-'))
        .ok_or_else(|| format!("no such area {area}"))?;
    match (rule, diagram) {
        ("file", _) => super::flow::file(d, v.kinds),
        ("roles", _) => roles(&v, d),
        ("labels", _) => labels(&v, d),
        ("connect", _) => connect(&v, d),
        ("children", _) => children(&v, d),
        ("overlap", _) => overlap(&v, d),
        ("contain", _) => contain(&v, d),
        ("direction", _) => direction(&v, d),
        ("size", _) => size(&v, d, fonts),
        ("members" | "attributes", _) => rows(&v, d),
        ("style", Diagram::Class(c)) => class_style(c, d),
        ("ends", Diagram::Class(c)) => class_ends(c, d),
        ("lines", Diagram::Class(c)) => class_lines(c, d),
        ("notes", Diagram::Class(c)) => class_notes(c, d),
        ("cardinality", Diagram::Class(c)) => class_cardinality(c, d),
        ("shapes", Diagram::State(s)) => state_shapes(s, d),
        ("notes", Diagram::State(s)) => state_notes(s, d),
        ("descriptions", Diagram::State(s)) => state_descriptions(s, d),
        ("ends", Diagram::Er(e)) => er_ends(e, d),
        ("lines", Diagram::Er(e)) => er_lines(e, d),
        _ => Err(format!("no such area {area}")),
    }
}

fn kind_name(k: ElementKind) -> &'static str {
    match k {
        ElementKind::Edge => "an edge",
        _ => "a shape",
    }
}

/// One element for each role the structure gives, of the right kind, and no role
/// the structure does not give.
fn roles(v: &View, d: &Drawn) -> Result<(), String> {
    let mut wanted: Vec<(&str, ElementKind)> = Vec::new();
    for b in &v.boxes {
        wanted.push((&b.role, ElementKind::Shape));
        wanted.extend(b.rows.iter().map(|r| (r.role.as_str(), ElementKind::Shape)));
    }
    wanted.extend(v.links.iter().map(|l| (l.role.as_str(), ElementKind::Edge)));
    wanted.extend(
        v.notes
            .iter()
            .map(|n| (n.role.as_str(), ElementKind::Shape)),
    );
    for (role, kind) in &wanted {
        let e = d.one(role)?;
        if e.kind != *kind {
            return Err(format!("{role} is not {}", kind_name(*kind)));
        }
    }
    for role in d.roles.keys() {
        if !role.starts_with("part:") && !wanted.iter().any(|(w, _)| w == role) {
            return Err(format!("{role}: the structure has no such thing"));
        }
    }
    Ok(())
}

fn labels(v: &View, d: &Drawn) -> Result<(), String> {
    let shown = |role: &str, wanted: &str| -> Result<(), String> {
        let e = d.one(role)?;
        if !shows(e, wanted) {
            return Err(format!("{role} shows {:?}, not {wanted:?}", e.label));
        }
        Ok(())
    };
    for b in &v.boxes {
        shown(&b.role, &b.label)?;
        for r in &b.rows {
            shown(&r.role, &r.label)?;
        }
    }
    for l in &v.links {
        let e = d.one(&l.role)?;
        // The label is the link's own, or a label cell that is its child and is not
        // a part (a cardinality).
        let cells: Vec<&Element> = d
            .page
            .children(&e.id)
            .filter(|c| role_of(c).is_none_or(|r| !r.starts_with("part:")))
            .collect();
        let wanted = l.label.as_deref().unwrap_or("");
        let found = if wanted.is_empty() {
            shows(e, "") && cells.iter().all(|c| shows(c, ""))
        } else {
            shows(e, wanted) || cells.iter().any(|c| shows(c, wanted))
        };
        if !found {
            return Err(format!("{} shows {:?}, not {wanted:?}", l.role, e.label));
        }
    }
    // Reading: a note shows its text (the contract gives a note a role and no label).
    for n in &v.notes {
        shown(&n.role, &n.text)?;
    }
    Ok(())
}

fn connect(v: &View, d: &Drawn) -> Result<(), String> {
    for l in &v.links {
        let e = d.one(&l.role)?;
        for (end, at, what) in [(l.from, &e.source, "source"), (l.to, &e.target, "target")] {
            let wanted = &v.boxes[end].role;
            let shape = d.one(wanted)?;
            if at.as_deref() != Some(shape.id.as_str()) {
                let got = at
                    .as_deref()
                    .and_then(|id| d.page.get(id))
                    .and_then(role_of)
                    .unwrap_or("nothing");
                return Err(format!("the {what} of {} is {got}, not {wanted}", l.role));
            }
        }
    }
    Ok(())
}

fn children(v: &View, d: &Drawn) -> Result<(), String> {
    for b in &v.boxes {
        let own = d.one(&b.role)?;
        for r in &b.rows {
            if d.one(&r.role)?.parent.as_deref() != Some(own.id.as_str()) {
                return Err(format!("{} is not a child of {}", r.role, b.role));
            }
        }
        match b.parent {
            Some(p) => {
                let parent = d.one(&v.boxes[p].role)?;
                if own.parent.as_deref() != Some(parent.id.as_str()) {
                    return Err(format!("{} is not a child of {}", b.role, v.boxes[p].role));
                }
            }
            // What is in no container is on the layer.
            None => {
                if own.parent != d.layer {
                    return Err(format!(
                        "{} is in no container and not on the layer",
                        b.role
                    ));
                }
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

/// "No two boxes of classes, states, entities, namespaces or notes overlap, unless
/// one contains the other." and "two containers overlap only when one is inside the
/// other."
///
/// Reading: "contains" in the first sentence is of the boxes as drawn; "inside" in
/// the second is of the structure, as for a flowchart's subgraphs.
fn overlap(v: &View, d: &Drawn) -> Result<(), String> {
    let mut all: Vec<(&str, Rect, Option<usize>)> = Vec::new();
    for (i, b) in v.boxes.iter().enumerate() {
        all.push((&b.role, d.rect(&b.role)?, Some(i)));
    }
    for n in &v.notes {
        all.push((&n.role, d.rect(&n.role)?, None));
    }
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let (a, b) = (&all[i], &all[j]);
            if !overlaps(a.1, b.1) {
                continue;
            }
            if !within(a.1, b.1) && !within(b.1, a.1) {
                return Err(format!(
                    "{} ({}) and {} ({}) overlap and neither contains the other",
                    a.0,
                    show(a.1),
                    b.0,
                    show(b.1)
                ));
            }
            if let (Some(p), Some(q)) = (a.2, b.2) {
                let both = v.boxes[p].container && v.boxes[q].container;
                if both && !v.around(p).contains(&q) && !v.around(q).contains(&p) {
                    return Err(format!(
                        "{} ({}) and {} ({}) overlap and neither is inside the other",
                        a.0,
                        show(a.1),
                        b.0,
                        show(b.1)
                    ));
                }
            }
        }
    }
    Ok(())
}

/// "A namespace's box contains its classes, a composite's box its states".
fn contain(v: &View, d: &Drawn) -> Result<(), String> {
    for (i, b) in v.boxes.iter().enumerate() {
        let inner = d.rect(&b.role)?;
        for p in v.around(i) {
            let outer = d.rect(&v.boxes[p].role)?;
            if !within(inner, outer) {
                return Err(format!(
                    "{} ({}) does not contain {} ({})",
                    v.boxes[p].role,
                    show(outer),
                    b.role,
                    show(inner)
                ));
            }
        }
    }
    Ok(())
}

/// How far `to` is past `from` in a direction: for `TB` the top of `to` less the
/// bottom of `from`.
fn gap(dir: Direction, from: Rect, to: Rect) -> f64 {
    match dir {
        Direction::TB => to.y - from.bottom(),
        Direction::BT => from.y - to.bottom(),
        Direction::LR => to.x - from.right(),
        Direction::RL => from.x - to.right(),
    }
}

fn direction(v: &View, d: &Drawn) -> Result<(), String> {
    for k in v.directed() {
        let l = &v.links[k];
        let (from, to) = (&v.boxes[l.from].role, &v.boxes[l.to].role);
        let (a, b) = (d.rect(from)?, d.rect(to)?);
        if gap(v.dir, a, b) < -EPS {
            return Err(format!(
                "{} from {from} ({}) to {to} ({}) does not point {:?}, the diagram's direction",
                l.role,
                show(a),
                show(b),
                v.dir
            ));
        }
    }
    Ok(())
}

/// The width an element's label needs: its widest line set in the element's own
/// font, or where the style wraps text its widest word.
fn need(e: &Element, fonts: &Fonts) -> f64 {
    let bits = e.style.f64("fontStyle").unwrap_or(0.0) as u32;
    let style = TextStyle {
        size: e.style.f64("fontSize").unwrap_or(12.0),
        bold: bits & 1 != 0,
        italic: bits & 2 != 0,
    };
    let wraps = e.style.get("whiteSpace") == Some("wrap");
    let text = texts(e).pop().unwrap_or_default();
    let mut out: f64 = 0.0;
    for line in text.split('\n') {
        let pieces: Vec<&str> = if wraps {
            line.split_whitespace().collect()
        } else {
            vec![line]
        };
        for p in pieces {
            out = out.max(fonts.layout(p, &style, None).width);
        }
    }
    out
}

/// "A box is at least as wide as its label and as each of its members or attributes
/// needs." One unit of slack, as for a flowchart's nodes.
///
/// Reading: a fork and a join are bars ("filled bars at least four times as long as
/// thick, lying across the diagram's direction"), not boxes that hold a label; in
/// `LR` a bar as wide as its label would be a block. They are not measured here.
fn size(v: &View, d: &Drawn, fonts: &Fonts) -> Result<(), String> {
    for b in v.boxes.iter().filter(|b| !b.bar) {
        let e = d.one(&b.role)?;
        let w = d.rect(&b.role)?.width;
        let own = need(e, fonts);
        if w < own - 1.0 {
            return Err(format!(
                "{} is {w:.0} wide; its label {:?} needs {own:.0}",
                b.role, b.label
            ));
        }
        for r in &b.rows {
            let row = need(d.one(&r.role)?, fonts);
            if w < row - 1.0 {
                return Err(format!(
                    "{} is {w:.0} wide; {} ({:?}) needs {row:.0}",
                    b.role, r.role, r.label
                ));
            }
        }
    }
    Ok(())
}

/// "The members lie inside their class's box below its label, in the order
/// attributes then methods, each group in source order, one below the other without
/// overlapping." and the same of an entity's attributes, in source order.
///
/// Reading: "below its label" is below the lines of the label, set at the top of the
/// box in the box's font size.
fn rows(v: &View, d: &Drawn) -> Result<(), String> {
    for b in &v.boxes {
        if b.rows.is_empty() {
            continue;
        }
        let e = d.one(&b.role)?;
        let outer = d.rect(&b.role)?;
        let text = texts(e).pop().unwrap_or_default();
        let label = text.split('\n').count() as f64 * e.style.f64("fontSize").unwrap_or(12.0);
        let mut last: Option<(&str, Rect)> = None;
        for r in &b.rows {
            let at = d.rect(&r.role)?;
            if !within(at, outer) {
                return Err(format!(
                    "{} ({}) is not inside {} ({})",
                    r.role,
                    show(at),
                    b.role,
                    show(outer)
                ));
            }
            if at.y < outer.y + label - 1.0 {
                return Err(format!(
                    "{} begins {:.0} below the top of {}, whose label needs {label:.0}",
                    r.role,
                    at.y - outer.y,
                    b.role
                ));
            }
            if let Some((before, above)) = last {
                if at.y < above.bottom() - EPS {
                    return Err(format!(
                        "{} ({}) is not below {before} ({})",
                        r.role,
                        show(at),
                        show(above)
                    ));
                }
            }
            last = Some((&r.role, at));
        }
    }
    Ok(())
}

fn has_shape(e: &Element, name: &str) -> bool {
    e.style.has_token(name) || e.style.get("shape") == Some(name)
}

/// "The box reads as a class in draw.io: a `swimlane` whose members are its
/// children. An `abstract` member is italic (`fontStyle` bit 2), a `static` one
/// underlined (bit 4)."
fn class_style(c: &ClassDiagram, d: &Drawn) -> Result<(), String> {
    for k in &c.classes {
        let role = format!("class:{}", k.id);
        let e = d.one(&role)?;
        if !has_shape(e, "swimlane") {
            return Err(format!("{role} is not a swimlane: {}", e.style));
        }
        for (m, member) in k.members.iter().enumerate() {
            let Some(classifier) = member.classifier else {
                continue;
            };
            let role = format!("member:{}:{m}", k.id);
            let e = d.one(&role)?;
            let bits = e.style.f64("fontStyle").unwrap_or(0.0) as u32;
            let (bit, what) = match classifier {
                Classifier::Abstract => (2, "abstract and not italic"),
                Classifier::Static => (4, "static and not underlined"),
            };
            if bits & bit == 0 {
                return Err(format!("{role} is {what}: fontStyle is {bits}"));
            }
        }
    }
    Ok(())
}

/// "Ends: `extension` is `block` with fill off ..., `composition` `diamondThin` or
/// `diamond` with fill on, `aggregation` the same with fill off, `dependency`
/// `open`, `lollipop` `oval` with fill off, `none` `none`; the `from` end is
/// `startArrow`, the `to` end `endArrow`."
fn class_ends(c: &ClassDiagram, d: &Drawn) -> Result<(), String> {
    for (k, r) in c.relations.iter().enumerate() {
        let role = format!("relation:{k}");
        let e = d.one(&role)?;
        // draw.io draws an arrow at the end of an edge that names none, and fills an
        // arrow whose fill is not turned off.
        for (key, fill, end, default) in [
            ("startArrow", "startFill", r.from_end, "none"),
            ("endArrow", "endFill", r.to_end, "classic"),
        ] {
            let got = e.style.get(key).unwrap_or(default);
            let filled = e.style.get(fill) != Some("0");
            let diamond = got == "diamondThin" || got == "diamond";
            let ok = match end {
                RelationEnd::None => got == "none",
                RelationEnd::Extension => got == "block" && !filled,
                RelationEnd::Composition => diamond && filled,
                RelationEnd::Aggregation => diamond && !filled,
                RelationEnd::Dependency => got == "open",
                RelationEnd::Lollipop => got == "oval" && !filled,
            };
            if !ok {
                return Err(format!(
                    "{role}: {key} is {got}, {}, for the end {end:?}",
                    if filled { "filled" } else { "not filled" }
                ));
            }
        }
    }
    Ok(())
}

fn class_lines(c: &ClassDiagram, d: &Drawn) -> Result<(), String> {
    for (k, r) in c.relations.iter().enumerate() {
        let role = format!("relation:{k}");
        let e = d.one(&role)?;
        if r.line == MessageLine::Dotted && !e.style.flag("dashed", false) {
            return Err(format!("{role} is dotted and has no dashed=1: {}", e.style));
        }
    }
    Ok(())
}

/// The elements that carry a `part:` role.
fn parts<'a>(d: &'a Drawn, role: &str) -> Vec<&'a Element> {
    d.roles
        .get(role)
        .map(|ids| ids.iter().filter_map(|id| d.page.get(id)).collect())
        .unwrap_or_default()
}

/// "A note for a class lies outside every class box and is joined to its class by a
/// `part:note:<index>` edge."
fn class_notes(c: &ClassDiagram, d: &Drawn) -> Result<(), String> {
    for (k, note) in c.notes.iter().enumerate() {
        let Some(of) = &note.of else { continue };
        let role = format!("note:{k}");
        let e = d.one(&role)?;
        let at = d.rect(&role)?;
        for class in &c.classes {
            let other = format!("class:{}", class.id);
            let r = d.rect(&other)?;
            if overlaps(at, r) {
                return Err(format!(
                    "{role} ({}) is not outside {other} ({})",
                    show(at),
                    show(r)
                ));
            }
        }
        let target = d.one(&format!("class:{of}"))?;
        let part = format!("part:{role}");
        let joined = parts(d, &part).iter().any(|p| {
            let ends = (p.source.as_deref(), p.target.as_deref());
            p.kind == ElementKind::Edge
                && (ends == (Some(e.id.as_str()), Some(target.id.as_str()))
                    || ends == (Some(target.id.as_str()), Some(e.id.as_str())))
        });
        if !joined {
            return Err(format!("no {part} edge joins {role} and class:{of}"));
        }
    }
    Ok(())
}

/// Roles: "Everything else generated (..., a cardinality's text, ...) carries
/// `part:<owner role>`."
///
/// Reading: a cardinality is generated, so an element with the role
/// `part:relation:<index>` shows each one a relation has.
fn class_cardinality(c: &ClassDiagram, d: &Drawn) -> Result<(), String> {
    for (k, r) in c.relations.iter().enumerate() {
        let part = format!("part:relation:{k}");
        for text in [&r.from_cardinality, &r.to_cardinality]
            .into_iter()
            .flatten()
        {
            if !parts(d, &part).iter().any(|p| shows(p, text)) {
                return Err(format!("no {part} element shows the cardinality {text:?}"));
            }
        }
    }
    Ok(())
}

fn filled(e: &Element) -> bool {
    e.style.get("fillColor") != Some("none")
}

/// "A `start` state is a filled `ellipse` as wide as tall; an `end` state is as wide
/// as tall and drawn as a ring around a filled circle (`ellipse;shape=endState` or
/// two ellipses); a `choice` is a `rhombus`; a `fork` and a `join` are filled bars
/// at least four times as long as thick, lying across the diagram's direction (wide
/// for `TB` and `BT`); a `state` is `rounded=1`."
///
/// Reading: "filled" is a fill that is not `none`. The second ellipse of an end
/// state is a `part:state:<id>` ellipse inside the first.
fn state_shapes(s: &StateDiagram, d: &Drawn) -> Result<(), String> {
    let vertical = matches!(s.direction, Direction::TB | Direction::BT);
    for st in &s.states {
        let role = format!("state:{}", st.id);
        let e = d.one(&role)?;
        let r = d.rect(&role)?;
        let square = (r.width - r.height).abs() <= 0.5;
        let size = format!("{:.1} wide and {:.1} tall", r.width, r.height);
        match st.kind {
            StateKind::Start => {
                if !has_shape(e, "ellipse") {
                    return Err(format!(
                        "{role} is a start state and no ellipse: {}",
                        e.style
                    ));
                }
                if !filled(e) {
                    return Err(format!(
                        "{role} is a start state and is not filled: {}",
                        e.style
                    ));
                }
                if !square {
                    return Err(format!("{role} is a start state, {size}"));
                }
            }
            StateKind::End => {
                if !square {
                    return Err(format!("{role} is an end state, {size}"));
                }
                let ring = e.style.has_token("ellipse") && e.style.get("shape") == Some("endState");
                let two = has_shape(e, "ellipse")
                    && parts(d, &format!("part:{role}")).iter().any(|p| {
                        p.kind == ElementKind::Shape
                            && has_shape(p, "ellipse")
                            && filled(p)
                            && d.bounds(p).is_some_and(|inner| {
                                within(inner, r) && inner.width < r.width - EPS
                            })
                    });
                if !ring && !two {
                    return Err(format!(
                        "{role} is an end state and neither ellipse;shape=endState nor two ellipses: {}",
                        e.style
                    ));
                }
            }
            StateKind::Choice => {
                if !has_shape(e, "rhombus") {
                    return Err(format!("{role} is a choice and no rhombus: {}", e.style));
                }
            }
            StateKind::Fork | StateKind::Join => {
                if !filled(e) {
                    return Err(format!("{role} is a bar and is not filled: {}", e.style));
                }
                let (long, thick) = if vertical {
                    (r.width, r.height)
                } else {
                    (r.height, r.width)
                };
                if long < 4.0 * thick - EPS {
                    return Err(format!(
                        "{role} is a bar {size} in a diagram that runs {:?}",
                        s.direction
                    ));
                }
            }
            StateKind::State => {
                if e.style.get("rounded") != Some("1") {
                    return Err(format!(
                        "{role} is a state and has no rounded=1: {}",
                        e.style
                    ));
                }
            }
            StateKind::Composite => {}
        }
    }
    Ok(())
}

/// "A note lies wholly on its side of its state (`left`: its right edge is left of
/// the state's left edge) and does not overlap any state."
///
/// Reading: a composite state whose box contains the note is not overlapped by it
/// ("unless one contains the other").
fn state_notes(s: &StateDiagram, d: &Drawn) -> Result<(), String> {
    for (k, note) in s.notes.iter().enumerate() {
        let role = format!("note:{k}");
        let at = d.rect(&role)?;
        let own = d.rect(&format!("state:{}", note.state))?;
        let ok = match note.placement {
            Side::Left => at.right() <= own.x + EPS,
            Side::Right => at.x >= own.right() - EPS,
        };
        if !ok {
            return Err(format!(
                "{role} ({}) is not wholly {:?} of state:{} ({})",
                show(at),
                note.placement,
                note.state,
                show(own)
            ));
        }
        for st in &s.states {
            let other = format!("state:{}", st.id);
            let r = d.rect(&other)?;
            let around = st.kind == StateKind::Composite && within(at, r);
            if overlaps(at, r) && !around {
                return Err(format!(
                    "{role} ({}) overlaps {other} ({})",
                    show(at),
                    show(r)
                ));
            }
        }
    }
    Ok(())
}

/// Roles: "Everything else generated (..., a state's descriptions) carries
/// `part:<owner role>`."
///
/// Ruled at first contact (2026-12-26): a state's descriptions are shown by
/// `part:state:<id>` elements, either one element per description or one element
/// whose label holds the descriptions in order, one per line; either way each
/// description is a whole line of such an element's label, and the order of the lines
/// (or of the elements from the top) is the order of `descriptions`.
///
/// So the lines of the state's `part:` elements, taken from the top element down, hold
/// the lines of the descriptions in order. Other lines may stand between them.
fn state_descriptions(s: &StateDiagram, d: &Drawn) -> Result<(), String> {
    for st in s.states.iter().filter(|st| !st.descriptions.is_empty()) {
        let part = format!("part:state:{}", st.id);
        let mut shown: Vec<(f64, f64, String)> = parts(d, &part)
            .into_iter()
            .filter_map(|e| {
                let text = texts(e).pop().unwrap_or_default();
                let at = d.bounds(e)?;
                (!text.is_empty()).then_some((at.y, at.x, text))
            })
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let lines: Vec<&str> = shown
            .iter()
            .flat_map(|(_, _, t)| t.split('\n'))
            .map(str::trim)
            .collect();
        let mut from = 0;
        for text in &st.descriptions {
            for want in text.split('\n').map(str::trim) {
                match lines[from..].iter().position(|l| *l == want) {
                    Some(at) => from += at + 1,
                    None if lines.contains(&want) => {
                        return Err(format!(
                            "{part}: the description line {want:?} is out of order; the lines shown are {lines:?}, the descriptions {:?}",
                            st.descriptions
                        ));
                    }
                    None => {
                        return Err(format!(
                            "no {part} element shows the description {text:?} as a whole line; the lines shown are {lines:?}"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// "Ends, `startArrow` beside `from` and `endArrow` beside `to`: `exactly_one` is
/// `ERmandOne`, `zero_or_one` `ERzeroToOne`, `one_or_more` `ERoneToMany`,
/// `zero_or_more` `ERzeroToMany`."
fn er_ends(e: &ErDiagram, d: &Drawn) -> Result<(), String> {
    let name = |c: Cardinality| match c {
        Cardinality::ExactlyOne => "ERmandOne",
        Cardinality::ZeroOrOne => "ERzeroToOne",
        Cardinality::OneOrMore => "ERoneToMany",
        Cardinality::ZeroOrMore => "ERzeroToMany",
    };
    for (k, r) in e.relationships.iter().enumerate() {
        let role = format!("relationship:{k}");
        let el = d.one(&role)?;
        for (key, c) in [
            ("startArrow", r.from_cardinality),
            ("endArrow", r.to_cardinality),
        ] {
            let got = el.style.get(key).unwrap_or("");
            if got != name(c) {
                return Err(format!(
                    "{role}: {key} is {got:?}, not {} for {c:?}",
                    name(c)
                ));
            }
        }
    }
    Ok(())
}

/// "A relationship that is not identifying has `dashed=1`."
fn er_lines(e: &ErDiagram, d: &Drawn) -> Result<(), String> {
    for (k, r) in e.relationships.iter().enumerate() {
        let role = format!("relationship:{k}");
        let el = d.one(&role)?;
        if !r.identifying && !el.style.flag("dashed", false) {
            return Err(format!(
                "{role} is not identifying and has no dashed=1: {}",
                el.style
            ));
        }
    }
    Ok(())
}
