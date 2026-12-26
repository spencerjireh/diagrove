//! The reference stub's layout of class, state and ER diagrams: the flowchart stub's
//! layered placement (`flowlayout::place`) with boxes sized for their rows, notes set
//! beside the diagram, and the styles 06 ("Roles (third round)", "Layout (third
//! round)") names. Written for this crate only; it keeps the rules and nothing more.

use super::fault::Faulty;
use super::flowlayout::place;
use super::page::{edge, shape, Out};
use crate::structure::{
    Cardinality, ClassDiagram, Classifier, Direction, Edge, End, ErDiagram, Flowchart, Line,
    MemberKind, MessageLine, Node, RelationEnd, Shape, Side, StateDiagram, StateKind, Styles,
    Subgraph,
};
use diagrove_geom::Rect;
use diagrove_text::{Fonts, TextStyle};

const ROW: f64 = 20.0;
const LINE: f64 = 16.0;

fn width(fonts: &Fonts, text: &str, bold: bool, italic: bool) -> f64 {
    let style = TextStyle {
        size: 12.0,
        bold,
        italic,
    };
    text.split('\n')
        .map(|l| fonts.layout(l, &style, None).width)
        .fold(0.0, f64::max)
}

fn lines(text: &str) -> f64 {
    text.split('\n').count() as f64
}

/// What is placed: nodes with their sizes, containers, and the edges that rank them.
#[derive(Default)]
struct Graph {
    nodes: Vec<(String, f64, f64)>,
    subs: Vec<Subgraph>,
    titles: Vec<f64>,
    edges: Vec<(String, String)>,
}

struct Placed {
    nodes: Vec<Rect>,
    subs: Vec<Rect>,
    /// The right edge and the bottom of everything placed.
    right: f64,
    bottom: f64,
}

impl Graph {
    fn place(&self, dir: Direction) -> Placed {
        let f = Flowchart {
            direction: dir,
            nodes: self
                .nodes
                .iter()
                .map(|(id, _, _)| Node {
                    id: id.clone(),
                    label: String::new(),
                    shape: Shape::Rect,
                    classes: Vec::new(),
                    style: Styles::new(),
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|(from, to)| Edge {
                    from: from.clone(),
                    to: to.clone(),
                    label: None,
                    line: Line::Normal,
                    start: End::None,
                    end: End::Arrow,
                    length: 1,
                    style: Styles::new(),
                })
                .collect(),
            subgraphs: self.subs.clone(),
        };
        let sizes = self.nodes.iter().map(|(_, w, h)| (*w, *h)).collect();
        let (allotted, subs) = place(&f, sizes, self.titles.clone(), dir);
        // A node keeps its own size, in the middle of what it is allotted.
        let nodes: Vec<Rect> = allotted
            .iter()
            .zip(&self.nodes)
            .map(|(r, (_, w, h))| {
                Rect::new(
                    r.x + (r.width - w) / 2.0,
                    r.y + (r.height - h) / 2.0,
                    *w,
                    *h,
                )
            })
            .collect();
        let all = nodes.iter().chain(&subs);
        Placed {
            right: all.clone().map(|r| r.right()).fold(0.0, f64::max),
            bottom: all.map(|r| r.bottom()).fold(0.0, f64::max),
            nodes,
            subs,
        }
    }
}

fn relative(r: Rect, origin: Option<Rect>) -> Rect {
    match origin {
        Some(o) => Rect::new(r.x - o.x, r.y - o.y, r.width, r.height),
        None => r,
    }
}

fn bent(dir: Direction, fault: Faulty, ignored: &str, reversed: &str) -> Direction {
    if fault.on(ignored) {
        return Direction::TB;
    }
    if fault.on(reversed) {
        return match dir {
            Direction::TB => Direction::BT,
            Direction::BT => Direction::TB,
            Direction::LR => Direction::RL,
            Direction::RL => Direction::LR,
        };
    }
    dir
}

/// A box with a header and rows under it (a class, an entity): the header's height
/// and the box's size.
struct Rows {
    header: f64,
    w: f64,
    h: f64,
}

fn rows(fonts: &Fonts, label: &str, texts: &[(String, bool)], extra: f64, narrow: bool) -> Rows {
    let header = 8.0 + lines(label) * LINE;
    let mut w = width(fonts, label, true, false);
    for (t, italic) in texts {
        w = w.max(width(fonts, t, false, *italic) + 8.0);
    }
    let mut w = (w + 24.0).max(80.0);
    if narrow {
        w = (w - 24.0) / 2.0;
    }
    let body = texts.len() as f64 * ROW + extra;
    Rows {
        header,
        w,
        h: header + body.max(10.0),
    }
}

pub fn class(c: &ClassDiagram, fonts: &Fonts, fault: Faulty, out: &mut Out) {
    let label_of = |k: &crate::structure::Class| {
        let mut parts: Vec<String> = Vec::new();
        if !fault.on("cl-annotations-not-shown") {
            for a in &k.annotations {
                parts.push(if fault.on("cl-annotation-angles") {
                    format!("<<{a}>>")
                } else {
                    format!("\u{ab}{a}\u{bb}")
                });
            }
        }
        parts.push(k.label.clone());
        parts.join("\n")
    };
    let member_text = |m: &crate::structure::Member| match &m.visibility {
        Some(v) if !fault.on("cl-member-label-no-visibility") => format!("{v}{}", m.text),
        _ => m.text.clone(),
    };
    let mut g = Graph::default();
    let mut boxes = Vec::new();
    for k in &c.classes {
        let texts: Vec<(String, bool)> = k
            .members
            .iter()
            .map(|m| (member_text(m), m.classifier == Some(Classifier::Abstract)))
            .collect();
        let both = k.members.iter().any(|m| m.kind == MemberKind::Attribute)
            && k.members.iter().any(|m| m.kind == MemberKind::Method);
        let r = rows(
            fonts,
            &label_of(k),
            &texts,
            if both { 8.0 } else { 0.0 },
            fault.on("cl-box-narrow"),
        );
        g.nodes.push((k.id.clone(), r.w, r.h));
        boxes.push(r);
    }
    for ns in &c.namespaces {
        g.titles.push(width(fonts, &ns.id, false, false) + 24.0);
        g.subs.push(Subgraph {
            id: format!("namespace {}", ns.id),
            title: ns.id.clone(),
            direction: None,
            nodes: ns.classes.clone(),
            subgraphs: Vec::new(),
        });
    }
    for r in &c.relations {
        g.edges.push((r.from.clone(), r.to.clone()));
    }
    let dir = bent(
        c.direction,
        fault,
        "cl-direction-ignored",
        "cl-direction-reversed",
    );
    let mut p = g.place(dir);
    if fault.on("cl-classes-overlap") && p.nodes.len() > 1 {
        let first = p.nodes[0];
        for r in p.nodes.iter_mut().skip(1) {
            r.x = first.x + 10.0;
            r.y = first.y + 10.0;
        }
    }
    if fault.on("cl-namespace-too-small") {
        for r in &mut p.subs {
            r.width /= 2.0;
            r.height /= 2.0;
        }
    }
    let ns_of = |k: &crate::structure::Class| {
        k.namespace
            .as_ref()
            .and_then(|n| c.namespaces.iter().position(|x| &x.id == n))
    };
    for (j, ns) in c.namespaces.iter().enumerate() {
        out.push(shape(
            &format!("ns-{j}"),
            None,
            &format!("namespace:{}", ns.id),
            if fault.on("cl-namespace-label-missing") {
                ""
            } else {
                &ns.id
            },
            "rounded=0;fillColor=none;verticalAlign=top;container=1;collapsible=0;",
            p.subs[j],
        ));
    }
    for (i, k) in c.classes.iter().enumerate() {
        let r = p.nodes[i];
        let parent = ns_of(k).filter(|_| !fault.on("cl-classes-on-layer"));
        let style = format!(
            "{}fontStyle=1;align=center;verticalAlign=top;startSize={};container=1;collapsible=0;",
            if fault.on("cl-not-swimlane") {
                "rounded=0;"
            } else {
                "swimlane;"
            },
            boxes[i].header
        );
        let mut el = shape(
            &format!("class-{i}"),
            parent.map(|j| format!("ns-{j}")),
            &format!("class:{}", k.id),
            &label_of(k),
            &style,
            relative(r, parent.map(|j| p.subs[j])),
        );
        if fault.on("th-role-missing") && i + 1 == c.classes.len() {
            el.metadata.clear();
        }
        out.push(el);
        // Attributes, then methods, each in source order.
        let mut order: Vec<usize> = (0..k.members.len()).collect();
        let first = if fault.on("cl-methods-first") {
            MemberKind::Method
        } else {
            MemberKind::Attribute
        };
        order.sort_by_key(|&m| k.members[m].kind != first);
        let attributes = k
            .members
            .iter()
            .filter(|m| m.kind == MemberKind::Attribute)
            .count();
        let mut y = if fault.on("cl-members-over-label") {
            0.0
        } else {
            boxes[i].header
        };
        for (place, &m) in order.iter().enumerate() {
            let member = &k.members[m];
            if place == attributes && place > 0 && !fault.on("cl-methods-first") {
                out.push(shape(
                    &format!("class-{i}-rule"),
                    Some(format!("class-{i}")),
                    &format!("part:class:{}", k.id),
                    "",
                    "line;strokeWidth=1;fillColor=none;",
                    Rect::new(0.0, y, r.width, 8.0),
                ));
                y += 8.0;
            }
            let mut bits = 0;
            if member.classifier == Some(Classifier::Abstract)
                && !fault.on("cl-abstract-not-italic")
            {
                bits |= 2;
            }
            if member.classifier == Some(Classifier::Static)
                && !fault.on("cl-static-not-underlined")
            {
                bits |= 4;
            }
            let index = if fault.on("cl-member-index-by-place") {
                place
            } else {
                m
            };
            let on_layer = fault.on("cl-members-on-layer");
            let at = Rect::new(0.0, y, r.width, ROW);
            out.push(shape(
                &format!("class-{i}-m{m}"),
                if on_layer {
                    None
                } else {
                    Some(format!("class-{i}"))
                },
                &format!("member:{}:{index}", k.id),
                &member_text(member),
                &format!("text;align=left;verticalAlign=middle;spacingLeft=4;fontStyle={bits};"),
                if on_layer {
                    Rect::new(r.x, r.y + y, r.width, ROW)
                } else {
                    at
                },
            ));
            if !fault.on("cl-members-stacked") {
                y += ROW;
            }
        }
    }
    if fault.on("th-role-twice") {
        if let Some(k) = c.classes.first() {
            out.push(shape(
                "class-again",
                None,
                &format!("class:{}", k.id),
                "",
                "rounded=0;",
                Rect::new(-300.0, -300.0, 20.0, 20.0),
            ));
        }
    }
    let id_of = |id: &str| {
        c.classes
            .iter()
            .position(|k| k.id == id)
            .map(|i| format!("class-{i}"))
    };
    for (k, r) in c.relations.iter().enumerate() {
        let arrow = |e: RelationEnd| -> (&str, Option<u8>) {
            match e {
                RelationEnd::None => ("none", None),
                RelationEnd::Extension if fault.on("cl-extension-filled") => ("block", Some(1)),
                RelationEnd::Extension => ("block", Some(0)),
                RelationEnd::Composition if fault.on("cl-composition-hollow") => {
                    ("diamondThin", Some(0))
                }
                RelationEnd::Composition => ("diamondThin", Some(1)),
                RelationEnd::Aggregation if fault.on("cl-aggregation-filled") => {
                    ("diamondThin", Some(1))
                }
                RelationEnd::Aggregation => ("diamondThin", Some(0)),
                RelationEnd::Dependency if fault.on("cl-dependency-classic") => ("classic", None),
                RelationEnd::Dependency => ("open", None),
                RelationEnd::Lollipop if fault.on("cl-lollipop-filled") => ("oval", Some(1)),
                RelationEnd::Lollipop => ("oval", Some(0)),
            }
        };
        let (mut a, mut b) = (r.from_end, r.to_end);
        if fault.on("cl-file-ends-swapped") {
            std::mem::swap(&mut a, &mut b);
        }
        let mut style = String::from("rounded=0;");
        let (name, fill) = arrow(a);
        style += &format!("startArrow={name};");
        if let Some(f) = fill {
            style += &format!("startFill={f};");
        }
        let (name, fill) = arrow(b);
        if !(b == RelationEnd::None && fault.on("cl-none-end-default")) {
            style += &format!("endArrow={name};");
        }
        if let Some(f) = fill {
            style += &format!("endFill={f};");
        }
        if r.line == MessageLine::Dotted && !fault.on("cl-dotted-not-dashed") {
            style += "dashed=1;";
        }
        let label = match &r.label {
            Some(l) if !fault.on("cl-relation-label-missing") => l.as_str(),
            _ => "",
        };
        let (mut source, mut target) = (id_of(&r.from), id_of(&r.to));
        if fault.on("cl-relation-reversed") {
            std::mem::swap(&mut source, &mut target);
        }
        if fault.on("cl-relation-unconnected") {
            target = None;
        }
        out.push(edge(
            &format!("rel-{k}"),
            &format!("relation:{k}"),
            label,
            &style,
            source,
            target,
        ));
        if fault.on("cl-cardinality-not-shown") {
            continue;
        }
        for (end, text, of) in [
            ("from", &r.from_cardinality, &r.from),
            ("to", &r.to_cardinality, &r.to),
        ] {
            let (Some(text), Some(i)) = (text, c.classes.iter().position(|x| &x.id == of)) else {
                continue;
            };
            let at = p.nodes[i];
            out.push(shape(
                &format!("rel-{k}-{end}"),
                None,
                &format!("part:relation:{k}"),
                text,
                "text;fontSize=10;",
                Rect::new(
                    at.x,
                    at.bottom() + 2.0,
                    width(fonts, text, false, false) + 6.0,
                    14.0,
                ),
            ));
        }
    }
    // Notes stand in a column to the right of everything.
    let mut y = 0.0;
    for (k, note) in c.notes.iter().enumerate() {
        let w = width(fonts, &note.text, false, false) + 24.0;
        let h = lines(&note.text) * LINE + 16.0;
        let target = note.of.as_ref().and_then(|id| id_of(id));
        let mut at = Rect::new(p.right + 40.0, y, w, h);
        if fault.on("cl-note-over-class") {
            if let Some(i) = note
                .of
                .as_ref()
                .and_then(|id| c.classes.iter().position(|x| &x.id == id))
            {
                at = Rect::new(p.nodes[i].x + 4.0, p.nodes[i].y + 4.0, w, h);
            }
        }
        out.push(shape(
            &format!("note-{k}"),
            None,
            &format!("note:{k}"),
            if fault.on("cl-note-text-missing") {
                ""
            } else {
                &note.text
            },
            "shape=note;size=10;align=left;spacingLeft=4;spacingRight=4;spacingTop=2;spacingBottom=2;",
            at,
        ));
        y += h + 20.0;
        if let Some(target) = target.filter(|_| !fault.on("cl-note-not-joined")) {
            out.push(edge(
                &format!("note-{k}-link"),
                &format!("part:note:{k}"),
                "",
                "endArrow=none;startArrow=none;dashed=1;",
                Some(format!("note-{k}")),
                Some(target),
            ));
        }
    }
}

pub fn state(s: &StateDiagram, fonts: &Fonts, fault: Faulty, out: &mut Out) {
    let vertical = matches!(s.direction, Direction::TB | Direction::BT);
    let composite = |st: &crate::structure::State| st.kind == StateKind::Composite;
    let shown = |st: &crate::structure::State| {
        if fault.on("st-file-label-is-id") {
            st.id.clone()
        } else {
            st.label.clone()
        }
    };
    let mut g = Graph::default();
    // The node of each state that is not a composite, and the container of each
    // that is.
    let mut node_of = vec![usize::MAX; s.states.len()];
    let mut sub_of = vec![usize::MAX; s.states.len()];
    for (i, st) in s.states.iter().enumerate() {
        if composite(st) {
            sub_of[i] = g.subs.len();
            g.titles.push(width(fonts, &shown(st), false, false) + 24.0);
            g.subs.push(Subgraph {
                id: st.id.clone(),
                title: st.label.clone(),
                direction: None,
                nodes: Vec::new(),
                subgraphs: Vec::new(),
            });
            continue;
        }
        let (w, h) = match st.kind {
            StateKind::Start if fault.on("st-start-oval") => (30.0, 20.0),
            StateKind::End if fault.on("st-end-oval") => (30.0, 20.0),
            StateKind::Start | StateKind::End => (20.0, 20.0),
            StateKind::Choice => (40.0, 40.0),
            StateKind::Fork | StateKind::Join => {
                let long = if fault.on("st-bar-short") { 24.0 } else { 80.0 };
                if vertical != fault.on("st-bar-along") {
                    (long, 8.0)
                } else {
                    (8.0, long)
                }
            }
            _ => {
                let mut w = width(fonts, &shown(st), false, false);
                for d in &st.descriptions {
                    w = w.max(width(fonts, d, false, false));
                }
                let mut w = (w + 24.0).max(50.0);
                if fault.on("st-box-narrow") {
                    w = (w - 24.0) / 2.0;
                }
                let rows =
                    lines(&shown(st)) + st.descriptions.iter().map(|d| lines(d)).sum::<f64>();
                (w, (rows * LINE + 16.0).max(36.0))
            }
        };
        node_of[i] = g.nodes.len();
        g.nodes.push((st.id.clone(), w, h));
    }
    let index = |id: &str| s.states.iter().position(|x| x.id == id);
    for (i, st) in s.states.iter().enumerate() {
        let Some(p) = st.parent.as_deref().and_then(index) else {
            continue;
        };
        if sub_of[p] == usize::MAX {
            continue;
        }
        if composite(st) {
            g.subs[sub_of[p]].subgraphs.push(st.id.clone());
        } else {
            g.subs[sub_of[p]].nodes.push(st.id.clone());
        }
        let _ = i;
    }
    for t in &s.transitions {
        g.edges.push((t.from.clone(), t.to.clone()));
    }
    let dir = bent(
        s.direction,
        fault,
        "st-direction-ignored",
        "st-direction-reversed",
    );
    let mut p = g.place(dir);
    if fault.on("st-states-overlap") && p.nodes.len() > 1 {
        let first = p.nodes[0];
        for r in p.nodes.iter_mut().skip(1) {
            r.x = first.x + 5.0;
            r.y = first.y + 5.0;
        }
    }
    if fault.on("st-composite-too-small") {
        for r in &mut p.subs {
            r.width /= 2.0;
            r.height /= 2.0;
        }
    }
    let rect_of = |i: usize| {
        if sub_of[i] != usize::MAX {
            p.subs[sub_of[i]]
        } else {
            p.nodes[node_of[i]]
        }
    };
    // A parent before its children: composites first, in the order of the states.
    let mut order: Vec<usize> = (0..s.states.len()).collect();
    order.sort_by_key(|&i| !composite(&s.states[i]));
    for i in order {
        let st = &s.states[i];
        let r = rect_of(i);
        let parent = st
            .parent
            .as_deref()
            .and_then(index)
            .filter(|&q| sub_of[q] != usize::MAX && !fault.on("st-children-on-layer"));
        let black = "fillColor=#000000;strokeColor=#000000;";
        let style = match st.kind {
            StateKind::Composite => {
                "rounded=1;fillColor=none;verticalAlign=top;container=1;collapsible=0;".to_owned()
            }
            StateKind::Start if fault.on("st-start-not-ellipse") => format!("rounded=0;{black}"),
            StateKind::Start if fault.on("st-start-hollow") => "ellipse;fillColor=none;".to_owned(),
            StateKind::Start => format!("ellipse;{black}"),
            StateKind::End if fault.on("st-end-plain") => format!("ellipse;{black}"),
            StateKind::End => format!("ellipse;shape=endState;{black}"),
            StateKind::Choice if fault.on("st-choice-not-rhombus") => "rounded=0;".to_owned(),
            StateKind::Choice => "rhombus;".to_owned(),
            StateKind::Fork | StateKind::Join if fault.on("st-bar-hollow") => {
                "rounded=0;fillColor=none;".to_owned()
            }
            StateKind::Fork | StateKind::Join => format!("rounded=0;{black}"),
            StateKind::State if fault.on("st-state-not-rounded") => {
                "rounded=0;verticalAlign=top;".to_owned()
            }
            StateKind::State => "rounded=1;verticalAlign=top;".to_owned(),
        };
        let mut el = shape(
            &format!("state-{i}"),
            parent.map(|q| format!("state-{q}")),
            &format!("state:{}", st.id),
            &shown(st),
            &style,
            relative(r, parent.map(rect_of)),
        );
        if fault.on("th-role-missing") && i + 1 == s.states.len() {
            el.metadata.clear();
        }
        out.push(el);
        if fault.on("st-descriptions-not-shown") {
            continue;
        }
        let mut y = 8.0 + lines(&shown(st)) * LINE;
        let mut texts: Vec<&String> = st.descriptions.iter().collect();
        if fault.on("st-descriptions-reversed") {
            texts.reverse();
        }
        if fault.on("st-description-last-missing") && texts.len() > 1 {
            texts.pop();
        }
        for (k, d) in texts.into_iter().enumerate() {
            let h = lines(d) * LINE;
            out.push(shape(
                &format!("state-{i}-d{k}"),
                Some(format!("state-{i}")),
                &format!("part:state:{}", st.id),
                d,
                "text;align=center;verticalAlign=middle;",
                Rect::new(0.0, y, r.width, h),
            ));
            y += h;
        }
    }
    if fault.on("th-role-twice") {
        if let Some(st) = s.states.first() {
            out.push(shape(
                "state-again",
                None,
                &format!("state:{}", st.id),
                "",
                "rounded=0;",
                Rect::new(-300.0, -300.0, 20.0, 20.0),
            ));
        }
    }
    let id_of = |id: &str| index(id).map(|i| format!("state-{i}"));
    for (k, t) in s.transitions.iter().enumerate() {
        let label = match &t.label {
            Some(l) if !fault.on("st-transition-label-missing") => l.as_str(),
            _ => "",
        };
        out.push(edge(
            &format!("transition-{k}"),
            &format!("transition:{k}"),
            label,
            "rounded=1;endArrow=classic;startArrow=none;",
            id_of(&t.from),
            if fault.on("st-transition-unconnected") {
                None
            } else {
                id_of(&t.to)
            },
        ));
    }
    // Notes stand in a column on their side of everything.
    let (mut left_y, mut right_y) = (0.0, 0.0);
    for (k, note) in s.notes.iter().enumerate() {
        let w = width(fonts, &note.text, false, false) + 24.0;
        let h = lines(&note.text) * LINE + 16.0;
        let on_left = (note.placement == Side::Left) != fault.on("st-note-wrong-side");
        let mut at = if on_left {
            left_y += h + 20.0;
            Rect::new(-w - 40.0, left_y - h - 20.0, w, h)
        } else {
            right_y += h + 20.0;
            Rect::new(p.right + 40.0, right_y - h - 20.0, w, h)
        };
        if fault.on("st-note-over-state") {
            // Still on its side of its own state, and on top of another.
            let own = index(&note.state);
            let other = (0..s.states.len())
                .filter(|&i| Some(i) != own && node_of[i] != usize::MAX)
                .map(rect_of)
                .find(|r| match own.map(rect_of) {
                    Some(o) if note.placement == Side::Left => r.x + w <= o.x,
                    Some(o) => r.x >= o.right(),
                    None => true,
                });
            if let Some(o) = other {
                at = Rect::new(o.x, o.y, w.min(o.width.max(10.0)), h);
            }
        }
        out.push(shape(
            &format!("note-{k}"),
            None,
            &format!("note:{k}"),
            if fault.on("st-note-text-missing") {
                ""
            } else {
                &note.text
            },
            "shape=note;size=10;align=left;spacing=4;spacingLeft=4;",
            at,
        ));
        if let Some(target) = id_of(&note.state) {
            out.push(edge(
                &format!("note-{k}-link"),
                &format!("part:note:{k}"),
                "",
                "endArrow=none;startArrow=none;dashed=1;",
                Some(format!("note-{k}")),
                Some(target),
            ));
        }
    }
    let _ = p.bottom;
}

pub fn er(e: &ErDiagram, fonts: &Fonts, fault: Faulty, out: &mut Out) {
    let text_of = |a: &crate::structure::Attribute| {
        let mut parts = vec![a.kind.clone(), a.name.clone()];
        if !a.keys.is_empty() && !fault.on("er-attribute-label-no-keys") {
            parts.push(a.keys.join(if fault.on("er-keys-spaced") {
                ", "
            } else {
                ","
            }));
        }
        if let Some(c) = &a.comment {
            if !fault.on("er-attribute-label-no-comment") {
                parts.push(c.clone());
            }
        }
        parts.join(" ")
    };
    let shown = |x: &crate::structure::Entity| {
        if fault.on("er-file-label-is-id") {
            x.id.clone()
        } else {
            x.label.clone()
        }
    };
    let mut g = Graph::default();
    let mut boxes = Vec::new();
    for x in &e.entities {
        let texts: Vec<(String, bool)> = x.attributes.iter().map(|a| (text_of(a), false)).collect();
        let r = rows(fonts, &shown(x), &texts, 0.0, fault.on("er-box-narrow"));
        g.nodes.push((x.id.clone(), r.w, r.h));
        boxes.push(r);
    }
    for r in &e.relationships {
        g.edges.push((r.from.clone(), r.to.clone()));
    }
    let dir = bent(
        e.direction,
        fault,
        "er-direction-ignored",
        "er-direction-reversed",
    );
    let mut p = g.place(dir);
    if fault.on("er-entities-overlap") && p.nodes.len() > 1 {
        let first = p.nodes[0];
        for r in p.nodes.iter_mut().skip(1) {
            r.x = first.x + 10.0;
            r.y = first.y + 10.0;
        }
    }
    for (i, x) in e.entities.iter().enumerate() {
        let r = p.nodes[i];
        let mut el = shape(
            &format!("entity-{i}"),
            None,
            &format!("entity:{}", x.id),
            &shown(x),
            &format!(
                "swimlane;fontStyle=1;align=center;verticalAlign=top;startSize={};container=1;collapsible=0;",
                boxes[i].header
            ),
            r,
        );
        if fault.on("th-role-missing") && i + 1 == e.entities.len() {
            el.metadata.clear();
        }
        out.push(el);
        let n = x.attributes.len();
        for (k, a) in x.attributes.iter().enumerate() {
            let place = if fault.on("er-attributes-reversed") {
                n - 1 - k
            } else if fault.on("er-attributes-stacked") {
                0
            } else {
                k
            };
            let top = if fault.on("er-attributes-over-label") {
                0.0
            } else {
                boxes[i].header
            };
            let y = top + place as f64 * ROW;
            let on_layer = fault.on("er-attributes-on-layer");
            out.push(shape(
                &format!("entity-{i}-a{k}"),
                if on_layer {
                    None
                } else {
                    Some(format!("entity-{i}"))
                },
                &format!("attribute:{}:{k}", x.id),
                &text_of(a),
                "text;align=left;verticalAlign=middle;spacingLeft=4;",
                if on_layer {
                    Rect::new(r.x, r.y + y, r.width, ROW)
                } else {
                    Rect::new(0.0, y, r.width, ROW)
                },
            ));
        }
    }
    if fault.on("th-role-twice") {
        if let Some(x) = e.entities.first() {
            out.push(shape(
                "entity-again",
                None,
                &format!("entity:{}", x.id),
                "",
                "rounded=0;",
                Rect::new(-300.0, -300.0, 20.0, 20.0),
            ));
        }
    }
    let id_of = |id: &str| {
        e.entities
            .iter()
            .position(|x| x.id == id)
            .map(|i| format!("entity-{i}"))
    };
    for (k, r) in e.relationships.iter().enumerate() {
        let arrow = |c: Cardinality| match c {
            Cardinality::ExactlyOne if fault.on("er-one-is-plain") => "ERone",
            Cardinality::ExactlyOne => "ERmandOne",
            Cardinality::ZeroOrOne => "ERzeroToOne",
            Cardinality::OneOrMore => "ERoneToMany",
            Cardinality::ZeroOrMore if fault.on("er-zero-many-is-one-many") => "ERoneToMany",
            Cardinality::ZeroOrMore => "ERzeroToMany",
        };
        let (mut a, mut b) = (r.from_cardinality, r.to_cardinality);
        if fault.on("er-file-ends-swapped") {
            std::mem::swap(&mut a, &mut b);
        }
        let mut style = format!(
            "rounded=0;startArrow={};endArrow={};startFill=0;endFill=0;",
            arrow(a),
            arrow(b)
        );
        if !r.identifying && !fault.on("er-not-dashed") {
            style += "dashed=1;";
        }
        let label = match &r.label {
            Some(l) if !fault.on("er-relationship-label-missing") => l.as_str(),
            _ => "",
        };
        out.push(edge(
            &format!("relationship-{k}"),
            &format!("relationship:{k}"),
            label,
            &style,
            id_of(&r.from),
            if fault.on("er-relationship-unconnected") {
                None
            } else {
                id_of(&r.to)
            },
        ));
    }
}
