//! Compound layered layout over plain geometry: boxes with sizes, edges between them
//! and clusters that group them go in, positions and edge routes come out. It knows
//! nothing of documents or elements; the Mermaid flowchart (docs/specs/06-mermaid.md,
//! MM2) is laid out with it.
//!
//! What a result guarantees, tested in `tests/compound.rs`:
//! - no two nodes overlap, and a node does not overlap a cluster it is not in;
//! - a cluster's box contains the boxes of everything in it, and two clusters overlap
//!   only when one is inside the other;
//! - an edge between two nodes that is on no cycle has its target after its source in
//!   the direction that governs both: for `Down` the target's top is below the
//!   source's bottom. An edge of minimum length n passes at least n ranks. This holds
//!   while no edge ends at a cluster (such a cluster is ranked as one box, which can
//!   close a cycle the nodes alone do not have) and the graph is within the budgets
//!   of `context.rs`;
//! - the same input gives the same output.
//!
//! How clusters are treated. A cluster that no edge crosses (no edge joins something
//! inside it with something outside it) is laid out on its own, in its own direction
//! when it has one, and then stands in the layout around it as one box. So does a
//! cluster that is itself the end of an edge; when edges also cross such a cluster,
//! they are ranked by the box (and the direction around it governs inside). Every
//! other cluster is part of the layout around it: its members are ranked with
//! everything else and kept together in each rank, with room for its border.
//!
//! The algorithm is Diagrove's own code, written from the published descriptions
//! (see `context.rs`). No third-party layout engine is used.

mod context;
mod solve;

use crate::Direction;
use diagrove_geom::{Point, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub direction: Direction,
    pub options: Options,
    pub nodes: Vec<Node>,
    pub clusters: Vec<Cluster>,
    pub edges: Vec<Edge>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Between two nodes of one rank.
    pub node_gap: f64,
    /// Between two ranks of nodes.
    pub rank_gap: f64,
    /// Between two edges that pass a rank side by side.
    pub edge_gap: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            node_gap: 40.0,
            rank_gap: 50.0,
            edge_gap: 16.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub width: f64,
    pub height: f64,
    /// The cluster the node is directly in.
    pub cluster: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cluster {
    pub parent: Option<usize>,
    /// Honoured when no edge crosses the cluster.
    pub direction: Option<Direction>,
    /// Between the cluster's border and what is inside.
    pub padding: f64,
    /// Room for a title at the top, inside the border: width and height.
    pub title: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Node(usize),
    Cluster(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub source: End,
    pub target: End,
    /// The least number of ranks between the ends; 0 counts as 1.
    pub min_len: u32,
    /// Width and height of a label to make room for.
    pub label: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub width: f64,
    pub height: f64,
    /// As `Graph::nodes`.
    pub nodes: Vec<Rect>,
    /// As `Graph::clusters`.
    pub clusters: Vec<Rect>,
    /// As `Graph::edges`.
    pub edges: Vec<Route>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    /// Points to pass between the ends, source first. Empty when a straight line does.
    pub points: Vec<Point>,
    /// Where the centre of the label has room.
    pub label: Option<Point>,
}

/// Lays `graph` out. Indices out of range, parents that form a cycle and sizes that
/// are not finite are tolerated (ignored, cut, taken as 0).
pub fn layout(graph: &Graph) -> Placement {
    match attempt(graph, false) {
        Ok(p) => p,
        // Too large to treat clusters as part of the layout around them: every
        // cluster becomes a box of its own.
        Err(context::TooBig) => attempt(graph, true).unwrap_or_else(|_| Placement {
            width: 0.0,
            height: 0.0,
            nodes: vec![Rect::new(0.0, 0.0, 0.0, 0.0); graph.nodes.len()],
            clusters: vec![Rect::new(0.0, 0.0, 0.0, 0.0); graph.clusters.len()],
            edges: vec![Route::default(); graph.edges.len()],
        }),
    }
}

#[derive(Clone, Copy)]
enum Item {
    Node(usize),
    Box(usize),
}

fn size(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v.min(1.0e6)
    } else {
        0.0
    }
}

fn attempt(g: &Graph, boxes_only: bool) -> Result<Placement, context::TooBig> {
    let n = g.nodes.len();
    let m = g.clusters.len();

    // The cluster tree, without what cannot be one.
    let mut parent: Vec<Option<usize>> = g
        .clusters
        .iter()
        .enumerate()
        .map(|(c, cl)| cl.parent.filter(|&p| p < m && p != c))
        .collect();
    {
        let mut state = vec![0u8; m];
        for c in 0..m {
            if state[c] != 0 {
                continue;
            }
            let mut path = vec![c];
            state[c] = 1;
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
            for p in path {
                state[p] = 2;
            }
        }
    }
    let mut depth = vec![usize::MAX; m];
    for c in 0..m {
        let mut path = Vec::new();
        let mut at = Some(c);
        let mut d = 0;
        while let Some(a) = at {
            if depth[a] != usize::MAX {
                d = depth[a] + 1;
                break;
            }
            path.push(a);
            at = parent[a];
        }
        for &p in path.iter().rev() {
            depth[p] = d;
            d += 1;
        }
    }
    let mut by_depth: Vec<usize> = (0..m).collect();
    by_depth.sort_by_key(|&c| (depth[c], c));
    let node_cluster: Vec<Option<usize>> = g
        .nodes
        .iter()
        .map(|nd| nd.cluster.filter(|&c| c < m))
        .collect();
    let valid = |e: End| match e {
        End::Node(i) => i < n,
        End::Cluster(c) => c < m,
    };

    // Which clusters an edge crosses, and which are ends.
    let mut crossed = vec![false; m];
    let mut is_end = vec![false; m];
    let above = |e: End| match e {
        End::Node(i) => node_cluster[i],
        End::Cluster(c) => parent[c],
    };
    for e in &g.edges {
        if !valid(e.source) || !valid(e.target) {
            continue;
        }
        for end in [e.source, e.target] {
            if let End::Cluster(c) = end {
                is_end[c] = true;
            }
        }
        let as_cluster = |e: End| match e {
            End::Cluster(c) => Some(c),
            End::Node(_) => None,
        };
        let (mut a, mut b) = (above(e.source), above(e.target));
        let (stop_a, stop_b) = (as_cluster(e.target), as_cluster(e.source));
        while a != b {
            let da = a.map_or(0, |c| depth[c] + 1);
            let db = b.map_or(0, |c| depth[c] + 1);
            if da >= db {
                let Some(c) = a else { break };
                if Some(c) != stop_a {
                    crossed[c] = true;
                }
                a = parent[c];
            } else {
                let Some(c) = b else { break };
                if Some(c) != stop_b {
                    crossed[c] = true;
                }
                b = parent[c];
            }
        }
    }
    let boxed: Vec<bool> = (0..m)
        .map(|c| boxes_only || !crossed[c] || is_end[c])
        .collect();

    // Contexts: the graph itself, and one for the inside of every boxed cluster.
    let mut ctx_cluster: Vec<Option<usize>> = vec![None];
    let mut ctx_parent: Vec<usize> = vec![0];
    let mut ctx_depth: Vec<usize> = vec![0];
    let mut ctx_dir: Vec<Direction> = vec![g.direction];
    let mut ctx_of = vec![usize::MAX; m];
    // The context a cluster stands in, and the one its members stand in.
    let mut home = vec![0usize; m];
    let mut inner = vec![0usize; m];
    for &c in &by_depth {
        home[c] = parent[c].map_or(0, |p| inner[p]);
        if boxed[c] {
            let id = ctx_cluster.len();
            ctx_of[c] = id;
            ctx_cluster.push(Some(c));
            ctx_parent.push(home[c]);
            ctx_depth.push(ctx_depth[home[c]] + 1);
            let own = g.clusters[c].direction.filter(|_| !crossed[c]);
            ctx_dir.push(own.unwrap_or(ctx_dir[home[c]]));
            inner[c] = id;
        } else {
            inner[c] = home[c];
        }
    }
    let contexts = ctx_cluster.len();
    let node_home: Vec<usize> = node_cluster
        .iter()
        .map(|c| c.map_or(0, |c| inner[c]))
        .collect();

    // The items of every context, in the order of the first node each holds.
    let mut first_node = vec![usize::MAX; m];
    for (i, &home) in node_cluster.iter().enumerate() {
        let mut at = home;
        while let Some(c) = at {
            if first_node[c] <= i {
                break;
            }
            first_node[c] = i;
            at = parent[c];
        }
    }
    let mut items: Vec<Vec<(usize, usize, Item)>> = vec![Vec::new(); contexts];
    for i in 0..n {
        items[node_home[i]].push((i, 0, Item::Node(i)));
    }
    for c in 0..m {
        if boxed[c] {
            items[home[c]].push((first_node[c], 1 + c, Item::Box(c)));
        }
    }
    let mut node_local = vec![0usize; n];
    let mut box_local = vec![0usize; m];
    for list in items.iter_mut() {
        list.sort_by_key(|&(first, tie, _)| (first, tie));
        for (at, &(_, _, item)) in list.iter().enumerate() {
            match item {
                Item::Node(i) => node_local[i] = at,
                Item::Box(c) => box_local[c] = at,
            }
        }
    }
    // The clusters that are part of their context, numbered from 1 in each.
    let mut cl_local = vec![0usize; m];
    let mut locals: Vec<Vec<usize>> = vec![Vec::new(); contexts];
    for c in 0..m {
        if !boxed[c] {
            locals[home[c]].push(c);
            cl_local[c] = locals[home[c]].len();
        }
    }
    let local_of = |c: Option<usize>| match c {
        Some(c) if !boxed[c] => cl_local[c],
        _ => 0,
    };

    // Every edge goes to the context both its ends stand in; an end deeper than
    // that is taken as the box it is in.
    let mut ctx_edges: Vec<Vec<context::LocalEdge>> = (0..contexts).map(|_| Vec::new()).collect();
    let mut ctx_loops: Vec<Vec<context::LocalLoop>> = (0..contexts).map(|_| Vec::new()).collect();
    for (id, e) in g.edges.iter().enumerate() {
        if !valid(e.source) || !valid(e.target) {
            continue;
        }
        let stand = |end: End| match end {
            End::Node(i) => (node_home[i], node_local[i]),
            End::Cluster(c) => (home[c], box_local[c]),
        };
        let (mut ca, mut ia) = stand(e.source);
        let (mut cb, mut ib) = stand(e.target);
        while ca != cb {
            if ctx_depth[ca] >= ctx_depth[cb] {
                let Some(c) = ctx_cluster[ca] else { break };
                ia = box_local[c];
                ca = ctx_parent[ca];
            } else {
                let Some(c) = ctx_cluster[cb] else { break };
                ib = box_local[c];
                cb = ctx_parent[cb];
            }
        }
        if ca != cb {
            continue;
        }
        if ia != ib {
            ctx_edges[ca].push(context::LocalEdge {
                a: ia,
                b: ib,
                min_len: e.min_len,
                label: e.label.map(|(w, h)| (size(w), size(h))),
                id,
            });
        } else if e.source == e.target && matches!(e.source, End::Node(_)) {
            ctx_loops[ca].push(context::LocalLoop {
                item: ia,
                label: e.label.map(|(w, h)| (size(w), size(h))),
                id,
            });
        }
    }

    // Inside out: a boxed cluster's size is known before the context around it.
    let mut by_ctx_depth: Vec<usize> = (0..contexts).collect();
    by_ctx_depth.sort_by_key(|&x| (std::cmp::Reverse(ctx_depth[x]), x));
    let mut box_size = vec![(0.0f64, 0.0f64); m];
    let mut box_inset = vec![(0.0f64, 0.0f64); m];
    let mut outputs: Vec<Option<context::Output>> = (0..contexts).map(|_| None).collect();
    for &x in &by_ctx_depth {
        let dir = ctx_dir[x];
        let sizes: Vec<(f64, f64)> = items[x]
            .iter()
            .map(|&(_, _, item)| match item {
                Item::Node(i) => (size(g.nodes[i].width), size(g.nodes[i].height)),
                Item::Box(c) => box_size[c],
            })
            .collect();
        let item_cluster: Vec<usize> = items[x]
            .iter()
            .map(|&(_, _, item)| match item {
                Item::Node(i) => local_of(node_cluster[i]),
                Item::Box(c) => local_of(parent[c]),
            })
            .collect();
        let mut clusters = vec![context::LocalCluster {
            parent: 0,
            pad: 0.0,
            title: (0.0, 0.0),
        }];
        for &c in &locals[x] {
            let cl = &g.clusters[c];
            clusters.push(context::LocalCluster {
                parent: local_of(parent[c]),
                pad: size(cl.padding),
                title: (size(cl.title.0), size(cl.title.1)),
            });
        }
        let input = context::Input {
            horizontal: matches!(dir, Direction::Right | Direction::Left),
            mirrored: matches!(dir, Direction::Up | Direction::Left),
            node_gap: size(g.options.node_gap),
            rank_gap: size(g.options.rank_gap),
            edge_gap: size(g.options.edge_gap),
            sizes,
            item_cluster,
            clusters,
            edges: std::mem::take(&mut ctx_edges[x]),
            loops: std::mem::take(&mut ctx_loops[x]),
        };
        let out = context::run(&input)?;
        if let Some(c) = ctx_cluster[x] {
            let cl = &g.clusters[c];
            let pad = size(cl.padding);
            let (tw, th) = (size(cl.title.0), size(cl.title.1));
            let width = out.width.max(tw) + 2.0 * pad;
            box_size[c] = (width, out.height + 2.0 * pad + th);
            box_inset[c] = ((width - out.width) / 2.0, pad + th);
        }
        outputs[x] = Some(out);
    }

    // Outside in: where every context starts on the page.
    by_ctx_depth.reverse();
    let mut origin = vec![(0.0f64, 0.0f64); contexts];
    let mut nodes = vec![Rect::new(0.0, 0.0, 0.0, 0.0); n];
    let mut clusters = vec![Rect::new(0.0, 0.0, 0.0, 0.0); m];
    let mut edges = vec![Route::default(); g.edges.len()];
    let (mut width, mut height) = (0.0, 0.0);
    for &x in &by_ctx_depth {
        let Some(out) = outputs[x].take() else {
            continue;
        };
        if x == 0 {
            (width, height) = (out.width, out.height);
        }
        let (ox, oy) = origin[x];
        for (at, &(_, _, item)) in items[x].iter().enumerate() {
            let r = out.items[at];
            let r = Rect::new(r.x + ox, r.y + oy, r.width, r.height);
            match item {
                Item::Node(i) => nodes[i] = r,
                Item::Box(c) => {
                    clusters[c] = r;
                    origin[ctx_of[c]] = (r.x + box_inset[c].0, r.y + box_inset[c].1);
                }
            }
        }
        for (at, &c) in locals[x].iter().enumerate() {
            let r = out.clusters[at + 1];
            clusters[c] = Rect::new(r.x + ox, r.y + oy, r.width, r.height);
        }
        for (id, points, label) in out.routes {
            let shift = |p: Point| Point {
                x: p.x + ox,
                y: p.y + oy,
            };
            edges[id] = Route {
                points: points.into_iter().map(shift).collect(),
                label: label.map(shift),
            };
        }
    }
    Ok(Placement {
        width,
        height,
        nodes,
        clusters,
        edges,
    })
}
