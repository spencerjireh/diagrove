//! The stub's own auto-layout, written to meet the invariants of 09
//! ("Batch", `Layout`) and nothing more: layered (longest path ranks), tree
//! (a parent centred over its children) and grid.

use diagrove_geom::{Point, Rect};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Algorithm {
    Layered,
    Tree,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    #[default]
    Down,
    Right,
    Up,
    Left,
}

pub(crate) struct Node {
    pub id: String,
    pub rect: Rect,
}

/// The seeded faults of the layout.
#[derive(Default)]
pub(crate) struct Bent {
    pub overlap: bool,
    pub moves_origin: bool,
    pub shuffled: bool,
    /// How many layouts the stub ran before this one.
    pub call: usize,
    pub dag_as_tree: bool,
    pub not_centred: bool,
    pub floor_grid: bool,
}

/// New top-left corners, in the order of `nodes`.
pub(crate) fn run(
    nodes: &[Node],
    pairs: &[(String, String)],
    algorithm: Algorithm,
    direction: Direction,
    node: f64,
    rank: f64,
    bent: &Bent,
) -> Result<Vec<Point>, String> {
    let n = nodes.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let vertical = matches!(direction, Direction::Down | Direction::Up);
    // Sizes along the flow (main) and across it.
    let main: Vec<f64> = nodes
        .iter()
        .map(|x| {
            if vertical {
                x.rect.height
            } else {
                x.rect.width
            }
        })
        .collect();
    let cross: Vec<f64> = nodes
        .iter()
        .map(|x| {
            if vertical {
                x.rect.width
            } else {
                x.rect.height
            }
        })
        .collect();
    let index = |id: &str| nodes.iter().position(|x| x.id == id);
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (s, t) in pairs {
        if let (Some(s), Some(t)) = (index(s), index(t)) {
            if s != t && !edges.contains(&(s, t)) {
                edges.push((s, t));
            }
        }
    }
    let flip = bent.shuffled && bent.call % 2 == 1;
    // (cross position, rank) per node, then the main offset of each rank.
    let (at, ranks): (Vec<f64>, Vec<usize>) = match algorithm {
        Algorithm::Grid => {
            let root = (n as f64).sqrt();
            let cols = if bent.floor_grid {
                (root.floor() as usize).max(1)
            } else {
                root.ceil() as usize
            };
            let mut widths = vec![0.0f64; cols];
            for i in 0..n {
                widths[i % cols] = widths[i % cols].max(cross[i]);
            }
            let mut xs = vec![0.0; cols];
            for c in 1..cols {
                xs[c] = xs[c - 1] + widths[c - 1] + node;
            }
            (
                (0..n).map(|i| xs[i % cols]).collect(),
                (0..n).map(|i| i / cols).collect(),
            )
        }
        Algorithm::Tree if forest(n, &edges) => tree(n, &edges, &cross, node, bent),
        Algorithm::Tree if !bent.dag_as_tree => {
            return Err("the edges among the shapes do not form a forest".into());
        }
        _ => layered(n, &edges, &cross, node, flip, bent),
    };
    let depth = ranks.iter().copied().max().unwrap_or(0) + 1;
    let mut tall = vec![0.0f64; depth];
    for i in 0..n {
        tall[ranks[i]] = tall[ranks[i]].max(main[i]);
    }
    let mut offs = vec![0.0; depth];
    for r in 1..depth {
        offs[r] = offs[r - 1] + tall[r - 1] + rank;
    }
    let total = offs[depth - 1] + tall[depth - 1];
    let mut out: Vec<Point> = (0..n)
        .map(|i| {
            let mut m = offs[ranks[i]];
            if matches!(direction, Direction::Up | Direction::Left) {
                m = total - m - main[i];
            }
            if vertical {
                Point::new(at[i], m)
            } else {
                Point::new(m, at[i])
            }
        })
        .collect();
    // The top-left of the set's box stays where it was.
    let old = nodes.iter().fold((f64::INFINITY, f64::INFINITY), |a, x| {
        (a.0.min(x.rect.x), a.1.min(x.rect.y))
    });
    let new = out.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| {
        (a.0.min(p.x), a.1.min(p.y))
    });
    let nudge = if bent.moves_origin { 17.0 } else { 0.0 };
    for p in &mut out {
        p.x += old.0 - new.0 + nudge;
        p.y += old.1 - new.1 + nudge;
    }
    Ok(out)
}

/// Whether the edges form a forest: at most one parent each, no cycle.
fn forest(n: usize, edges: &[(usize, usize)]) -> bool {
    let mut parent = vec![None; n];
    for (s, t) in edges {
        if parent[*t].is_some() {
            return false;
        }
        parent[*t] = Some(*s);
    }
    (0..n).all(|i| {
        let mut cur = i;
        for _ in 0..=n {
            match parent[cur] {
                Some(p) => cur = p,
                None => return true,
            }
        }
        false
    })
}

fn tree(
    n: usize,
    edges: &[(usize, usize)],
    cross: &[f64],
    node: f64,
    bent: &Bent,
) -> (Vec<f64>, Vec<usize>) {
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut has_parent = vec![false; n];
    for (s, t) in edges {
        kids[*s].push(*t);
        has_parent[*t] = true;
    }
    let mut at = vec![0.0; n];
    let mut ranks = vec![0; n];
    struct Ctx<'a> {
        kids: &'a [Vec<usize>],
        cross: &'a [f64],
        node: f64,
        not_centred: bool,
    }
    fn shift(c: &Ctx, i: usize, by: f64, at: &mut [f64]) {
        at[i] += by;
        for k in &c.kids[i] {
            shift(c, *k, by, at);
        }
    }
    /// Places the subtree of `i` from `x0`; returns where it ends.
    fn place(c: &Ctx, i: usize, x0: f64, d: usize, at: &mut [f64], ranks: &mut [usize]) -> f64 {
        ranks[i] = d;
        if c.kids[i].is_empty() {
            at[i] = x0;
            return x0 + c.cross[i];
        }
        let mut cur = x0;
        for k in &c.kids[i] {
            cur = place(c, *k, cur, d + 1, at, ranks) + c.node;
        }
        let end = cur - c.node;
        let first = c.kids[i][0];
        let last = c.kids[i][c.kids[i].len() - 1];
        let mid = (at[first] + at[last] + c.cross[last]) / 2.0;
        let mut mine = if c.not_centred {
            at[first]
        } else {
            mid - c.cross[i] / 2.0
        };
        let mut end = end;
        if mine < x0 {
            let by = x0 - mine;
            for k in &c.kids[i] {
                shift(c, *k, by, at);
            }
            end += by;
            mine = x0;
        }
        at[i] = mine;
        end.max(mine + c.cross[i])
    }
    let c = Ctx {
        kids: &kids,
        cross,
        node,
        not_centred: bent.not_centred,
    };
    let mut cur = 0.0;
    for (i, child) in has_parent.iter().enumerate() {
        if !child {
            cur = place(&c, i, cur, 0, &mut at, &mut ranks) + node;
        }
    }
    (at, ranks)
}

fn layered(
    n: usize,
    edges: &[(usize, usize)],
    cross: &[f64],
    node: f64,
    flip: bool,
    bent: &Bent,
) -> (Vec<f64>, Vec<usize>) {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (s, t) in edges {
        out[*s].push(*t);
    }
    // Depth-first: an edge to a node still on the stack closes a cycle and
    // is left out of the ranking.
    let mut colour = vec![0u8; n];
    let mut order: Vec<usize> = Vec::new();
    let mut kept: Vec<(usize, usize)> = Vec::new();
    fn visit(
        i: usize,
        out: &[Vec<usize>],
        colour: &mut [u8],
        order: &mut Vec<usize>,
        kept: &mut Vec<(usize, usize)>,
    ) {
        colour[i] = 1;
        for t in &out[i] {
            match colour[*t] {
                0 => {
                    kept.push((i, *t));
                    visit(*t, out, colour, order, kept);
                }
                1 => {}
                _ => kept.push((i, *t)),
            }
        }
        colour[i] = 2;
        order.push(i);
    }
    for i in 0..n {
        if colour[i] == 0 {
            visit(i, &out, &mut colour, &mut order, &mut kept);
        }
    }
    order.reverse();
    let mut ranks = vec![0usize; n];
    for i in order {
        for (s, t) in &kept {
            if *s == i {
                ranks[*t] = ranks[*t].max(ranks[i] + 1);
            }
        }
    }
    let depth = ranks.iter().copied().max().unwrap_or(0) + 1;
    let mut at = vec![0.0; n];
    for r in 0..depth {
        let mut row: Vec<usize> = (0..n).filter(|i| ranks[*i] == r).collect();
        if flip {
            row.reverse();
        }
        let mut cur = 0.0;
        for i in row {
            at[i] = cur;
            cur += if bent.overlap { 10.0 } else { cross[i] + node };
        }
    }
    (at, ranks)
}
