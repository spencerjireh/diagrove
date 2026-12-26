//! The class diagram as a page (06, "Roles (third round)" and "Layout (third
//! round)"): every class a `swimlane` sized from its texts with its members as
//! children, every namespace a container, every relation connected to its ends,
//! placed by the compound layered layout.

use std::collections::HashMap;

use diagrove_geom::Rect;
use diagrove_graphlayout::compound::{self, Cluster, End, Graph, Options};
use diagrove_model::{ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};

use super::shared::{beside_end, edge_geometry, edge_line, inside, new_page, on_page, LAYER};
use crate::flowchart::draw::{apply_styles, direction, element, up};
use crate::structure::{
    Class, ClassBox, Classifier, Error, Member, MemberKind, Relation, RelationEnd, RelationLine,
};

const HEAD_FONT: f64 = 14.0;
const FONT: f64 = 12.0;
const CARDINALITY_FONT: f64 = 11.0;
/// The compartment of a class without members.
const EMPTY_BODY: f64 = 12.0;
/// The line between attributes and methods.
const DIVIDER: f64 = 8.0;

/// The label of a class's box: its annotations, each on a line, then its label.
pub(super) fn head_label(class: &ClassBox) -> String {
    let mut out = String::new();
    for a in &class.annotations {
        out.push('\u{ab}');
        out.push_str(a);
        out.push_str("\u{bb}\n");
    }
    out.push_str(&class.label);
    out
}

/// A member as it is shown.
pub(super) fn member_label(member: &Member) -> String {
    match &member.visibility {
        Some(v) => format!("{v}{}", member.text),
        None => member.text.clone(),
    }
}

/// A class's box measured: its size, the height of its head, and each member's row
/// (index in `members`, top below the head, height) in the order drawn.
struct Sized {
    width: f64,
    height: f64,
    head: f64,
    /// What lifts the label to the middle of the head: a plain label is placed from
    /// the top of the box.
    head_spacing: f64,
    rows: Vec<(usize, f64, f64)>,
    /// The top of the line between attributes and methods.
    divider: Option<f64>,
}

fn size(class: &ClassBox, fonts: &Fonts) -> Sized {
    let bold = TextStyle {
        size: HEAD_FONT,
        bold: true,
        italic: false,
    };
    let label = fonts.layout(&head_label(class), &bold, None);
    let head = up(label.height + 12.0).max(28.0);
    let mut width: f64 = (label.width + 24.0).max(80.0);
    let mut rows = Vec::with_capacity(class.members.len());
    let mut y = 0.0;
    let mut divider = None;
    let attributes = class
        .members
        .iter()
        .filter(|m| m.kind == MemberKind::Attribute)
        .count();
    for kind in [MemberKind::Attribute, MemberKind::Method] {
        if kind == MemberKind::Method && attributes > 0 && attributes < class.members.len() {
            divider = Some(y);
            y += DIVIDER;
        }
        for (i, member) in class.members.iter().enumerate() {
            if member.kind != kind {
                continue;
            }
            let style = TextStyle {
                size: FONT,
                bold: false,
                italic: member.classifier == Some(Classifier::Abstract),
            };
            let text = fonts.layout(&member_label(member), &style, None);
            let row = up(text.height + 8.0).max(22.0);
            width = width.max(text.width + 20.0);
            rows.push((i, y, row));
            y += row;
        }
    }
    if class.members.is_empty() {
        y = EMPTY_BODY;
    }
    Sized {
        width: up(width),
        height: head + y,
        head,
        head_spacing: ((head - label.height) / 2.0 - 7.0).round(),
        rows,
        divider,
    }
}

fn arrow(end: RelationEnd) -> (&'static str, &'static str, &'static str) {
    // The arrow, its fill and its size.
    match end {
        RelationEnd::None => ("none", "0", "6"),
        RelationEnd::Extension => ("block", "0", "14"),
        RelationEnd::Composition => ("diamondThin", "1", "18"),
        RelationEnd::Aggregation => ("diamondThin", "0", "18"),
        RelationEnd::Dependency => ("open", "0", "10"),
        RelationEnd::Lollipop => ("oval", "0", "10"),
    }
}

fn relation_style(r: &Relation) -> Style {
    let (start, start_fill, start_size) = arrow(r.from_end);
    let (end, end_fill, end_size) = arrow(r.to_end);
    let mut style = Style::parse(&format!(
        "html=0;rounded=1;endArrow={end};startArrow={start};endFill={end_fill};\
         startFill={start_fill};endSize={end_size};startSize={start_size};strokeColor=#333333;\
         strokeWidth=1;fontColor=#333333;fontSize={FONT};labelBackgroundColor=#e8e8e8;"
    ));
    if r.line == RelationLine::Dotted {
        style.set("dashed", "1");
    }
    style
}

pub(super) fn layout(d: &Class, fonts: &Fonts) -> Result<Page, Error> {
    let small = TextStyle {
        size: FONT,
        bold: false,
        italic: false,
    };
    let tiny = TextStyle {
        size: CARDINALITY_FONT,
        bold: false,
        italic: false,
    };
    let title = TextStyle {
        size: HEAD_FONT,
        bold: true,
        italic: false,
    };

    // Who is who. The first of two with one id counts.
    let mut class_at: HashMap<&str, usize> = HashMap::new();
    for (i, c) in d.classes.iter().enumerate() {
        class_at.entry(c.id.as_str()).or_insert(i);
    }
    let mut namespace_at: HashMap<&str, usize> = HashMap::new();
    for (i, n) in d.namespaces.iter().enumerate() {
        namespace_at.entry(n.id.as_str()).or_insert(i);
    }
    let cluster_of: Vec<Option<usize>> = d
        .classes
        .iter()
        .map(|c| {
            c.namespace
                .as_deref()
                .and_then(|n| namespace_at.get(n).copied())
        })
        .collect();

    let sizes: Vec<Sized> = d.classes.iter().map(|c| size(c, fonts)).collect();
    let mut nodes: Vec<compound::Node> = sizes
        .iter()
        .zip(&cluster_of)
        .map(|(s, &cluster)| compound::Node {
            width: s.width,
            height: s.height,
            cluster,
        })
        .collect();
    let first_note = nodes.len();
    for note in &d.notes {
        let text = fonts.layout(&note.text, &small, None);
        nodes.push(compound::Node {
            width: up(text.width + 28.0).max(40.0),
            height: up(text.height + 16.0).max(30.0),
            cluster: None,
        });
    }
    // A namespace without classes keeps its room with a box that is not drawn.
    let mut filled = vec![false; d.namespaces.len()];
    for &c in cluster_of.iter().flatten() {
        filled[c] = true;
    }
    for (n, _) in filled.iter().enumerate().filter(|(_, f)| !**f) {
        nodes.push(compound::Node {
            width: 80.0,
            height: 30.0,
            cluster: Some(n),
        });
    }
    let clusters: Vec<Cluster> = d
        .namespaces
        .iter()
        .map(|n| {
            let t = fonts.layout(&n.id, &title, None);
            Cluster {
                parent: None,
                direction: None,
                padding: 20.0,
                title: (up(t.width + 24.0), up(t.height + 8.0)),
            }
        })
        .collect();

    // The relations that can be placed, then the notes' links.
    let mut placed: Vec<usize> = Vec::new();
    let mut edges: Vec<compound::Edge> = Vec::new();
    for (i, r) in d.relations.iter().enumerate() {
        let (Some(&a), Some(&b)) = (class_at.get(r.from.as_str()), class_at.get(r.to.as_str()))
        else {
            continue;
        };
        let label = r
            .label
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let l = fonts.layout(t, &small, None);
                (up(l.width + 8.0), up(l.height + 4.0))
            });
        placed.push(i);
        edges.push(compound::Edge {
            source: End::Node(a),
            target: End::Node(b),
            min_len: 1,
            label,
        });
    }
    let first_link = edges.len();
    let mut linked: Vec<(usize, usize)> = Vec::new();
    for (i, note) in d.notes.iter().enumerate() {
        let Some(&c) = note.for_class.as_deref().and_then(|id| class_at.get(id)) else {
            continue;
        };
        linked.push((i, c));
        edges.push(compound::Edge {
            source: End::Node(c),
            target: End::Node(first_note + i),
            min_len: 1,
            label: None,
        });
    }
    let graph = Graph {
        direction: direction(d.direction),
        options: Options::default(),
        nodes,
        clusters,
        edges,
    };
    let place = compound::layout(&graph);

    let mut page = new_page();
    let namespace_id = |n: usize| format!("namespace-{n}");
    let class_id = |c: usize| format!("class-{c}");
    let note_id = |n: usize| format!("note-{n}");

    for (n, namespace) in d.namespaces.iter().enumerate() {
        let mut e = element(
            namespace_id(n),
            LAYER,
            ElementKind::Shape,
            format!("namespace:{}", namespace.id),
        );
        e.label = namespace.id.clone();
        e.style = Style::parse(&format!(
            "rounded=0;html=0;container=1;collapsible=0;recursiveResize=0;verticalAlign=top;\
             fillColor=none;strokeColor=#9370DB;fontColor=#333333;fontStyle=1;\
             fontSize={HEAD_FONT};"
        ));
        e.geometry = Some(inside(on_page(place.clusters[n]), None));
        page.push(e);
    }

    for (c, class) in d.classes.iter().enumerate() {
        let s = &sizes[c];
        let at = on_page(place.nodes[c]);
        let (parent, origin) = match cluster_of[c] {
            Some(n) => (namespace_id(n), Some(on_page(place.clusters[n]))),
            None => (LAYER.to_owned(), None),
        };
        let role = format!("class:{}", class.id);
        let mut e = element(class_id(c), &parent, ElementKind::Shape, role.clone());
        e.label = head_label(class);
        let mut style = Style::parse(&format!(
            "swimlane;fontStyle=1;align=center;verticalAlign=top;spacingTop={};childLayout=stackLayout;\
             horizontal=1;startSize={};horizontalStack=0;resizeParent=1;resizeParentMax=0;\
             resizeLast=0;collapsible=0;marginBottom=0;html=0;fillColor=#ECECFF;\
             swimlaneFillColor=#ffffff;strokeColor=#9370DB;fontColor=#333333;\
             fontSize={HEAD_FONT};",
            s.head_spacing, s.head
        ));
        apply_styles(&mut style, &class.style, false);
        let font_color = style.get("fontColor").unwrap_or("#333333").to_owned();
        let stroke = style.get("strokeColor").unwrap_or("#9370DB").to_owned();
        e.style = style;
        e.geometry = Some(inside(at, origin));
        page.push(e);

        let row = |y: f64, height: f64| Geometry {
            x: 0.0,
            y: s.head + y,
            width: at.width,
            height,
            ..Geometry::default()
        };
        let mut divider_done = s.divider.is_none();
        for &(i, y, height) in &s.rows {
            let member = &class.members[i];
            if !divider_done && member.kind == MemberKind::Method {
                divider_done = true;
                let mut line = element(
                    format!("divider-{c}"),
                    &class_id(c),
                    ElementKind::Shape,
                    format!("part:{role}"),
                );
                line.style = Style::parse(&format!(
                    "line;strokeWidth=1;fillColor=none;align=left;verticalAlign=middle;\
                     spacingTop=-1;spacingLeft=3;spacingRight=3;rotatable=0;\
                     labelPosition=right;points=[];portConstraint=eastwest;html=0;\
                     strokeColor={stroke};"
                ));
                line.geometry = Some(row(s.divider.unwrap_or(0.0), DIVIDER));
                page.push(line);
            }
            let mut m = element(
                format!("member-{c}-{i}"),
                &class_id(c),
                ElementKind::Shape,
                format!("member:{}:{i}", class.id),
            );
            m.label = member_label(member);
            let font_style = match member.classifier {
                Some(Classifier::Abstract) => 2,
                Some(Classifier::Static) => 4,
                None => 0,
            };
            m.style = Style::parse(&format!(
                "text;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;\
                 spacingLeft=6;spacingRight=6;overflow=hidden;rotatable=0;\
                 points=[[0,0.5],[1,0.5]];portConstraint=eastwest;html=0;fontStyle={font_style};\
                 fontColor={font_color};fontSize={FONT};"
            ));
            m.geometry = Some(row(y, height));
            page.push(m);
        }
    }

    for (n, note) in d.notes.iter().enumerate() {
        let mut e = element(note_id(n), LAYER, ElementKind::Shape, format!("note:{n}"));
        e.label = note.text.clone();
        e.style = Style::parse(&format!(
            "shape=note;size=10;html=0;align=left;verticalAlign=middle;spacingLeft=8;\
             spacingRight=14;fillColor=#fff5ad;strokeColor=#aaaa33;fontColor=#333333;\
             fontSize={FONT};"
        ));
        e.geometry = Some(inside(on_page(place.nodes[first_note + n]), None));
        page.push(e);
    }

    for (k, &i) in placed.iter().enumerate() {
        let r = &d.relations[i];
        let (End::Node(a), End::Node(b)) = (graph.edges[k].source, graph.edges[k].target) else {
            continue;
        };
        let role = format!("relation:{i}");
        let id = format!("relation-{i}");
        let mut e = element(id.clone(), LAYER, ElementKind::Edge, role.clone());
        e.source = Some(class_id(a));
        e.target = Some(class_id(b));
        e.style = relation_style(r);
        let label = r.label.as_deref().filter(|t| !t.trim().is_empty());
        if let Some(text) = label {
            e.label = text.to_owned();
        }
        e.geometry = Some(edge_geometry(
            &place.edges[k],
            on_page(place.nodes[a]),
            on_page(place.nodes[b]),
            label.is_some(),
        ));
        page.push(e);
        let mut line = edge_line(
            &place.edges[k],
            on_page(place.nodes[a]),
            on_page(place.nodes[b]),
        );
        for (end, text) in [("from", &r.from_cardinality), ("to", &r.to_cardinality)] {
            if end == "to" {
                line.reverse();
            }
            let Some(text) = text.as_deref().filter(|t| !t.is_empty()) else {
                continue;
            };
            let measured = fonts.layout(text, &tiny, None);
            let at = beside_end(&line, up(measured.width + 4.0), up(measured.height + 2.0));
            let mut c = element(
                format!("{id}-{end}"),
                LAYER,
                ElementKind::Shape,
                format!("part:{role}"),
            );
            c.label = text.to_owned();
            c.connectable = false;
            c.style = Style::parse(&format!(
                "text;html=0;align=center;verticalAlign=middle;strokeColor=none;fillColor=none;\
                 fontColor=#333333;fontSize={CARDINALITY_FONT};"
            ));
            c.geometry = Some(inside(at, None));
            page.push(c);
        }
    }

    for (k, &(n, c)) in linked.iter().enumerate() {
        let mut e = element(
            format!("note-link-{n}"),
            LAYER,
            ElementKind::Edge,
            format!("part:note:{n}"),
        );
        e.source = Some(note_id(n));
        e.target = Some(class_id(c));
        e.style = Style::parse(
            "html=0;rounded=1;endArrow=none;startArrow=none;dashed=1;strokeColor=#aaaa33;\
             strokeWidth=1;",
        );
        // The layout ran the link from the class to the note.
        let mut route = place.edges[first_link + k].clone();
        route.points.reverse();
        let note: Rect = on_page(place.nodes[first_note + n]);
        e.geometry = Some(edge_geometry(&route, note, on_page(place.nodes[c]), false));
        page.push(e);
    }
    Ok(page)
}
