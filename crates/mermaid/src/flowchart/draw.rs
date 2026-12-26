//! The flowchart as a page (06, "Roles" and "Layout"): every node a shape sized from
//! its label, every subgraph a container that holds its members, every edge connected
//! to its ends, placed by the compound layered layout of `diagrove-layout`.

use std::collections::HashMap;

use diagrove_geom::{Point, Rect};
use diagrove_graphlayout::compound::{self, Cluster, End, Graph, Options, Placement};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};

use crate::structure::{
    Direction, Edge, EdgeEnd, EdgeLine, Error, Flowchart, Node, NodeShape, Styles,
};
use crate::ROLE;

const FONT_SIZE: f64 = 14.0;
const EDGE_FONT_SIZE: f64 = 12.0;
/// Subgraphs nested deeper than this are refused.
pub(super) const MAX_DEPTH: usize = 100;
const ROOT: &str = "0";
const LAYER: &str = "1";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Node(usize),
    Sub(usize),
}

pub(crate) fn up(v: f64) -> f64 {
    // Whole and even, so that centres are whole too.
    (v / 2.0).ceil() * 2.0
}

/// The size of a node's shape around a label of `w` by `h`.
fn node_size(shape: NodeShape, w: f64, h: f64) -> (f64, f64) {
    let (bw, bh) = (w + 32.0, (h + 20.0).max(38.0));
    let (w, h) = match shape {
        NodeShape::Rect | NodeShape::Round => (bw, bh),
        NodeShape::Stadium => (bw + bh * 0.5, bh),
        // The bars take a tenth of the width on each side.
        NodeShape::Subroutine => ((w + 24.0) / 0.8, bh),
        // The caps take 10 above and below.
        NodeShape::Cylinder => (bw, bh + 20.0),
        NodeShape::Circle => {
            let d = (w * w + h * h).sqrt() + 14.0;
            (d, d)
        }
        NodeShape::DoubleCircle => {
            let d = (w * w + h * h).sqrt() + 26.0;
            (d, d)
        }
        NodeShape::Diamond => {
            // The label's corners lie inside the rhombus when w/W + h/H <= 1.
            let width = w + 2.0 * h + 24.0;
            (width, h * width / (width - w) + 14.0)
        }
        NodeShape::Hexagon => {
            // The points take a quarter of the width at mid-height, less at the
            // label's top and bottom.
            let part = 0.5 * (h + 6.0) / bh;
            ((w + 20.0) / (1.0 - part.min(0.45)), bh)
        }
        NodeShape::Asymmetric => ((w + 24.0) / 0.6, bh),
        NodeShape::LeanRight | NodeShape::LeanLeft => ((w + 20.0) / 0.6, bh),
        NodeShape::Trapezoid | NodeShape::InvTrapezoid => ((w + 20.0) / 0.6, bh),
    };
    (up(w), up(h))
}

fn shape_style(shape: NodeShape) -> &'static str {
    match shape {
        NodeShape::Rect => "rounded=0;",
        NodeShape::Round => "rounded=1;",
        NodeShape::Stadium => "rounded=1;arcSize=50;",
        NodeShape::Subroutine => "shape=process;size=0.08;",
        NodeShape::Cylinder => "shape=cylinder3;boundedLbl=1;size=10;",
        NodeShape::Circle => "ellipse;",
        NodeShape::DoubleCircle => "ellipse;shape=doubleEllipse;",
        NodeShape::Diamond => "rhombus;",
        NodeShape::Hexagon => "shape=hexagon;perimeter=hexagonPerimeter2;size=0.25;",
        NodeShape::Asymmetric => "shape=step;perimeter=stepPerimeter;size=0.2;",
        NodeShape::LeanRight => "shape=parallelogram;perimeter=parallelogramPerimeter;size=0.2;",
        NodeShape::LeanLeft => {
            "shape=parallelogram;perimeter=parallelogramPerimeter;size=0.2;flipH=1;"
        }
        NodeShape::Trapezoid => "shape=trapezoid;perimeter=trapezoidPerimeter;size=0.2;",
        NodeShape::InvTrapezoid => "shape=trapezoid;perimeter=trapezoidPerimeter;size=0.2;flipV=1;",
    }
}

/// A CSS length as a number draw.io reads (`2px` is `2`).
fn number(value: &str) -> Option<String> {
    let v = value.trim().trim_end_matches("px").trim();
    v.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|_| v.to_owned())
}

/// A value that can stand in a style string.
fn clean(value: &str) -> Option<&str> {
    let v = value.trim();
    (!v.is_empty() && !v.contains(';') && !v.contains('=') && !v.contains('\n')).then_some(v)
}

/// The source's style on a draw.io style (06, "Layout").
pub(crate) fn apply_styles(style: &mut Style, from: &Styles, edge: bool) {
    for (name, value) in from {
        match name.as_str() {
            "fill" if !edge => {
                if let Some(v) = clean(value) {
                    style.set("fillColor", v);
                }
            }
            "stroke" => {
                if let Some(v) = clean(value) {
                    style.set("strokeColor", v);
                }
            }
            "stroke-width" => {
                if let Some(v) = number(value) {
                    style.set("strokeWidth", &v);
                }
            }
            "color" => {
                if let Some(v) = clean(value) {
                    style.set("fontColor", v);
                }
            }
            "stroke-dasharray" => {
                let parts: Vec<String> = value
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(number)
                    .collect();
                if parts
                    .iter()
                    .any(|p| p.parse::<f64>().is_ok_and(|n| n > 0.0))
                {
                    style.set("dashed", "1");
                    style.set("dashPattern", &parts.join(" "));
                } else {
                    style.set("dashed", "0");
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn element(id: String, parent: &str, kind: ElementKind, role: String) -> Element {
    Element {
        id,
        parent: Some(parent.to_owned()),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: vec![(ROLE.to_owned(), role)],
        passthrough: Vec::new(),
    }
}

pub(crate) fn direction(d: Direction) -> diagrove_graphlayout::Direction {
    match d {
        Direction::TB => diagrove_graphlayout::Direction::Down,
        Direction::BT => diagrove_graphlayout::Direction::Up,
        Direction::LR => diagrove_graphlayout::Direction::Right,
        Direction::RL => diagrove_graphlayout::Direction::Left,
    }
}

/// The subgraph each subgraph is in: the first that lists it, without cycles.
fn parents(f: &Flowchart, sub_at: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    let m = f.subgraphs.len();
    let mut parent: Vec<Option<usize>> = vec![None; m];
    for (s, sub) in f.subgraphs.iter().enumerate() {
        for inner in &sub.subgraphs {
            if let Some(&c) = sub_at.get(inner.as_str()) {
                if c != s && parent[c].is_none() {
                    parent[c] = Some(s);
                }
            }
        }
    }
    // A subgraph that reaches itself going up loses its parent.
    let mut state = vec![0u8; m];
    for start in 0..m {
        if state[start] != 0 {
            continue;
        }
        let mut path = vec![start];
        state[start] = 1;
        loop {
            let last = path[path.len() - 1];
            match parent[last] {
                Some(p) if state[p] == 0 => {
                    state[p] = 1;
                    path.push(p);
                }
                Some(p) if state[p] == 1 => {
                    parent[last] = None;
                    break;
                }
                _ => break,
            }
        }
        for s in path {
            state[s] = 2;
        }
    }
    parent
}

/// Where the line from the centre of `r` towards `to` leaves `r`.
pub(crate) fn leave(r: Rect, to: Point) -> Point {
    let c = Point {
        x: r.x + r.width / 2.0,
        y: r.y + r.height / 2.0,
    };
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    let mut t: f64 = 1.0;
    if dx.abs() > 1e-9 {
        t = t.min(r.width / 2.0 / dx.abs());
    }
    if dy.abs() > 1e-9 {
        t = t.min(r.height / 2.0 / dy.abs());
    }
    Point {
        x: c.x + dx * t,
        y: c.y + dy * t,
    }
}

/// The middle of a line through `points`, by length.
pub(crate) fn middle(points: &[Point]) -> Point {
    let length = |a: Point, b: Point| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let total: f64 = points.windows(2).map(|w| length(w[0], w[1])).sum();
    let mut left = total / 2.0;
    for w in points.windows(2) {
        let l = length(w[0], w[1]);
        if l >= left && l > 0.0 {
            let t = left / l;
            return Point {
                x: w[0].x + (w[1].x - w[0].x) * t,
                y: w[0].y + (w[1].y - w[0].y) * t,
            };
        }
        left -= l;
    }
    points.first().copied().unwrap_or(Point { x: 0.0, y: 0.0 })
}

pub(super) fn layout(f: &Flowchart, fonts: &Fonts) -> Result<Page, Error> {
    let text = TextStyle {
        size: FONT_SIZE,
        bold: false,
        italic: false,
    };
    let small = TextStyle {
        size: EDGE_FONT_SIZE,
        bold: false,
        italic: false,
    };

    // Who is who. The first of two with one id counts.
    let mut sub_at: HashMap<&str, usize> = HashMap::new();
    for (s, sub) in f.subgraphs.iter().enumerate() {
        sub_at.entry(sub.id.as_str()).or_insert(s);
    }
    let mut node_at: HashMap<&str, usize> = HashMap::new();
    for (n, node) in f.nodes.iter().enumerate() {
        node_at.entry(node.id.as_str()).or_insert(n);
    }
    let target = |id: &str| -> Option<Target> {
        match sub_at.get(id) {
            Some(&s) => Some(Target::Sub(s)),
            None => node_at.get(id).map(|&n| Target::Node(n)),
        }
    };

    let parent = parents(f, &sub_at);
    let mut depth = vec![0usize; parent.len()];
    for (s, slot) in depth.iter_mut().enumerate() {
        let (mut d, mut at) = (0, s);
        while let Some(p) = parent[at] {
            d += 1;
            at = p;
            if d > MAX_DEPTH {
                return Err(Error::unsupported(
                    1,
                    format!("subgraphs nested deeper than {MAX_DEPTH} are not supported"),
                ));
            }
        }
        *slot = d;
    }
    let mut node_parent: Vec<Option<usize>> = vec![None; f.nodes.len()];
    for (s, sub) in f.subgraphs.iter().enumerate() {
        if sub_at.get(sub.id.as_str()) != Some(&s) {
            continue;
        }
        for id in &sub.nodes {
            if let Some(&n) = node_at.get(id.as_str()) {
                if node_parent[n].is_none() && !sub_at.contains_key(id.as_str()) {
                    node_parent[n] = Some(s);
                }
            }
        }
    }

    // The graph to place.
    let nodes: Vec<compound::Node> = f
        .nodes
        .iter()
        .enumerate()
        .map(|(n, node)| {
            let label = fonts.layout(&node.label, &text, None);
            let (width, height) = node_size(node.shape, label.width, label.height);
            compound::Node {
                width,
                height,
                cluster: node_parent[n],
            }
        })
        .collect();
    let clusters: Vec<Cluster> = f
        .subgraphs
        .iter()
        .enumerate()
        .map(|(s, sub)| {
            let title = fonts.layout(&sub.title, &text, None);
            Cluster {
                parent: parent[s],
                direction: sub.direction.map(direction),
                padding: 20.0,
                title: if sub.title.trim().is_empty() {
                    (0.0, 0.0)
                } else {
                    (up(title.width + 24.0), up(title.height + 8.0))
                },
            }
        })
        .collect();
    let ends: Vec<Option<(Target, Target)>> = f
        .edges
        .iter()
        .map(|e| Some((target(&e.from)?, target(&e.to)?)))
        .collect();
    let end = |t: Target| match t {
        Target::Node(n) => End::Node(n),
        Target::Sub(s) => End::Cluster(s),
    };
    // The edges that can be placed, with their index in the structure.
    let mut placed: Vec<usize> = Vec::new();
    let mut edges: Vec<compound::Edge> = Vec::new();
    for (i, (e, ends)) in f.edges.iter().zip(&ends).enumerate() {
        let Some((a, b)) = *ends else {
            continue;
        };
        let label = e
            .label
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let l = fonts.layout(t, &small, None);
                (up(l.width + 8.0), up(l.height + 4.0))
            });
        placed.push(i);
        edges.push(compound::Edge {
            source: end(a),
            target: end(b),
            min_len: e.length.clamp(1, 64),
            label,
        });
    }
    let graph = Graph {
        direction: direction(f.direction),
        options: Options::default(),
        nodes,
        clusters,
        edges,
    };
    let place = compound::layout(&graph);

    Ok(page(
        f,
        &graph,
        &place,
        &placed,
        &parent,
        &depth,
        &node_parent,
    ))
}

#[allow(clippy::too_many_arguments)]
fn page(
    f: &Flowchart,
    graph: &Graph,
    place: &Placement,
    placed: &[usize],
    parent: &[Option<usize>],
    depth: &[usize],
    node_parent: &[Option<usize>],
) -> Page {
    let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
    page.root = Some(ROOT.to_owned());
    page.push(Element {
        parent: None,
        metadata: Vec::new(),
        ..element(ROOT.to_owned(), "", ElementKind::Structural, String::new())
    });
    page.push(Element {
        metadata: Vec::new(),
        ..element(
            LAYER.to_owned(),
            ROOT,
            ElementKind::Structural,
            String::new(),
        )
    });

    let margin = 20.0;
    let abs = |r: Rect| Rect::new(r.x + margin, r.y + margin, r.width, r.height);
    let sub_id = |s: usize| format!("subgraph-{s}");
    let node_id = |n: usize| format!("node-{n}");
    let within = |r: Rect, p: Option<usize>| -> (String, Geometry) {
        let r = abs(r);
        let (id, origin) = match p {
            Some(s) => {
                let o = abs(place.clusters[s]);
                (sub_id(s), (o.x, o.y))
            }
            None => (LAYER.to_owned(), (0.0, 0.0)),
        };
        (
            id,
            Geometry {
                x: (r.x - origin.0).round(),
                y: (r.y - origin.1).round(),
                width: r.width.round(),
                height: r.height.round(),
                ..Geometry::default()
            },
        )
    };

    // Containers, the outer ones first.
    let mut order: Vec<usize> = (0..f.subgraphs.len()).collect();
    order.sort_by_key(|&s| depth[s]);
    for s in order {
        let sub = &f.subgraphs[s];
        let (parent_id, geometry) = within(place.clusters[s], parent[s]);
        let mut e = element(
            sub_id(s),
            &parent_id,
            ElementKind::Shape,
            format!("subgraph:{}", sub.id),
        );
        e.label = sub.title.clone();
        e.style = Style::parse(&format!(
            "rounded=0;html=0;container=1;collapsible=0;recursiveResize=0;verticalAlign=top;\
             fillColor=#ffffde;strokeColor=#aaaa33;fontColor=#333333;fontSize={FONT_SIZE};"
        ));
        e.geometry = Some(geometry);
        page.push(e);
    }

    for (n, node) in f.nodes.iter().enumerate() {
        page.push(node_element(
            node,
            node_id(n),
            within(place.nodes[n], node_parent[n]),
        ));
    }

    for (k, &i) in placed.iter().enumerate() {
        let edge = &f.edges[i];
        let g = &graph.edges[k];
        let id_of = |e: End| match e {
            End::Node(n) => node_id(n),
            End::Cluster(s) => sub_id(s),
        };
        let rect_of = |e: End| match e {
            End::Node(n) => abs(place.nodes[n]),
            End::Cluster(s) => abs(place.clusters[s]),
        };
        let route = &place.edges[k];
        let points: Vec<Point> = route
            .points
            .iter()
            .map(|p| Point {
                x: (p.x + margin).round(),
                y: (p.y + margin).round(),
            })
            .collect();
        let mut e = element(
            format!("edge-{i}"),
            LAYER,
            ElementKind::Edge,
            format!("edge:{i}"),
        );
        e.source = Some(id_of(g.source));
        e.target = Some(id_of(g.target));
        e.style = edge_style(edge);
        e.visible = edge.line != EdgeLine::Invisible;
        let mut geometry = Geometry {
            relative: true,
            ..Geometry::default()
        };
        if let (Some(text), Some(at)) = (edge.label.as_deref(), route.label) {
            e.label = text.to_owned();
            // The label sits at the middle of the line; the offset takes it from
            // there to its room.
            let (a, b) = (rect_of(g.source), rect_of(g.target));
            let centre = |r: Rect| Point {
                x: r.x + r.width / 2.0,
                y: r.y + r.height / 2.0,
            };
            let mut line = Vec::with_capacity(points.len() + 2);
            line.push(leave(a, points.first().copied().unwrap_or(centre(b))));
            line.extend(points.iter().copied());
            line.push(leave(b, points.last().copied().unwrap_or(centre(a))));
            let mid = middle(&line);
            geometry.offset = Some(Point {
                x: (at.x + margin - mid.x).round(),
                y: (at.y + margin - mid.y).round(),
            });
        }
        geometry.points = points;
        e.geometry = Some(geometry);
        page.push(e);
    }
    page
}

fn node_element(node: &Node, id: String, (parent, geometry): (String, Geometry)) -> Element {
    let mut e = element(id, &parent, ElementKind::Shape, format!("node:{}", node.id));
    e.label = node.label.clone();
    let mut style = Style::parse(&format!(
        "{}html=0;fillColor=#ECECFF;strokeColor=#9370DB;fontColor=#333333;fontSize={FONT_SIZE};",
        shape_style(node.shape)
    ));
    apply_styles(&mut style, &node.style, false);
    e.style = style;
    e.geometry = Some(geometry);
    e
}

fn edge_style(edge: &Edge) -> Style {
    let arrow = |end: EdgeEnd| match end {
        EdgeEnd::None => "none",
        EdgeEnd::Arrow => "classic",
        EdgeEnd::Circle => "oval",
        EdgeEnd::Cross => "cross",
    };
    let mut style = Style::parse(&format!(
        "html=0;rounded=1;endArrow={};startArrow={};endFill=1;startFill=1;strokeColor=#333333;\
         fontColor=#333333;fontSize={EDGE_FONT_SIZE};labelBackgroundColor=#e8e8e8;",
        arrow(edge.end),
        arrow(edge.start),
    ));
    match edge.line {
        EdgeLine::Normal => style.set("strokeWidth", "1"),
        EdgeLine::Thick => style.set("strokeWidth", "3"),
        EdgeLine::Dotted => {
            style.set("strokeWidth", "1");
            style.set("dashed", "1");
        }
        EdgeLine::Invisible => {
            style.set("strokeColor", "none");
            style.set("endArrow", "none");
            style.set("startArrow", "none");
        }
    }
    if edge.line != EdgeLine::Invisible {
        apply_styles(&mut style, &edge.style, true);
        if edge.line == EdgeLine::Thick {
            // A thick link stays thicker than a normal one.
            if style.f64("strokeWidth").is_some_and(|w| w <= 1.0) {
                style.set("strokeWidth", "3");
            }
        }
    }
    style
}
