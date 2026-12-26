//! The ER diagram as a page (06, "Roles (third round)" and "Layout (third round)"):
//! every entity a box sized from its texts with its attributes as children, every
//! relationship connected to its ends, placed by the compound layered layout.

use std::collections::HashMap;

use diagrove_graphlayout::compound::{self, End, Graph, Options};
use diagrove_model::{ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};

use crate::class::shared::{edge_geometry, inside, new_page, on_page, LAYER};
use crate::flowchart::draw::{apply_styles, direction, element, up};
use crate::structure::{Attribute, Cardinality, Entity, Er, Error, Relationship};

const HEAD_FONT: f64 = 14.0;
const FONT: f64 = 12.0;

/// An attribute as it is shown: its type, name, keys and comment.
pub(super) fn attribute_label(a: &Attribute) -> String {
    let mut out = format!("{} {}", a.ty, a.name);
    if !a.keys.is_empty() {
        out.push(' ');
        out.push_str(&a.keys.join(","));
    }
    if let Some(comment) = &a.comment {
        out.push(' ');
        out.push_str(comment);
    }
    out
}

/// An entity's box measured: its size, the height of its head and each attribute's
/// row (top below the head, height).
struct Sized {
    width: f64,
    height: f64,
    head: f64,
    /// What lifts the label to the middle of the head: a plain label is placed from
    /// the top of the box.
    head_spacing: f64,
    rows: Vec<(f64, f64)>,
}

fn size(entity: &Entity, fonts: &Fonts) -> Sized {
    let bold = TextStyle {
        size: HEAD_FONT,
        bold: true,
        italic: false,
    };
    let plain = TextStyle {
        size: FONT,
        bold: false,
        italic: false,
    };
    let label = fonts.layout(&entity.label, &bold, None);
    let mut width: f64 = (label.width + 24.0).max(80.0);
    let head = if entity.attributes.is_empty() {
        up(label.height + 20.0).max(38.0)
    } else {
        up(label.height + 12.0).max(28.0)
    };
    let mut rows = Vec::with_capacity(entity.attributes.len());
    let mut y = 0.0;
    for a in &entity.attributes {
        let text = fonts.layout(&attribute_label(a), &plain, None);
        let row = up(text.height + 8.0).max(22.0);
        width = width.max(text.width + 20.0);
        rows.push((y, row));
        y += row;
    }
    Sized {
        width: up(width),
        height: head + y,
        head,
        head_spacing: ((head - label.height) / 2.0 - 7.0).round(),
        rows,
    }
}

fn arrow(c: Cardinality) -> &'static str {
    match c {
        Cardinality::ExactlyOne => "ERmandOne",
        Cardinality::ZeroOrOne => "ERzeroToOne",
        Cardinality::OneOrMore => "ERoneToMany",
        Cardinality::ZeroOrMore => "ERzeroToMany",
    }
}

fn relationship_style(r: &Relationship) -> Style {
    let mut style = Style::parse(&format!(
        "html=0;rounded=1;endArrow={};startArrow={};endFill=0;startFill=0;endSize=10;\
         startSize=10;strokeColor=#333333;strokeWidth=1;fontColor=#333333;fontSize={FONT};\
         labelBackgroundColor=#e8e8e8;",
        arrow(r.to_cardinality),
        arrow(r.from_cardinality),
    ));
    if !r.identifying {
        style.set("dashed", "1");
    }
    style
}

pub(super) fn layout(d: &Er, fonts: &Fonts) -> Result<Page, Error> {
    let small = TextStyle {
        size: FONT,
        bold: false,
        italic: false,
    };
    // The first of two with one id counts.
    let mut entity_at: HashMap<&str, usize> = HashMap::new();
    for (i, e) in d.entities.iter().enumerate() {
        entity_at.entry(e.id.as_str()).or_insert(i);
    }
    let sizes: Vec<Sized> = d.entities.iter().map(|e| size(e, fonts)).collect();
    let nodes: Vec<compound::Node> = sizes
        .iter()
        .map(|s| compound::Node {
            width: s.width,
            height: s.height,
            cluster: None,
        })
        .collect();
    let mut placed: Vec<usize> = Vec::new();
    let mut edges: Vec<compound::Edge> = Vec::new();
    for (i, r) in d.relationships.iter().enumerate() {
        let (Some(&a), Some(&b)) = (entity_at.get(r.from.as_str()), entity_at.get(r.to.as_str()))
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
    let graph = Graph {
        direction: direction(d.direction),
        options: Options {
            // Room for the marks at both ends.
            rank_gap: 70.0,
            ..Options::default()
        },
        nodes,
        clusters: Vec::new(),
        edges,
    };
    let place = compound::layout(&graph);

    let mut page = new_page();
    let entity_id = |e: usize| format!("entity-{e}");
    for (n, entity) in d.entities.iter().enumerate() {
        let s = &sizes[n];
        let at = on_page(place.nodes[n]);
        let mut e = element(
            entity_id(n),
            LAYER,
            ElementKind::Shape,
            format!("entity:{}", entity.id),
        );
        e.label = entity.label.clone();
        let mut style = Style::parse(&format!(
            "swimlane;fontStyle=1;align=center;verticalAlign=top;spacingTop={};childLayout=stackLayout;\
             horizontal=1;startSize={};horizontalStack=0;resizeParent=1;resizeParentMax=0;\
             resizeLast=0;collapsible=0;marginBottom=0;html=0;fillColor=#ECECFF;\
             swimlaneFillColor=#ffffff;strokeColor=#9370DB;fontColor=#333333;\
             fontSize={HEAD_FONT};",
            s.head_spacing, s.head
        ));
        apply_styles(&mut style, &entity.style, false);
        let font_color = style.get("fontColor").unwrap_or("#333333").to_owned();
        e.style = style;
        e.geometry = Some(inside(at, None));
        page.push(e);
        for (i, (attribute, &(y, height))) in entity.attributes.iter().zip(&s.rows).enumerate() {
            let mut a = element(
                format!("attribute-{n}-{i}"),
                &entity_id(n),
                ElementKind::Shape,
                format!("attribute:{}:{i}", entity.id),
            );
            a.label = attribute_label(attribute);
            a.style = Style::parse(&format!(
                "text;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;\
                 spacingLeft=6;spacingRight=6;overflow=hidden;rotatable=0;\
                 points=[[0,0.5],[1,0.5]];portConstraint=eastwest;html=0;\
                 fontColor={font_color};fontSize={FONT};"
            ));
            a.geometry = Some(Geometry {
                x: 0.0,
                y: s.head + y,
                width: at.width,
                height,
                ..Geometry::default()
            });
            page.push(a);
        }
    }

    for (k, &i) in placed.iter().enumerate() {
        let r = &d.relationships[i];
        let (End::Node(a), End::Node(b)) = (graph.edges[k].source, graph.edges[k].target) else {
            continue;
        };
        let mut e = element(
            format!("relationship-{i}"),
            LAYER,
            ElementKind::Edge,
            format!("relationship:{i}"),
        );
        e.source = Some(entity_id(a));
        e.target = Some(entity_id(b));
        e.style = relationship_style(r);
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
    }
    Ok(page)
}
