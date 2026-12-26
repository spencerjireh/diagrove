//! The reference stub's flowchart layout: a plain layered placement, written for this
//! crate only, that keeps every rule of 06 ("Layout", flowchart) and nothing more. It
//! is not a good layout: every subgraph gets a band of its own across the ranks, so
//! diagrams come out wide.

use super::fault::Faulty;
use super::page::{edge, shape, Out};
use crate::graph::{EndRef, FlowGraph};
use crate::structure::{Direction, End, Flowchart, Line, Node, Shape, Styles};
use diagrove_geom::Rect;
use diagrove_text::{Fonts, TextStyle};

const PAD: f64 = 12.0;
const TITLE: f64 = 22.0;
const GAP: f64 = 30.0;
const RANK_GAP: f64 = 50.0;

/// What a scope (the diagram, or a subgraph laid out in its own direction) places,
/// in its own coordinates from 0,0.
#[derive(Default)]
struct Placed {
    nodes: Vec<(usize, Rect)>,
    subs: Vec<(usize, Rect)>,
    w: f64,
    h: f64,
}

enum What {
    Node(usize),
    Block(usize, Placed),
    Spacer,
}

struct Item {
    what: What,
    container: usize,
    main: f64,
    cross: f64,
    rank: usize,
    at: f64,
}

struct Ctx<'a> {
    g: FlowGraph<'a>,
    f: &'a Flowchart,
    fault: Faulty,
    /// Laid out in its own direction, as one block.
    own: Vec<Option<Direction>>,
    sizes: Vec<(f64, f64)>,
    titles: Vec<f64>,
}

fn measure(fonts: &Fonts, text: &str) -> (f64, f64) {
    let style = TextStyle {
        size: 12.0,
        bold: false,
        italic: false,
    };
    let l = fonts.layout(text, &style, None);
    (l.width, l.height)
}

pub fn layout(f: &Flowchart, fonts: &Fonts, fault: Faulty, out: &mut Out) {
    let g = FlowGraph::new(f);
    let own = (0..f.subgraphs.len())
        .map(|j| {
            if fault.on("own-direction-ignored") {
                None
            } else {
                g.own_direction(j)
            }
        })
        .collect();
    let sizes = f
        .nodes
        .iter()
        .map(|n| {
            let (tw, th) = measure(fonts, &n.label);
            let wide = match n.shape {
                Shape::Diamond | Shape::Hexagon | Shape::Circle | Shape::DoubleCircle => 1.5,
                Shape::Rect | Shape::Round => 1.0,
                _ => 1.25,
            };
            let mut w = (tw * wide + 32.0).max(50.0);
            let mut h = (th + 20.0).max(36.0);
            if fault.on("node-too-small") {
                w = tw / 2.0;
            }
            if matches!(n.shape, Shape::Circle | Shape::DoubleCircle) {
                w = w.max(h);
                if !fault.on("circle-not-square") {
                    h = w;
                }
            }
            (w, h)
        })
        .collect();
    let titles = f
        .subgraphs
        .iter()
        .map(|s| measure(fonts, &s.title).0 + 2.0 * PAD)
        .collect();
    let cx = Ctx {
        g,
        f,
        fault,
        own,
        sizes,
        titles,
    };
    let dir = if fault.on("direction-ignored") {
        Direction::TB
    } else {
        f.direction
    };
    let placed = cx.scope(None, dir);
    cx.emit(&placed, out);
}

/// The same placement for a graph that is not a flowchart (the third round's
/// diagrams): the nodes with the sizes given, the subgraphs as containers with titles
/// of the widths given. Returns the box each node is allotted and each subgraph's
/// box, on the page.
pub fn place(
    f: &Flowchart,
    sizes: Vec<(f64, f64)>,
    titles: Vec<f64>,
    dir: Direction,
) -> (Vec<Rect>, Vec<Rect>) {
    let cx = Ctx {
        g: FlowGraph::new(f),
        f,
        fault: Faulty(None),
        own: vec![None; f.subgraphs.len()],
        sizes,
        titles,
    };
    let placed = cx.scope(None, dir);
    let find = |list: &[(usize, Rect)], i: usize| {
        list.iter()
            .find(|(k, _)| *k == i)
            .map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |(_, r)| *r)
    };
    (
        (0..f.nodes.len()).map(|i| find(&placed.nodes, i)).collect(),
        (0..f.subgraphs.len())
            .map(|j| find(&placed.subs, j))
            .collect(),
    )
}

impl Ctx<'_> {
    /// The subgraph laid out as a block that a subgraph is inside, if any.
    fn scope_of_sub(&self, j: usize) -> Option<usize> {
        self.g
            .around_sub(j)
            .into_iter()
            .find(|&p| self.own[p].is_some())
    }

    fn scope_of_node(&self, i: usize) -> Option<usize> {
        self.g
            .around(EndRef::Node(i))
            .into_iter()
            .find(|&p| self.own[p].is_some())
    }

    fn scope(&self, root: Option<usize>, dir: Direction) -> Placed {
        let f = self.f;
        let vertical = matches!(dir, Direction::TB | Direction::BT);
        // Containers: 0 is the scope itself, then its subgraphs that are not blocks.
        let mut containers: Vec<Option<usize>> = vec![root];
        let mut local = vec![usize::MAX; f.subgraphs.len()];
        for j in 0..f.subgraphs.len() {
            if Some(j) != root && self.own[j].is_none() && self.scope_of_sub(j) == root {
                local[j] = containers.len();
                containers.push(Some(j));
            }
        }
        let holder = |parent: Option<usize>| match parent {
            Some(p) if Some(p) != root => local[p],
            _ => 0,
        };
        let parent_of: Vec<usize> = containers
            .iter()
            .map(|c| match c {
                Some(j) if *c != root => holder(self.g.sub_parent[*j]),
                _ => 0,
            })
            .collect();

        let mut items: Vec<Item> = Vec::new();
        let mut item_of_node = vec![usize::MAX; f.nodes.len()];
        let mut item_of_block = vec![usize::MAX; f.subgraphs.len()];
        let new = |what, container, w: f64, h: f64| Item {
            what,
            container,
            main: if vertical { h } else { w },
            cross: if vertical { w } else { h },
            rank: 0,
            at: 0.0,
        };
        for i in 0..f.nodes.len() {
            if self.scope_of_node(i) == root {
                item_of_node[i] = items.len();
                let (w, h) = self.sizes[i];
                items.push(new(What::Node(i), holder(self.g.node_parent[i]), w, h));
            }
        }
        for j in 0..f.subgraphs.len() {
            if Some(j) != root && self.own[j].is_some() && self.scope_of_sub(j) == root {
                let inner = self.scope(Some(j), self.own[j].unwrap_or(dir));
                let w = (inner.w + 2.0 * PAD).max(self.titles[j]);
                let h = inner.h + 2.0 * PAD + TITLE;
                item_of_block[j] = items.len();
                items.push(new(
                    What::Block(j, inner),
                    holder(self.g.sub_parent[j]),
                    w,
                    h,
                ));
            }
        }
        for c in 1..containers.len() {
            let empty = !items.iter().any(|i| i.container == c)
                && !(1..containers.len()).any(|d| d != c && parent_of[d] == c);
            if empty {
                items.push(new(What::Spacer, c, 40.0, 20.0));
            }
        }

        // Ranks: the longest path over the edges the direction rule speaks about. A
        // container has a vertex above and one below everything in it, so an edge
        // that ends at a subgraph ranks all of it.
        let n = items.len();
        let top = |c: usize| n + 2 * c;
        let bottom = |c: usize| n + 2 * c + 1;
        let count = n + 2 * containers.len();
        let mut cons: Vec<(usize, usize, usize)> = Vec::new();
        for (k, item) in items.iter().enumerate() {
            if item.container != 0 {
                cons.push((top(item.container), k, 0));
                cons.push((k, bottom(item.container), 0));
            }
        }
        for (c, &parent) in parent_of.iter().enumerate().skip(1) {
            if parent != 0 {
                cons.push((top(parent), top(c), 0));
                cons.push((bottom(c), bottom(parent), 0));
            }
        }
        let rep = |e: EndRef, source: bool| -> Option<usize> {
            match e {
                EndRef::Node(i) => (item_of_node[i] != usize::MAX).then(|| item_of_node[i]),
                EndRef::Sub(j) if item_of_block[j] != usize::MAX => Some(item_of_block[j]),
                EndRef::Sub(j) if local[j] != usize::MAX => Some(if source {
                    bottom(local[j])
                } else {
                    top(local[j])
                }),
                EndRef::Sub(_) => None,
            }
        };
        let mut loose = Vec::new();
        for (k, edge) in f.edges.iter().enumerate() {
            let Some((a, b)) = self.g.ends(k) else {
                continue;
            };
            let (Some(u), Some(v)) = (rep(a, true), rep(b, false)) else {
                continue;
            };
            let length = edge.length.max(1) as usize;
            if self.g.directed(k) {
                let weight = if self.fault.on("length-shrinks") {
                    if length > 1 {
                        1
                    } else {
                        3
                    }
                } else {
                    length
                };
                cons.push((u, v, weight));
            } else if u != v {
                loose.push((u, v));
            }
        }
        // The edges on cycles: each is followed when that closes no cycle.
        if cons.len() + loose.len() < 600 {
            for (u, v) in loose {
                if !reaches(&cons, count, v, u) {
                    cons.push((u, v, 1));
                }
            }
        }
        let rank = longest(&cons, count);
        let last = (0..n).map(|k| rank[k]).max().unwrap_or(0);
        for (k, item) in items.iter_mut().enumerate() {
            item.rank = if self.fault.on("direction-reversed") {
                last - rank[k]
            } else {
                rank[k]
            };
        }

        // Every item is as long as its rank, so the gap between two ranks is the
        // same for every edge that crosses it.
        let mut thick = vec![0.0f64; last + 1];
        for item in &items {
            thick[item.rank] = thick[item.rank].max(item.main);
        }
        for item in &mut items {
            item.main = thick[item.rank];
            if let What::Node(i) = item.what {
                let round = matches!(f.nodes[i].shape, Shape::Circle | Shape::DoubleCircle);
                if round && !self.fault.on("circle-not-square") {
                    item.cross = item.main;
                }
            }
        }

        // Across the ranks: a container's own items share a band, then each
        // container inside it has a band of its own.
        let mut height = vec![0usize; containers.len()];
        for c in (1..containers.len()).rev() {
            let p = parent_of[c];
            height[p] = height[p].max(height[c] + 1);
        }
        let mut bands = vec![(0.0f64, 0.0f64); containers.len()];
        self.place(
            0,
            0.0,
            &containers,
            &parent_of,
            &mut items,
            &mut bands,
            root,
        );

        let levels = height[0] as f64;
        let (max_top, max_bottom) = (levels * (PAD + TITLE), levels * PAD);
        let gap = RANK_GAP + max_top + max_bottom;
        let mut offset = vec![max_top; last + 1];
        for r in 1..=last {
            offset[r] = offset[r - 1] + thick[r - 1] + gap;
        }
        let total_main = offset[last] + thick[last] + max_bottom;
        let total_cross = bands[0].1;
        let flip = matches!(dir, Direction::BT | Direction::RL);
        let rect = |main: f64, len: f64, cross: f64, width: f64| {
            let main = if flip { total_main - main - len } else { main };
            if vertical {
                Rect::new(cross, main, width, len)
            } else {
                Rect::new(main, cross, len, width)
            }
        };

        let mut out = Placed {
            w: if vertical { total_cross } else { total_main },
            h: if vertical { total_main } else { total_cross },
            ..Placed::default()
        };
        // The ranks a container spans.
        let mut span = vec![(usize::MAX, 0usize); containers.len()];
        for item in &items {
            let mut c = item.container;
            while c != 0 {
                span[c] = (span[c].0.min(item.rank), span[c].1.max(item.rank));
                c = parent_of[c];
            }
        }
        for c in 1..containers.len() {
            let Some(j) = containers[c] else { continue };
            let levels = (height[c] + 1) as f64;
            let (from, to) = span[c];
            let start = offset[from] - levels * (PAD + TITLE);
            let end = offset[to] + thick[to] + levels * PAD;
            let mut width = bands[c].1;
            if self.fault.on("subgraph-too-small") {
                width /= 2.0;
            }
            out.subs
                .push((j, rect(start, end - start, bands[c].0, width)));
        }
        for item in items {
            let r = rect(offset[item.rank], item.main, item.at, item.cross);
            match item.what {
                What::Node(i) => out.nodes.push((i, r)),
                What::Block(j, inner) => {
                    out.subs.push((j, r));
                    let (dx, dy) = (r.x + PAD, r.y + PAD + TITLE);
                    let moved = |q: Rect| Rect::new(q.x + dx, q.y + dy, q.width, q.height);
                    out.nodes
                        .extend(inner.nodes.into_iter().map(|(i, q)| (i, moved(q))));
                    out.subs
                        .extend(inner.subs.into_iter().map(|(s, q)| (s, moved(q))));
                }
                What::Spacer => {}
            }
        }
        out
    }

    /// Places container `c` across the ranks from `start`; returns its width.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &self,
        c: usize,
        start: f64,
        containers: &[Option<usize>],
        parent_of: &[usize],
        items: &mut [Item],
        bands: &mut [(f64, f64)],
        root: Option<usize>,
    ) -> f64 {
        let pad = if c == 0 { 0.0 } else { PAD };
        let mut cursor = start + pad;
        let last = items.iter().map(|i| i.rank).max().unwrap_or(0);
        let mut widest: f64 = 0.0;
        for r in 0..=last {
            let mut x = cursor;
            for item in items.iter_mut().filter(|i| i.container == c && i.rank == r) {
                item.at = x;
                if !self.fault.on("nodes-overlap") {
                    x += item.cross + GAP;
                }
                widest = widest.max(item.at + item.cross - cursor);
            }
        }
        let mut end = cursor + widest;
        if widest > 0.0 && !self.fault.on("node-over-subgraph") {
            cursor = end + GAP;
        }
        for d in 1..containers.len() {
            if d == c || parent_of[d] != c {
                continue;
            }
            let w = self.place(d, cursor, containers, parent_of, items, bands, root);
            end = end.max(cursor + w);
            if !self.fault.on("sibling-subgraphs-overlap") {
                cursor += w + GAP;
            }
        }
        let mut width = end - start + pad;
        if let Some(j) = containers[c].filter(|_| c != 0) {
            width = width.max(self.titles[j]);
        }
        let _ = root;
        bands[c] = (start, width);
        width
    }

    fn emit(&self, placed: &Placed, out: &mut Out) {
        let f = self.f;
        let fault = self.fault;
        let sub_id = |j: usize| format!("sub-{j}");
        let node_id = |i: usize| format!("node-{i}");
        let rect_of_sub = |j: usize| placed.subs.iter().find(|(s, _)| *s == j).map(|(_, r)| *r);
        // A parent before its children: subgraphs are in the order of their keywords.
        for (j, s) in f.subgraphs.iter().enumerate() {
            let Some(r) = rect_of_sub(j) else { continue };
            let parent = self.g.sub_parent[j];
            let origin = parent.and_then(rect_of_sub);
            let label = if fault.on("subgraph-title-missing") {
                ""
            } else {
                &s.title
            };
            out.push(shape(
                &sub_id(j),
                parent.map(sub_id),
                &format!("subgraph:{}", s.id),
                label,
                "rounded=0;fillColor=none;verticalAlign=top;container=1;collapsible=0;",
                relative(r, origin),
            ));
        }
        for (i, node) in f.nodes.iter().enumerate() {
            let Some(&(_, r)) = placed.nodes.iter().find(|(k, _)| *k == i) else {
                continue;
            };
            let parent = self.g.node_parent[i].filter(|_| !fault.on("children-on-layer"));
            let origin = parent.and_then(rect_of_sub);
            let label = if fault.on("node-label-is-id") {
                &node.id
            } else {
                &node.label
            };
            let mut el = shape(
                &node_id(i),
                parent.map(sub_id),
                &format!("node:{}", node.id),
                label,
                &node_style(node, fault),
                relative(r, origin),
            );
            if fault.on("role-missing") && i + 1 == f.nodes.len() {
                el.metadata.clear();
            }
            out.push(el);
        }
        if fault.on("role-twice") {
            if let Some(first) = f.nodes.first() {
                out.push(shape(
                    "node-again",
                    None,
                    &format!("node:{}", first.id),
                    "",
                    "rounded=0;",
                    Rect::new(-200.0, -200.0, 20.0, 20.0),
                ));
            }
        }
        let normal_width = 1.0;
        for (k, e) in f.edges.iter().enumerate() {
            if e.line == Line::Invisible && !fault.on("invisible-drawn") {
                continue;
            }
            let id_of = |end: &str, target: bool| match self.g.end(end)? {
                EndRef::Node(i) => Some(node_id(i)),
                EndRef::Sub(j) if target && fault.on("edge-to-wrong-end") => {
                    self.g.nodes_in(j).first().map(|&i| node_id(i))
                }
                EndRef::Sub(j) => Some(sub_id(j)),
            };
            let arrow = |end: End| match end {
                End::None => "none",
                End::Arrow => "classic",
                End::Circle if fault.on("circle-end-is-arrow") => "classic",
                End::Circle => "oval",
                End::Cross => "cross",
            };
            let mut style = String::from("rounded=0;");
            if !(e.end == End::None && fault.on("open-end-default")) {
                style += &format!("endArrow={};", arrow(e.end));
            }
            if !fault.on("start-arrow-missing") {
                style += &format!("startArrow={};", arrow(e.start));
            }
            if e.line == Line::Dotted && !fault.on("dotted-not-dashed") {
                style += "dashed=1;";
            }
            if e.line == Line::Thick && !fault.on("thick-not-thicker") {
                style += &format!("strokeWidth={};", normal_width + 2.0);
            }
            style += &mapped(&e.style, fault, true);
            let label = match &e.label {
                Some(l) if !fault.on("edge-label-missing") => l.as_str(),
                _ => "",
            };
            let target = if fault.on("edge-unconnected") {
                None
            } else {
                id_of(&e.to, true)
            };
            out.push(edge(
                &format!("edge-{k}"),
                &format!("edge:{k}"),
                label,
                &style,
                id_of(&e.from, false),
                target,
            ));
        }
    }
}

fn relative(r: Rect, origin: Option<Rect>) -> Rect {
    match origin {
        Some(o) => Rect::new(r.x - o.x, r.y - o.y, r.width, r.height),
        None => r,
    }
}

fn node_style(n: &Node, fault: Faulty) -> String {
    let base = match n.shape {
        Shape::Rect => "rounded=0;",
        Shape::Round => "rounded=1;",
        Shape::Stadium if fault.on("stadium-no-arc") => "rounded=1;",
        Shape::Stadium => "rounded=1;arcSize=50;",
        Shape::Subroutine => "shape=process;",
        Shape::Cylinder if fault.on("cylinder-old-shape") => "shape=cylinder;",
        Shape::Cylinder => "shape=cylinder3;",
        Shape::Circle => "ellipse;",
        Shape::DoubleCircle => "ellipse;shape=doubleEllipse;",
        Shape::Asymmetric => "shape=step;",
        Shape::Diamond if fault.on("diamond-not-rhombus") => "rounded=0;",
        Shape::Diamond => "rhombus;",
        Shape::Hexagon => "shape=hexagon;",
        Shape::LeanRight => "shape=parallelogram;",
        Shape::LeanLeft => "shape=parallelogram;flipH=1;",
        Shape::Trapezoid => "shape=trapezoid;",
        Shape::InvTrapezoid => "shape=trapezoid;flipV=1;",
    };
    format!("{base}{}", mapped(&n.style, fault, false))
}

/// `fill`, `stroke`, `stroke-width`, `color` and `stroke-dasharray` as draw.io keys.
fn mapped(style: &Styles, fault: Faulty, is_edge: bool) -> String {
    let mut out = String::new();
    for (k, v) in style {
        match k.as_str() {
            "fill" if !is_edge && !fault.on("fill-not-mapped") => {
                out += &format!("fillColor={v};");
            }
            "stroke" if !(is_edge && fault.on("link-stroke-not-mapped")) => {
                out += &format!("strokeColor={v};");
            }
            "stroke-width" if !fault.on("stroke-width-not-mapped") => {
                let digits: String = v
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                if !digits.is_empty() {
                    out += &format!("strokeWidth={digits};");
                }
            }
            "color" if !fault.on("font-colour-not-mapped") => {
                out += &format!("fontColor={v};");
            }
            "stroke-dasharray" if !fault.on("dasharray-not-mapped") => out += "dashed=1;",
            _ => {}
        }
    }
    out
}

/// Whether `to` can be reached from `from` along the constraints.
fn reaches(cons: &[(usize, usize, usize)], count: usize, from: usize, to: usize) -> bool {
    let mut seen = vec![false; count];
    let mut stack = vec![from];
    seen[from] = true;
    while let Some(u) = stack.pop() {
        if u == to {
            return true;
        }
        for &(a, b, _) in cons {
            if a == u && !seen[b] {
                seen[b] = true;
                stack.push(b);
            }
        }
    }
    false
}

/// The longest path to each vertex; a vertex on a cycle (there should be none) stays
/// where the others left it.
fn longest(cons: &[(usize, usize, usize)], count: usize) -> Vec<usize> {
    let mut indegree = vec![0usize; count];
    let mut next: Vec<Vec<(usize, usize)>> = vec![Vec::new(); count];
    for &(a, b, w) in cons {
        indegree[b] += 1;
        next[a].push((b, w));
    }
    let mut rank = vec![0usize; count];
    let mut ready: Vec<usize> = (0..count).filter(|&v| indegree[v] == 0).collect();
    while let Some(u) = ready.pop() {
        for &(v, w) in &next[u] {
            rank[v] = rank[v].max(rank[u] + w);
            indegree[v] -= 1;
            if indegree[v] == 0 {
                ready.push(v);
            }
        }
    }
    rank
}
