//! One context of a compound layout: a set of boxes, the clusters that group them and
//! the edges among them, laid out in one direction.
//!
//! The steps are those of `layered.rs` (Sugiyama, Tagawa, Toda 1981; Gansner,
//! Koutsofios, North, Vo 1993), extended for clusters, written here from their
//! descriptions:
//! 1. cycle removal by reversing the back edges of a depth-first search;
//! 2. ranks by longest path with a minimum length per edge. Every length is doubled,
//!    so between two ranks of boxes there is one for the labels of the edges;
//! 3. a dummy vertex in every rank a long edge passes, the one in the middle with the
//!    size of the edge's label; a cluster gets a placeholder in every rank of its
//!    span where it has nothing, so that it is present in each;
//! 4. order by barycentre sweeps, sorted level by level of the cluster tree so a
//!    cluster's members stay together, and with one order of sibling clusters for
//!    all ranks so their boxes can be told apart;
//! 5. coordinates across the ranks and along them as difference constraints
//!    (`solve.rs`): separation inside a rank, a cluster's borders around its members
//!    and between a cluster and its neighbours. Along the ranks the start is the mean
//!    of the leftmost and the rightmost solution; then every vertex is pulled to the
//!    weighted mean of its neighbours inside the bounds the others leave it;
//! 6. routes through the dummies, with the points left out that a straight line does
//!    not need to stay clear of the boxes.
//!
//! Everything is in abstract coordinates here: `main` runs across the ranks and
//! `cross` along them. The caller's direction turns them into x and y at the end.

use super::solve::Constraints;
use diagrove_geom::{Point, Rect};

pub(super) struct Input {
    /// Ranks are columns.
    pub horizontal: bool,
    /// The first rank is the last on the page.
    pub mirrored: bool,
    pub node_gap: f64,
    pub rank_gap: f64,
    pub edge_gap: f64,
    /// Width and height of every box.
    pub sizes: Vec<(f64, f64)>,
    /// The cluster each box is directly in; 0 is the context itself.
    pub item_cluster: Vec<usize>,
    /// Entry 0 is the context itself.
    pub clusters: Vec<LocalCluster>,
    pub edges: Vec<LocalEdge>,
    pub loops: Vec<LocalLoop>,
}

pub(super) struct LocalCluster {
    pub parent: usize,
    pub pad: f64,
    /// Room for the title at the top: width and height.
    pub title: (f64, f64),
}

pub(super) struct LocalEdge {
    pub a: usize,
    pub b: usize,
    pub min_len: u32,
    pub label: Option<(f64, f64)>,
    pub id: usize,
}

pub(super) struct LocalLoop {
    pub item: usize,
    pub label: Option<(f64, f64)>,
    pub id: usize,
}

pub(super) struct Output {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Rect>,
    /// As `Input::clusters`; entry 0 is not used.
    pub clusters: Vec<Rect>,
    /// Edge id, waypoints, centre of the label.
    pub routes: Vec<(usize, Vec<Point>, Option<Point>)>,
}

/// The context needs more room than the budgets allow: the caller starts again with
/// every cluster as a box of its own.
pub(super) struct TooBig;

const NONE: usize = usize::MAX;
/// How far a self-loop reaches beside its box.
const LOOP: f64 = 24.0;
const DUMMY_BUDGET: usize = 300_000;
const SPAN_BUDGET: usize = 1_000_000;
const CLEAR: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Real,
    Dummy,
    Label,
    Hold,
}

fn csr(n: usize, pairs: &[(usize, usize)]) -> (Vec<usize>, Vec<usize>) {
    let mut start = vec![0usize; n + 1];
    for &(u, _) in pairs {
        start[u + 1] += 1;
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut at = start.clone();
    let mut list = vec![0usize; pairs.len()];
    for &(u, v) in pairs {
        list[at[u]] = v;
        at[u] += 1;
    }
    (start, list)
}

struct Find(Vec<usize>);

impl Find {
    fn root(&mut self, mut v: usize) -> usize {
        while self.0[v] != v {
            self.0[v] = self.0[self.0[v]];
            v = self.0[v];
        }
        v
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        if a != b {
            // The smaller index stays the root, so parts are numbered by their first box.
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            self.0[hi] = lo;
        }
    }
}

pub(super) fn run(inp: &Input) -> Result<Output, TooBig> {
    let n_real = inp.sizes.len();
    if n_real == 0 {
        return Ok(Output {
            width: 0.0,
            height: 0.0,
            items: Vec::new(),
            clusters: vec![Rect::new(0.0, 0.0, 0.0, 0.0); inp.clusters.len()],
            routes: Vec::new(),
        });
    }
    let hz = inp.horizontal;
    let ab = |(w, h): (f64, f64)| if hz { (w, h) } else { (h, w) };

    let mut main: Vec<f64> = Vec::with_capacity(n_real);
    let mut cross: Vec<f64> = Vec::with_capacity(n_real);
    for &s in &inp.sizes {
        let (m, c) = ab(s);
        main.push(m);
        cross.push(c);
    }
    // Room beside a box for its self-loops and their labels.
    let mut extra = vec![0.0f64; n_real];
    for l in &inp.loops {
        let room = LOOP + l.label.map_or(0.0, |s| ab(s).1 + 8.0);
        extra[l.item] = extra[l.item].max(room);
    }

    // 1. An acyclic orientation.
    let ne = inp.edges.len();
    let mut ea: Vec<usize> = inp.edges.iter().map(|e| e.a).collect();
    let mut eb: Vec<usize> = inp.edges.iter().map(|e| e.b).collect();
    let len2: Vec<usize> = inp
        .edges
        .iter()
        .map(|e| 2 * (e.min_len.clamp(1, 100) as usize))
        .collect();
    let mut reversed = vec![false; ne];
    {
        let by_source: Vec<(usize, usize)> = (0..ne).map(|e| (ea[e], e)).collect();
        let (start, list) = csr(n_real, &by_source);
        const NEW: u8 = 0;
        const OPEN: u8 = 1;
        const DONE: u8 = 2;
        let mut state = vec![NEW; n_real];
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for root in 0..n_real {
            if state[root] != NEW {
                continue;
            }
            state[root] = OPEN;
            stack.push((root, start[root]));
            while let Some(top) = stack.last_mut() {
                let (v, at) = *top;
                if at >= start[v + 1] {
                    state[v] = DONE;
                    stack.pop();
                    continue;
                }
                top.1 += 1;
                let e = list[at];
                let w = eb[e];
                match state[w] {
                    OPEN => reversed[e] = true,
                    NEW => {
                        state[w] = OPEN;
                        stack.push((w, start[w]));
                    }
                    _ => {}
                }
            }
        }
        for e in 0..ne {
            if reversed[e] {
                std::mem::swap(&mut ea[e], &mut eb[e]);
            }
        }
    }

    // 2. Ranks: the longest path, then sources pulled next to their successors.
    let mut rank = vec![0usize; n_real];
    {
        let by_source: Vec<(usize, usize)> = (0..ne).map(|e| (ea[e], e)).collect();
        let (start, list) = csr(n_real, &by_source);
        let mut waiting = vec![0usize; n_real];
        for e in 0..ne {
            waiting[eb[e]] += 1;
        }
        let incoming = waiting.clone();
        let mut queue: Vec<usize> = (0..n_real).filter(|&v| waiting[v] == 0).collect();
        let mut at = 0;
        while at < queue.len() {
            let v = queue[at];
            at += 1;
            for &e in &list[start[v]..start[v + 1]] {
                let w = eb[e];
                rank[w] = rank[w].max(rank[v] + len2[e]);
                waiting[w] -= 1;
                if waiting[w] == 0 {
                    queue.push(w);
                }
            }
        }
        for v in 0..n_real {
            if incoming[v] == 0 && start[v + 1] > start[v] {
                let nearest = list[start[v]..start[v + 1]]
                    .iter()
                    .map(|&e| rank[eb[e]] - len2[e])
                    .min()
                    .unwrap_or(0);
                rank[v] = nearest;
            }
        }
    }

    // The cluster tree: the caller's, and one more cluster for every connected part
    // when there are several, so that parts stand side by side.
    let n_given = inp.clusters.len();
    let mut cl_parent: Vec<usize> = inp.clusters.iter().map(|c| c.parent).collect();
    cl_parent[0] = NONE;
    let mut cluster: Vec<usize> = inp.item_cluster.clone();
    {
        // The child of the root every cluster is under.
        let mut top = vec![NONE; n_given];
        for c in 1..n_given {
            let mut path = Vec::new();
            let mut at = c;
            while top[at] == NONE && cl_parent[at] != 0 {
                path.push(at);
                at = cl_parent[at];
            }
            let t = if top[at] == NONE { at } else { top[at] };
            top[at] = t;
            for p in path {
                top[p] = t;
            }
        }
        let mut find = Find((0..n_real).collect());
        for e in 0..ne {
            find.union(ea[e], eb[e]);
        }
        let mut first_in = vec![NONE; n_given];
        for i in 0..n_real {
            if cluster[i] != 0 {
                let t = top[cluster[i]];
                if first_in[t] == NONE {
                    first_in[t] = i;
                } else {
                    find.union(first_in[t], i);
                }
            }
        }
        let mut part_of_root = vec![NONE; n_real];
        let mut parts = 0;
        let mut part = vec![0usize; n_real];
        for (i, slot) in part.iter_mut().enumerate() {
            let r = find.root(i);
            if part_of_root[r] == NONE {
                part_of_root[r] = parts;
                parts += 1;
            }
            *slot = part_of_root[r];
        }
        if parts > 1 {
            cl_parent.extend(std::iter::repeat_n(0, parts));
            for c in 1..n_given {
                if cl_parent[c] == 0 && first_in[c] != NONE {
                    cl_parent[c] = n_given + part[first_in[c]];
                }
            }
            for i in 0..n_real {
                if cluster[i] == 0 {
                    cluster[i] = n_given + part[i];
                }
            }
        }
    }
    let n_cl = cl_parent.len();
    let mut depth = vec![NONE; n_cl];
    depth[0] = 0;
    for c in 1..n_cl {
        let mut path = Vec::new();
        let mut at = c;
        while depth[at] == NONE {
            path.push(at);
            at = cl_parent[at];
        }
        let mut d = depth[at];
        for &p in path.iter().rev() {
            d += 1;
            depth[p] = d;
        }
    }
    let lca = |mut a: usize, mut b: usize| {
        while a != b {
            if depth[a] >= depth[b] {
                a = cl_parent[a];
            } else {
                b = cl_parent[b];
            }
        }
        a
    };

    // The ranks the real members of every cluster span.
    let mut real_min = vec![usize::MAX; n_cl];
    let mut real_max = vec![0usize; n_cl];
    for i in 0..n_real {
        let mut c = cluster[i];
        while c != 0 {
            real_min[c] = real_min[c].min(rank[i]);
            real_max[c] = real_max[c].max(rank[i]);
            c = cl_parent[c];
        }
    }

    // 3. Dummies for long edges. A dummy is in the innermost cluster around an end
    // that has members in its rank or beyond: the edge runs inside the cluster it
    // enters or leaves instead of around it.
    let mut kind = vec![Kind::Real; n_real];
    let mut owner = vec![NONE; n_real];
    let mut links: Vec<(usize, usize, f64)> = Vec::new();
    let mut chain_start = vec![0usize; ne + 1];
    let mut chain: Vec<usize> = Vec::new();
    let mut label_item = vec![NONE; ne];
    let mut routed = vec![false; ne];
    for e in 0..ne {
        chain_start[e] = chain.len();
        let (a, b) = (ea[e], eb[e]);
        let (ra, rb) = (rank[a], rank[b]);
        if rb <= ra + 1 || chain.len() + (rb - ra - 1) > DUMMY_BUDGET {
            continue;
        }
        routed[e] = true;
        let home = lca(cluster[a], cluster[b]);
        let mid = (ra + rb) / 2;
        let label_rank = if mid % 2 == 1 { mid } else { mid - 1 };
        let mut prev = a;
        for r in ra + 1..rb {
            let d = rank.len();
            rank.push(r);
            let mut within = cluster[b];
            while within != home && r < real_min[within] {
                within = cl_parent[within];
            }
            if within == home {
                within = cluster[a];
                while within != home && r > real_max[within] {
                    within = cl_parent[within];
                }
            }
            cluster.push(within);
            owner.push(e);
            extra.push(0.0);
            match inp.edges[e].label {
                Some(size) if r == label_rank => {
                    let (m, c) = ab(size);
                    main.push(m);
                    cross.push(c);
                    kind.push(Kind::Label);
                    label_item[e] = d;
                }
                _ => {
                    main.push(0.0);
                    cross.push(0.0);
                    kind.push(Kind::Dummy);
                }
            }
            let w = if prev == a { 2.0 } else { 8.0 };
            links.push((prev, d, w));
            chain.push(d);
            prev = d;
        }
        links.push((prev, b, 2.0));
    }
    chain_start[ne] = chain.len();

    // The ranks every cluster spans, and a placeholder where it has nothing.
    let ranks = rank.iter().copied().max().unwrap_or(0) + 1;
    let mut cl_min = vec![usize::MAX; n_cl];
    let mut cl_max = vec![0usize; n_cl];
    for i in 0..rank.len() {
        let mut c = cluster[i];
        while c != 0 {
            cl_min[c] = cl_min[c].min(rank[i]);
            cl_max[c] = cl_max[c].max(rank[i]);
            c = cl_parent[c];
        }
    }
    let present = |c: usize| cl_min[c] != usize::MAX;
    {
        let mut offset = vec![0usize; n_given + 1];
        for c in 1..n_given {
            let span = if present(c) {
                cl_max[c] - cl_min[c] + 1
            } else {
                0
            };
            offset[c + 1] = offset[c] + span;
            if offset[c + 1] > SPAN_BUDGET {
                return Err(TooBig);
            }
        }
        let mut held = vec![false; offset[n_given]];
        for i in 0..rank.len() {
            let mut c = cluster[i];
            while c != 0 {
                if c < n_given {
                    held[offset[c] + rank[i] - cl_min[c]] = true;
                }
                c = cl_parent[c];
            }
        }
        let mut by_depth: Vec<usize> = (1..n_given).filter(|&c| present(c)).collect();
        by_depth.sort_by(|&a, &b| depth[b].cmp(&depth[a]).then(a.cmp(&b)));
        for c in by_depth {
            for r in cl_min[c]..=cl_max[c] {
                if held[offset[c] + r - cl_min[c]] {
                    continue;
                }
                rank.push(r);
                cluster.push(c);
                owner.push(NONE);
                extra.push(0.0);
                main.push(0.0);
                cross.push(0.0);
                kind.push(Kind::Hold);
                let mut up = c;
                while up != 0 {
                    if up < n_given {
                        held[offset[up] + r - cl_min[up]] = true;
                    }
                    up = cl_parent[up];
                }
            }
        }
    }
    let n = rank.len();

    // The layered graph: every link joins two neighbouring ranks.
    let down_pairs: Vec<(usize, usize)> = links.iter().map(|&(u, v, _)| (u, v)).collect();
    let up_pairs: Vec<(usize, usize)> = links.iter().map(|&(u, v, _)| (v, u)).collect();
    let (down_start, down) = csr(n, &down_pairs);
    let (up_start, up) = csr(n, &up_pairs);

    // 4. Order.
    let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); n_cl];
    for c in 1..n_cl {
        children_of[cl_parent[c]].push(c);
    }
    let mut ord = Order {
        cluster: &cluster,
        cl_parent: &cl_parent,
        order: vec![Vec::new(); ranks],
        pos: vec![0; n],
        cpos: vec![0.0; n_cl],
        stamp: vec![0; n_cl],
        slot_of: vec![0; n_cl],
        cur: 0,
        csum: vec![0.0; n_cl],
        ccnt: vec![0.0; n_cl],
    };
    for list in &children_of {
        for (at, &c) in list.iter().enumerate() {
            ord.cpos[c] = (at as f64 + 0.5) / list.len() as f64;
        }
    }
    {
        // A first order: depth first from the boxes of the lowest ranks.
        let mut by_rank: Vec<usize> = (0..n).collect();
        by_rank.sort_by_key(|&i| (rank[i], i));
        let mut seen = vec![false; n];
        let mut stack: Vec<usize> = Vec::new();
        for root in by_rank {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            stack.push(root);
            while let Some(v) = stack.pop() {
                ord.order[rank[v]].push(v);
                for &w in down[down_start[v]..down_start[v + 1]].iter().rev() {
                    if !seen[w] {
                        seen[w] = true;
                        stack.push(w);
                    }
                }
            }
        }
        for r in 0..ranks {
            for (p, &i) in ord.order[r].iter().enumerate() {
                ord.pos[i] = p;
            }
        }
    }
    let blank = vec![f64::NAN; n];
    for r in 0..ranks {
        ord.sort_rank(r, &blank, false, 1.0);
    }
    let rounds = if n < 5_000 {
        12
    } else if n < 50_000 {
        4
    } else {
        2
    };
    let mut best = ord.crossings(&down_start, &down);
    let mut best_order = ord.order.clone();
    let mut key = vec![f64::NAN; n];
    for round in 0..rounds {
        if best == 0 {
            break;
        }
        ord.csum.iter_mut().for_each(|v| *v = 0.0);
        ord.ccnt.iter_mut().for_each(|v| *v = 0.0);
        let downward = round % 2 == 0;
        for step in 1..ranks {
            let (r, from, start, list) = if downward {
                (step, step - 1, &up_start, &up)
            } else {
                (ranks - 1 - step, ranks - step, &down_start, &down)
            };
            if ord.order[r].len() < 2 {
                continue;
            }
            for at in 0..ord.order[r].len() {
                let i = ord.order[r][at];
                let nb = &list[start[i]..start[i + 1]];
                key[i] = if nb.is_empty() {
                    f64::NAN
                } else {
                    nb.iter().map(|&j| ord.pos[j] as f64).sum::<f64>() / nb.len() as f64
                };
            }
            let denom = ord.order[from].len().max(1) as f64;
            ord.sort_rank(r, &key, true, denom);
        }
        // One order of sibling clusters for every rank.
        for list in &children_of {
            if list.len() < 2 {
                continue;
            }
            let mut keyed: Vec<(f64, usize)> = list
                .iter()
                .map(|&c| {
                    let k = if ord.ccnt[c] > 0.0 {
                        ord.csum[c] / ord.ccnt[c]
                    } else {
                        ord.cpos[c]
                    };
                    (k, c)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then(ord.cpos[a.1].total_cmp(&ord.cpos[b.1]))
            });
            for (at, &(_, c)) in keyed.iter().enumerate() {
                ord.cpos[c] = (at as f64 + 0.5) / keyed.len() as f64;
            }
        }
        for r in 0..ranks {
            ord.sort_rank(r, &blank, false, 1.0);
        }
        let now = ord.crossings(&down_start, &down);
        if now < best {
            best = now;
            best_order.clone_from(&ord.order);
        }
    }
    let order = best_order;

    // Paddings of the clusters, in abstract terms. The title is at the top of the
    // page whatever the direction.
    let mut pad_before = vec![0.0f64; n_cl];
    let mut pad_after = vec![0.0f64; n_cl];
    let mut pad_start = vec![0.0f64; n_cl];
    let mut pad_end = vec![0.0f64; n_cl];
    let mut min_cross = vec![0.0f64; n_cl];
    let mut min_main = vec![0.0f64; n_cl];
    for c in 1..n_given {
        let cl = &inp.clusters[c];
        let pad = cl.pad.max(0.0);
        let (tw, th) = cl.title;
        pad_before[c] = pad;
        pad_after[c] = pad;
        pad_start[c] = pad;
        pad_end[c] = pad;
        if hz {
            pad_start[c] += th;
            min_main[c] = tw + 2.0 * pad;
        } else {
            if inp.mirrored {
                pad_after[c] += th;
            } else {
                pad_before[c] += th;
            }
            min_cross[c] = tw + 2.0 * pad;
        }
    }
    let mut by_depth: Vec<usize> = (1..n_cl).filter(|&c| present(c)).collect();
    by_depth.sort_by(|&a, &b| depth[b].cmp(&depth[a]).then(a.cmp(&b)));

    // 5a. Along the ranks.
    let left = |c: usize| n + 2 * c;
    let right = |c: usize| n + 2 * c + 1;
    let slot: Vec<f64> = (0..n).map(|i| cross[i] + extra[i]).collect();
    let gap_of = |i: usize| match kind[i] {
        Kind::Real => inp.node_gap,
        Kind::Label => inp.node_gap * 0.5,
        Kind::Dummy | Kind::Hold => inp.edge_gap,
    };
    let mut cons: Vec<(usize, usize, f64)> = Vec::with_capacity(4 * n);
    for i in 0..n {
        let c = cluster[i];
        if c != 0 {
            cons.push((left(c), i, pad_start[c]));
            cons.push((i, right(c), slot[i] + pad_end[c]));
        }
    }
    for &c in &by_depth {
        let p = cl_parent[c];
        if p != 0 {
            cons.push((left(p), left(c), pad_start[p]));
            cons.push((right(c), right(p), pad_end[p]));
        }
        cons.push((left(c), right(c), min_cross[c]));
    }
    for list in &order {
        for pair in list.windows(2) {
            let (u, v) = (pair[0], pair[1]);
            let (mut cu, mut cv) = (cluster[u], cluster[v]);
            let (mut from, mut weight, mut gu) = (u, slot[u], gap_of(u));
            let (mut to, mut gv) = (v, gap_of(v));
            while cu != cv {
                if depth[cu] >= depth[cv] {
                    from = right(cu);
                    weight = 0.0;
                    gu = inp.node_gap;
                    cu = cl_parent[cu];
                } else {
                    to = left(cv);
                    gv = inp.node_gap;
                    cv = cl_parent[cv];
                }
            }
            cons.push((from, to, weight + (gu + gv) / 2.0));
        }
    }
    let across = Constraints::new(n + 2 * n_cl, &cons);
    let mut at = across.lowest();
    {
        let tails = across.tails();
        let width = (0..at.len()).map(|v| at[v] + tails[v]).fold(0.0, f64::max);
        for v in 0..at.len() {
            at[v] = (at[v] + (width - tails[v])) / 2.0;
        }
    }
    let tighten = |at: &mut Vec<f64>| {
        for &c in &by_depth {
            let (l, r) = (left(c), right(c));
            let a = across.high_but(at, l, r);
            let b = across.low_but(at, r, l);
            let need = min_cross[c];
            if b - a >= need {
                at[l] = a;
                at[r] = b;
                continue;
            }
            let lack = need - (b - a);
            let lo = across.low(at, l);
            let hi = across.high(at, r);
            let mut nl = (a - lack / 2.0).max(lo);
            let mut nr = b.max(nl + need);
            if nr > hi {
                nr = hi;
                nl = a.min(nr - need);
            }
            at[l] = nl;
            at[r] = nr;
        }
    };
    tighten(&mut at);
    {
        let weights: Vec<(usize, usize)> = (0..links.len()).map(|k| (links[k].0, k)).collect();
        let (ds, dl) = csr(n, &weights);
        let weights: Vec<(usize, usize)> = (0..links.len()).map(|k| (links[k].1, k)).collect();
        let (us, ul) = csr(n, &weights);
        let passes = if n < 5_000 {
            24
        } else if n < 50_000 {
            10
        } else {
            4
        };
        let mut by_depth_up: Vec<usize> = by_depth.clone();
        by_depth_up.reverse();
        for pass in 0..passes {
            if pass % 2 == 1 {
                // Clusters let go of their members, as far as their neighbours allow.
                for &c in &by_depth_up {
                    at[left(c)] = across.low(&at, left(c));
                    at[right(c)] = across.high(&at, right(c));
                }
            }
            for step in 0..ranks {
                let r = if pass % 4 < 2 { step } else { ranks - 1 - step };
                let list = &order[r];
                for k in 0..list.len() {
                    let i = if pass % 2 == 0 {
                        list[k]
                    } else {
                        list[list.len() - 1 - k]
                    };
                    let mut sum = 0.0;
                    let mut total = 0.0;
                    for &l in &dl[ds[i]..ds[i + 1]] {
                        let (_, j, w) = links[l];
                        sum += w * (at[j] + cross[j] / 2.0);
                        total += w;
                    }
                    for &l in &ul[us[i]..us[i + 1]] {
                        let (j, _, w) = links[l];
                        sum += w * (at[j] + cross[j] / 2.0);
                        total += w;
                    }
                    if total == 0.0 {
                        continue;
                    }
                    let want = sum / total - cross[i] / 2.0;
                    let lo = across.low(&at, i);
                    let hi = across.high(&at, i);
                    if lo <= hi {
                        at[i] = want.max(lo).min(hi);
                    }
                }
            }
            tighten(&mut at);
        }
        // A vertex with one neighbour on a side, itself that neighbour's only one,
        // goes in line with it where there is room: chains and long edges run
        // straight.
        for round in 0..3 {
            let down = round % 2 == 0;
            for step in 0..ranks {
                let r = if down { step } else { ranks - 1 - step };
                for &i in &order[r] {
                    let j = if down {
                        let mine = &ul[us[i]..us[i + 1]];
                        if mine.len() != 1 {
                            continue;
                        }
                        let j = links[mine[0]].0;
                        if ds[j + 1] - ds[j] != 1 {
                            continue;
                        }
                        j
                    } else {
                        let mine = &dl[ds[i]..ds[i + 1]];
                        if mine.len() != 1 {
                            continue;
                        }
                        let j = links[mine[0]].1;
                        if us[j + 1] - us[j] != 1 {
                            continue;
                        }
                        j
                    };
                    let want = at[j] + cross[j] / 2.0 - cross[i] / 2.0;
                    let lo = across.low(&at, i);
                    let hi = across.high(&at, i);
                    if lo <= hi {
                        at[i] = want.max(lo).min(hi);
                    }
                }
            }
            tighten(&mut at);
        }
    }
    let origin = (0..n).map(|i| at[i]).fold(f64::INFINITY, f64::min);
    let origin = by_depth
        .iter()
        .filter(|&&c| c < n_given)
        .map(|&c| at[left(c)])
        .fold(origin, f64::min);
    for v in at.iter_mut() {
        *v -= origin;
    }
    let mut cross_total = (0..n).map(|i| at[i] + slot[i]).fold(0.0, f64::max);
    for &c in &by_depth {
        if c < n_given {
            cross_total = cross_total.max(at[right(c)]);
        }
    }

    // 5b. Across the ranks.
    let mut band = vec![0.0f64; ranks];
    for i in 0..n {
        band[rank[i]] = band[rank[i]].max(main[i]);
    }
    let half = inp.rank_gap / 4.0;
    let line = |r: usize| ranks + r;
    let first = |c: usize| 2 * ranks + 2 * c;
    let last = |c: usize| 2 * ranks + 2 * c + 1;
    let mut top = Vec::new();
    for _ in 0..2 {
        let mut cons: Vec<(usize, usize, f64)> = Vec::with_capacity(2 * ranks + 6 * n_cl);
        for (r, &size) in band.iter().enumerate().take(ranks.saturating_sub(1)) {
            cons.push((r, line(r), size + half));
            cons.push((line(r), r + 1, half));
        }
        for &c in &by_depth {
            cons.push((first(c), cl_min[c], pad_before[c]));
            cons.push((cl_max[c], last(c), band[cl_max[c]] + pad_after[c]));
            let p = cl_parent[c];
            if p != 0 {
                cons.push((first(p), first(c), pad_before[p]));
                cons.push((last(c), last(p), pad_after[p]));
            }
            if c < n_given {
                if cl_min[c] > 0 {
                    cons.push((line(cl_min[c] - 1), first(c), half));
                }
                if cl_max[c] + 1 < ranks {
                    cons.push((last(c), line(cl_max[c]), half));
                }
            }
        }
        let down_ranks = Constraints::new(2 * ranks + 2 * n_cl, &cons);
        top = down_ranks.lowest();
        for &c in &by_depth {
            top[first(c)] = down_ranks.high(&top, first(c));
        }
        // A title wider than its cluster is long: the cluster grows at both ends.
        let mut grown = false;
        for &c in &by_depth {
            let lack = min_main[c] - (top[last(c)] - top[first(c)]);
            if lack > 0.01 {
                pad_before[c] += lack / 2.0;
                pad_after[c] += lack / 2.0;
                min_main[c] = 0.0;
                grown = true;
            }
        }
        if !grown {
            break;
        }
    }
    let mut main_total = top[ranks - 1] + band[ranks - 1];
    for &c in &by_depth {
        if c < n_given {
            main_total = main_total.max(top[last(c)]);
        }
    }
    let main_at = |i: usize| top[rank[i]] + (band[rank[i]] - main[i]) / 2.0;

    // 6. Routes.
    let geo = Geometry {
        order: &order,
        kind: &kind,
        owner: &owner,
        at: &at,
        cross: &cross,
        main: &main,
        top: &top[..ranks],
        band: &band,
        cluster: &cluster,
        cl_parent: &cl_parent,
        boxes: by_depth
            .iter()
            .filter(|&&c| c < n_given)
            .map(|&c| (c, top[first(c)], top[last(c)], at[left(c)], at[right(c)]))
            .collect(),
    };
    let simplify = geo.boxes.len().saturating_mul(chain.len() + 2 * ne) <= 4_000_000;
    let physical = |m: f64, c: f64| {
        let m = if inp.mirrored { main_total - m } else { m };
        if hz {
            Point { x: m, y: c }
        } else {
            Point { x: c, y: m }
        }
    };
    let mut routes: Vec<(usize, Vec<Point>, Option<Point>)> = Vec::new();
    for e in 0..ne {
        if !routed[e] {
            continue;
        }
        let (a, b) = (ea[e], eb[e]);
        let centre = |i: usize| (main_at(i) + main[i] / 2.0, at[i] + cross[i] / 2.0);
        // (point, must stay)
        let mut pts: Vec<((f64, f64), bool)> = vec![(centre(a), true)];
        pts.push(((top[rank[a]] + band[rank[a]], centre(a).1), false));
        for &d in &chain[chain_start[e]..chain_start[e + 1]] {
            let r = rank[d];
            let c = at[d] + cross[d] / 2.0;
            pts.push(((top[r], c), false));
            if label_item[e] == d {
                pts.push(((top[r] + band[r] / 2.0, c), true));
            }
            if band[r] > 0.0 {
                pts.push(((top[r] + band[r], c), false));
            }
        }
        pts.push(((top[rank[b]], centre(b).1), false));
        pts.push((centre(b), true));

        let mut kept: Vec<((f64, f64), bool)> = vec![pts[0]];
        for k in 1..pts.len() - 1 {
            let (p, must) = pts[k];
            let from = kept[kept.len() - 1].0;
            let to = pts[k + 1].0;
            if !must && simplify && !geo.blocked(from, to, a, b, e) {
                continue;
            }
            kept.push((p, must));
        }
        kept.push(pts[pts.len() - 1]);
        // Points on a straight line say nothing.
        let mut bent: Vec<(f64, f64)> = vec![kept[0].0];
        for k in 1..kept.len() - 1 {
            if off_line(bent[bent.len() - 1], kept[k + 1].0, kept[k].0) >= 0.5 {
                bent.push(kept[k].0);
            }
        }
        let label = (label_item[e] != NONE).then(|| {
            let d = label_item[e];
            physical(top[rank[d]] + band[rank[d]] / 2.0, at[d] + cross[d] / 2.0)
        });
        let mut points: Vec<Point> = bent[1..].iter().map(|&(m, c)| physical(m, c)).collect();
        if reversed[e] {
            points.reverse();
        }
        routes.push((inp.edges[e].id, points, label));
    }
    for l in &inp.loops {
        let i = l.item;
        let (m, c) = (main_at(i), at[i]);
        let mid = m + main[i] / 2.0;
        let reach = (main[i] / 4.0).clamp(4.0, 12.0);
        let out = c + cross[i] + LOOP * 0.75;
        let points = vec![physical(mid - reach, out), physical(mid + reach, out)];
        let label = l
            .label
            .map(|s| physical(mid, c + cross[i] + LOOP + 4.0 + ab(s).1 / 2.0));
        routes.push((l.id, points, label));
    }

    let rect = |m: f64, c: f64, sm: f64, sc: f64| {
        let m = if inp.mirrored { main_total - m - sm } else { m };
        if hz {
            Rect::new(m, c, sm, sc)
        } else {
            Rect::new(c, m, sc, sm)
        }
    };
    let items = (0..n_real)
        .map(|i| rect(main_at(i), at[i], main[i], cross[i]))
        .collect();
    let mut clusters = vec![Rect::new(0.0, 0.0, 0.0, 0.0); n_given];
    for c in 1..n_given {
        if present(c) {
            clusters[c] = rect(
                top[first(c)],
                at[left(c)],
                top[last(c)] - top[first(c)],
                at[right(c)] - at[left(c)],
            );
        }
    }
    let (width, height) = if hz {
        (main_total, cross_total)
    } else {
        (cross_total, main_total)
    };
    Ok(Output {
        width,
        height,
        items,
        clusters,
        routes,
    })
}

/// How far `q` is from the line through `p` and `s`.
fn off_line(p: (f64, f64), s: (f64, f64), q: (f64, f64)) -> f64 {
    let (dx, dy) = (s.0 - p.0, s.1 - p.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        return ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
    }
    ((q.0 - p.0) * dy - (q.1 - p.1) * dx).abs() / len
}

/// Whether the segment from `p` to `q` meets the box `m0..m1` by `c0..c1`.
fn meets(p: (f64, f64), q: (f64, f64), m0: f64, m1: f64, c0: f64, c1: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (start, delta, lo, hi) in [(p.0, q.0 - p.0, m0, m1), (p.1, q.1 - p.1, c0, c1)] {
        if delta.abs() < 1e-12 {
            if start <= lo || start >= hi {
                return false;
            }
        } else {
            let (a, b) = ((lo - start) / delta, (hi - start) / delta);
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 >= t1 {
                return false;
            }
        }
    }
    true
}

/// What a route has to stay clear of.
struct Geometry<'a> {
    order: &'a [Vec<usize>],
    kind: &'a [Kind],
    owner: &'a [usize],
    at: &'a [f64],
    cross: &'a [f64],
    main: &'a [f64],
    top: &'a [f64],
    band: &'a [f64],
    cluster: &'a [usize],
    cl_parent: &'a [usize],
    /// Cluster, then its box: main from, main to, cross from, cross to.
    boxes: Vec<(usize, f64, f64, f64, f64)>,
}

impl Geometry<'_> {
    fn inside(&self, c: usize, item: usize) -> bool {
        let mut at = self.cluster[item];
        while at != 0 && at != NONE {
            if at == c {
                return true;
            }
            at = self.cl_parent[at];
        }
        false
    }

    /// Whether a straight line from `p` to `q`, part of the edge `e` from `a` to `b`,
    /// would cross a box, another edge's label or a cluster neither end is in.
    fn blocked(&self, p: (f64, f64), q: (f64, f64), a: usize, b: usize, e: usize) -> bool {
        let (p, q) = if p.0 <= q.0 { (p, q) } else { (q, p) };
        let ranks = self.top.len();
        let first = self.top.partition_point(|&t| t <= p.0).saturating_sub(1);
        let mut r = first;
        let mut seen = 0;
        while r < ranks && self.top[r] < q.0 {
            seen += 1;
            if seen > 24 {
                return true;
            }
            let (m0, m1) = (self.top[r], self.top[r] + self.band[r]);
            let list = &self.order[r];
            r += 1;
            if m1 <= p.0 || m1 <= m0 {
                continue;
            }
            // The stretch of the rank the line passes.
            let (s0, s1) = (m0.max(p.0), m1.min(q.0));
            let span = q.0 - p.0;
            let cross_at = |m: f64| {
                if span < 1e-9 {
                    p.1
                } else {
                    p.1 + (q.1 - p.1) * (m - p.0) / span
                }
            };
            let (c0, c1) = if span < 1e-9 {
                (p.1.min(q.1), p.1.max(q.1))
            } else {
                let (x, y) = (cross_at(s0), cross_at(s1));
                (x.min(y), x.max(y))
            };
            let from = list.partition_point(|&i| self.at[i] + self.cross[i] + CLEAR <= c0);
            for &i in &list[from..] {
                if self.at[i] - CLEAR >= c1 {
                    break;
                }
                let solid = match self.kind[i] {
                    Kind::Real => i != a && i != b,
                    Kind::Label => self.owner[i] != e,
                    Kind::Dummy | Kind::Hold => false,
                };
                if !solid {
                    continue;
                }
                let im = m0 + (m1 - m0 - self.main[i]) / 2.0;
                if meets(
                    p,
                    q,
                    im - CLEAR,
                    im + self.main[i] + CLEAR,
                    self.at[i] - CLEAR,
                    self.at[i] + self.cross[i] + CLEAR,
                ) {
                    return true;
                }
            }
        }
        for &(c, m0, m1, c0, c1) in &self.boxes {
            if meets(p, q, m0, m1, c0, c1) && !self.inside(c, a) && !self.inside(c, b) {
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Copy)]
enum Ent {
    Item(usize),
    Slot(usize),
}

/// The order of every rank, kept so that a cluster's members stand together.
struct Order<'a> {
    cluster: &'a [usize],
    cl_parent: &'a [usize],
    order: Vec<Vec<usize>>,
    pos: Vec<usize>,
    /// Where a cluster stands among its siblings, the same in every rank.
    cpos: Vec<f64>,
    stamp: Vec<usize>,
    slot_of: Vec<usize>,
    cur: usize,
    /// Where the sweeps would put each cluster, were it free: sum and count.
    csum: Vec<f64>,
    ccnt: Vec<f64>,
}

impl Order<'_> {
    /// Sorts rank `r` by `key` (not a number: stay where you are), level by level of
    /// the cluster tree, sibling clusters in their one order.
    fn sort_rank(&mut self, r: usize, key: &[f64], record: bool, denom: f64) {
        if self.order[r].len() < 2 {
            return;
        }
        let items = std::mem::take(&mut self.order[r]);
        self.cur += 1;
        let cur = self.cur;
        let mut slot_cluster: Vec<usize> = vec![0];
        let mut children: Vec<Vec<Ent>> = vec![Vec::new()];
        self.stamp[0] = cur;
        self.slot_of[0] = 0;
        for &i in &items {
            let mut ent = Ent::Item(i);
            let mut c = self.cluster[i];
            loop {
                if self.stamp[c] == cur {
                    children[self.slot_of[c]].push(ent);
                    break;
                }
                let s = children.len();
                self.stamp[c] = cur;
                self.slot_of[c] = s;
                slot_cluster.push(c);
                children.push(vec![ent]);
                ent = Ent::Slot(s);
                c = self.cl_parent[c];
            }
        }
        let mut sum = vec![0.0f64; children.len()];
        let mut cnt = vec![0.0f64; children.len()];
        for &i in &items {
            let k = key[i];
            if k.is_nan() {
                continue;
            }
            let mut c = self.cluster[i];
            loop {
                let s = self.slot_of[c];
                sum[s] += k;
                cnt[s] += 1.0;
                if c == 0 {
                    break;
                }
                c = self.cl_parent[c];
            }
        }
        let key_of = |e: &Ent| match *e {
            Ent::Item(i) => (!key[i].is_nan()).then_some(key[i]),
            Ent::Slot(s) => (cnt[s] > 0.0).then(|| sum[s] / cnt[s]),
        };
        for list in children.iter_mut() {
            if list.len() > 1 {
                let old = list.clone();
                let mut keyed: Vec<(f64, usize)> = old
                    .iter()
                    .enumerate()
                    .filter_map(|(at, e)| key_of(e).map(|k| (k, at)))
                    .collect();
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let mut next = 0;
                for at in 0..old.len() {
                    if key_of(&old[at]).is_some() {
                        list[at] = old[keyed[next].1];
                        next += 1;
                    }
                }
                let places: Vec<usize> = (0..list.len())
                    .filter(|&at| matches!(list[at], Ent::Slot(_)))
                    .collect();
                if places.len() > 1 {
                    let mut found: Vec<Ent> = places.iter().map(|&at| list[at]).collect();
                    found.sort_by(|a, b| {
                        let (Ent::Slot(a), Ent::Slot(b)) = (a, b) else {
                            return std::cmp::Ordering::Equal;
                        };
                        self.cpos[slot_cluster[*a]].total_cmp(&self.cpos[slot_cluster[*b]])
                    });
                    for (k, &at) in places.iter().enumerate() {
                        list[at] = found[k];
                    }
                }
            }
            if record {
                for e in list.iter() {
                    if let Ent::Slot(s) = *e {
                        if cnt[s] > 0.0 {
                            let c = slot_cluster[s];
                            self.csum[c] += sum[s] / cnt[s] / denom;
                            self.ccnt[c] += 1.0;
                        }
                    }
                }
            }
        }
        let mut out = Vec::with_capacity(items.len());
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        while let Some(top) = stack.last_mut() {
            let (s, at) = *top;
            if at >= children[s].len() {
                stack.pop();
                continue;
            }
            top.1 += 1;
            match children[s][at] {
                Ent::Item(i) => out.push(i),
                Ent::Slot(t) => stack.push((t, 0)),
            }
        }
        for (p, &i) in out.iter().enumerate() {
            self.pos[i] = p;
        }
        self.order[r] = out;
    }

    /// Crossings between neighbouring ranks.
    fn crossings(&self, down_start: &[usize], down: &[usize]) -> u64 {
        let mut total = 0u64;
        let mut tree: Vec<u64> = Vec::new();
        let mut ends: Vec<usize> = Vec::new();
        for r in 0..self.order.len().saturating_sub(1) {
            let width = self.order[r + 1].len();
            if width < 2 || self.order[r].len() < 2 {
                continue;
            }
            tree.clear();
            tree.resize(width + 1, 0);
            let mut placed = 0u64;
            for &i in &self.order[r] {
                ends.clear();
                ends.extend(
                    down[down_start[i]..down_start[i + 1]]
                        .iter()
                        .map(|&j| self.pos[j]),
                );
                ends.sort_unstable();
                for &p in &ends {
                    // Links placed so far that end right of p.
                    let mut k = p + 1;
                    let mut upto = 0u64;
                    while k > 0 {
                        upto += tree[k];
                        k &= k - 1;
                    }
                    total += placed - upto;
                }
                for &p in &ends {
                    let mut k = p + 1;
                    while k <= width {
                        tree[k] += 1;
                        k += k & k.wrapping_neg();
                    }
                    placed += 1;
                }
            }
        }
        total
    }
}
