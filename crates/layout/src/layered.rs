//! `layered`: ranks, few crossings, straight edges.
//!
//! The steps are the classical ones (Sugiyama, Tagawa, Toda 1981; Gansner,
//! Koutsofios, North, Vo 1993), written here from their descriptions:
//! 1. cycle removal: the back edges of a depth-first search are reversed. A back edge
//!    closes a cycle, so an edge that is on no cycle is never reversed;
//! 2. ranks: the longest path from a source, then vertices with more edges out than
//!    in pulled next to their nearest successor;
//! 3. order: an edge that spans several ranks gets a dummy vertex in each rank it
//!    passes, then ranks are sorted by the barycentre of their neighbours in the rank
//!    before, sweeping down and up, and the order with the fewest crossings is kept;
//! 4. coordinates: every vertex is pulled to the mean of its neighbours, and each
//!    rank is solved exactly for the least squared distance to those targets under
//!    the separation constraints (isotonic regression by pooling adjacent violators).
//!
//! Connected parts are laid out one by one and set side by side; they share the
//! ranks. Everything is ordered by the position of the shapes in the set, so the
//! result does not depend on anything but the input.

/// The rank of every shape and where it starts along its rank.
///
/// `cross[i]` is the size of shape `i` along a rank; `edges` are (source, target)
/// pairs, self-loops and repeats allowed; shapes of one rank end up at least `gap`
/// apart.
pub(crate) fn layout(cross: &[f64], edges: &[(usize, usize)], gap: f64) -> (Vec<usize>, Vec<f64>) {
    let n = cross.len();
    let dag = acyclic(n, edges);
    let mut rank = ranks(n, &dag);

    // Connected parts, numbered by their first shape.
    let mut find = Find::new(n);
    for &(a, b) in &dag {
        find.union(a, b);
    }
    let mut part_of_root = vec![usize::MAX; n];
    let mut parts: Vec<Vec<usize>> = Vec::new();
    let mut part = vec![0usize; n];
    for v in 0..n {
        let root = find.root(v);
        if part_of_root[root] == usize::MAX {
            part_of_root[root] = parts.len();
            parts.push(Vec::new());
        }
        part[v] = part_of_root[root];
        parts[part[v]].push(v);
    }
    let mut part_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); parts.len()];
    for &(a, b) in &dag {
        part_edges[part[a]].push((a, b));
    }

    let mut at = vec![0.0_f64; n];
    let mut next = 0.0;
    let mut local = vec![0usize; n];
    for (members, edges) in parts.iter().zip(&part_edges) {
        // Every part starts at rank 0.
        let first = members.iter().map(|&v| rank[v]).min().unwrap_or(0);
        for (i, &v) in members.iter().enumerate() {
            rank[v] -= first;
            local[v] = i;
        }
        let mut graph = Part::new(members, &rank, cross, edges, &local);
        graph.order();
        let (lefts, width) = graph.coordinates(gap);
        for (i, &v) in members.iter().enumerate() {
            at[v] = next + lefts[i];
        }
        next += width + gap;
    }
    (rank, at)
}

/// The edges without self-loops and repeats, each pointing from the earlier to the
/// later vertex of an acyclic orientation: the back edges of a depth-first search
/// (roots and successors in set order) are reversed.
fn acyclic(n: usize, edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = edges.iter().copied().filter(|(s, t)| s != t).collect();
    pairs.sort_unstable();
    pairs.dedup();
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(s, t) in &pairs {
        out[s].push(t);
    }

    const NEW: u8 = 0;
    const OPEN: u8 = 1;
    const DONE: u8 = 2;
    let mut state = vec![NEW; n];
    let mut dag = Vec::with_capacity(pairs.len());
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in 0..n {
        if state[root] != NEW {
            continue;
        }
        state[root] = OPEN;
        stack.push((root, 0));
        while let Some(top) = stack.last_mut() {
            let (v, i) = *top;
            let Some(&w) = out[v].get(i) else {
                state[v] = DONE;
                stack.pop();
                continue;
            };
            top.1 += 1;
            match state[w] {
                // `w` is on the search path: the edge closes a cycle.
                OPEN => dag.push((w, v)),
                NEW => {
                    dag.push((v, w));
                    state[w] = OPEN;
                    stack.push((w, 0));
                }
                _ => dag.push((v, w)),
            }
        }
    }
    dag.sort_unstable();
    dag.dedup();
    dag
}

/// Ranks for an acyclic graph: every edge goes to a later rank.
fn ranks(n: usize, dag: &[(usize, usize)]) -> Vec<usize> {
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut waiting = vec![0usize; n];
    for &(a, b) in dag {
        succ[a].push(b);
        waiting[b] += 1;
    }
    let incoming = waiting.clone();
    let mut order: Vec<usize> = (0..n).filter(|&v| waiting[v] == 0).collect();
    let mut rank = vec![0usize; n];
    let mut i = 0;
    while let Some(&v) = order.get(i) {
        i += 1;
        for &w in &succ[v] {
            rank[w] = rank[w].max(rank[v] + 1);
            waiting[w] -= 1;
            if waiting[w] == 0 {
                order.push(w);
            }
        }
    }
    // The longest path puts every vertex as early as it can be. One with more edges
    // out than in is better late, directly before its nearest successor: that
    // shortens more edges than it lengthens (a source no longer sits at the start
    // far from what it points to). Successors first, so that chains move together.
    for &v in order.iter().rev() {
        if succ[v].len() > incoming[v] {
            if let Some(nearest) = succ[v].iter().map(|&w| rank[w]).min() {
                rank[v] = nearest - 1;
            }
        }
    }
    rank
}

/// Union-find over the shapes.
struct Find(Vec<usize>);

impl Find {
    fn new(n: usize) -> Find {
        Find((0..n).collect())
    }

    fn root(&mut self, mut v: usize) -> usize {
        while self.0[v] != v {
            self.0[v] = self.0[self.0[v]];
            v = self.0[v];
        }
        v
    }

    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        // The smaller index is the root, whatever the order of the calls.
        if a < b {
            self.0[b] = a;
        } else {
            self.0[a] = b;
        }
    }
}

/// One connected part: its shapes (vertices `0..shapes`) and the dummy vertices of
/// its long edges, rank by rank.
struct Part {
    shapes: usize,
    width: Vec<f64>,
    /// Neighbours in the rank before and in the rank after.
    up: Vec<Vec<usize>>,
    down: Vec<Vec<usize>>,
    layers: Vec<Vec<usize>>,
    /// The index of a vertex in its layer.
    pos: Vec<usize>,
}

impl Part {
    fn new(
        members: &[usize],
        rank: &[usize],
        cross: &[f64],
        edges: &[(usize, usize)],
        local: &[usize],
    ) -> Part {
        let shapes = members.len();
        let mut width: Vec<f64> = members.iter().map(|&v| cross[v]).collect();
        let mut vrank: Vec<usize> = members.iter().map(|&v| rank[v]).collect();
        let mut links: Vec<(usize, usize)> = Vec::new();
        for &(a, b) in edges {
            let mut from = local[a];
            for r in rank[a] + 1..rank[b] {
                let dummy = width.len();
                width.push(0.0);
                vrank.push(r);
                links.push((from, dummy));
                from = dummy;
            }
            links.push((from, local[b]));
        }
        let count = width.len();
        let mut up = vec![Vec::new(); count];
        let mut down = vec![Vec::new(); count];
        for (a, b) in links {
            down[a].push(b);
            up[b].push(a);
        }
        let depth = vrank.iter().map(|r| r + 1).max().unwrap_or(0);
        let mut layers = vec![Vec::new(); depth];
        let mut pos = vec![0usize; count];
        for v in 0..count {
            pos[v] = layers[vrank[v]].len();
            layers[vrank[v]].push(v);
        }
        Part {
            shapes,
            width,
            up,
            down,
            layers,
            pos,
        }
    }

    fn is_dummy(&self, v: usize) -> bool {
        v >= self.shapes
    }

    /// Crossing reduction: barycentre sweeps, keeping the best order seen.
    fn order(&mut self) {
        let mut best = self.layers.clone();
        let mut fewest = self.crossings();
        let mut stale = 0;
        for round in 0..24 {
            if fewest == 0 || stale >= 4 {
                break;
            }
            let depth = self.layers.len();
            if round % 2 == 0 {
                for r in 1..depth {
                    self.sort_layer(r, true);
                }
            } else {
                for r in (0..depth.saturating_sub(1)).rev() {
                    self.sort_layer(r, false);
                }
            }
            let now = self.crossings();
            if now < fewest {
                fewest = now;
                best.clone_from(&self.layers);
                stale = 0;
            } else {
                stale += 1;
            }
        }
        self.layers = best;
        for layer in &self.layers {
            for (i, &v) in layer.iter().enumerate() {
                self.pos[v] = i;
            }
        }
    }

    /// Sorts rank `r` by the mean position of each vertex's neighbours in the rank
    /// before (`by_up`) or after; a vertex without such neighbours keeps its place.
    fn sort_layer(&mut self, r: usize, by_up: bool) {
        let keys: Vec<f64> = self.layers[r]
            .iter()
            .map(|&v| {
                let near = if by_up { &self.up[v] } else { &self.down[v] };
                if near.is_empty() {
                    self.pos[v] as f64
                } else {
                    near.iter().map(|&u| self.pos[u] as f64).sum::<f64>() / near.len() as f64
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..keys.len()).collect();
        // Stable, so equal keys keep their order.
        order.sort_by(|&a, &b| keys[a].total_cmp(&keys[b]));
        let layer: Vec<usize> = order.iter().map(|&i| self.layers[r][i]).collect();
        for (i, &v) in layer.iter().enumerate() {
            self.pos[v] = i;
        }
        self.layers[r] = layer;
    }

    /// The number of edge crossings between consecutive ranks.
    fn crossings(&self) -> u64 {
        let mut total = 0u64;
        for pair in self.layers.windows(2) {
            // Edge ends in the lower rank, ordered by their end in the upper one;
            // every inversion of that sequence is a crossing.
            let mut ends: Vec<usize> = Vec::new();
            for &v in &pair[0] {
                let start = ends.len();
                ends.extend(self.down[v].iter().map(|&w| self.pos[w]));
                ends[start..].sort_unstable();
            }
            // A Fenwick tree over the positions seen so far.
            let mut seen = vec![0u64; pair[1].len() + 1];
            for (done, &p) in ends.iter().enumerate() {
                let mut not_after = 0u64;
                let mut i = p + 1;
                while i > 0 {
                    not_after += seen[i];
                    i &= i - 1;
                }
                total += done as u64 - not_after;
                let mut i = p + 1;
                while i < seen.len() {
                    seen[i] += 1;
                    i += i & i.wrapping_neg();
                }
            }
        }
        total
    }

    /// The least distance between the centres of two neighbours in a rank.
    fn apart(&self, a: usize, b: usize, gap: f64) -> f64 {
        let between = if self.is_dummy(a) && self.is_dummy(b) {
            gap / 2.0
        } else {
            gap
        };
        (self.width[a] + self.width[b]) / 2.0 + between
    }

    /// Where each shape starts along its rank, the leftmost at 0, and the part's
    /// width.
    fn coordinates(&self, gap: f64) -> (Vec<f64>, f64) {
        let count = self.width.len();
        let mut x = vec![0.0_f64; count];
        for layer in &self.layers {
            let mut prev: Option<usize> = None;
            for &v in layer {
                x[v] = match prev {
                    Some(p) => x[p] + self.apart(p, v, gap),
                    None => self.width[v] / 2.0,
                };
                prev = Some(v);
            }
        }
        // A dummy between two dummies is the middle of a long edge: it holds its
        // line more firmly than a shape holds its place.
        let weight: Vec<f64> = (0..count)
            .map(|v| {
                let inner = self.is_dummy(v)
                    && self.up[v]
                        .iter()
                        .chain(&self.down[v])
                        .all(|&u| self.is_dummy(u));
                if inner {
                    8.0
                } else {
                    1.0
                }
            })
            .collect();

        #[derive(Clone, Copy, PartialEq)]
        enum Toward {
            Up,
            Down,
        }
        let depth = self.layers.len();
        let pull = |r: usize, toward: Toward, x: &mut Vec<f64>| {
            let layer = &self.layers[r];
            let wanted: Vec<f64> = layer
                .iter()
                .map(|&v| {
                    let near = if toward == Toward::Up {
                        &self.up[v]
                    } else {
                        &self.down[v]
                    };
                    if near.is_empty() {
                        x[v]
                    } else {
                        near.iter().map(|&u| x[u]).sum::<f64>() / near.len() as f64
                    }
                })
                .collect();
            // With `offset[i]` the least distance from the first centre to centre
            // `i`, the constraint is that `x - offset` does not decrease.
            let mut offset = Vec::with_capacity(layer.len());
            let mut so_far = 0.0;
            for (i, &v) in layer.iter().enumerate() {
                if i > 0 {
                    so_far += self.apart(layer[i - 1], v, gap);
                }
                offset.push(so_far);
            }
            let targets: Vec<f64> = wanted.iter().zip(&offset).map(|(w, o)| w - o).collect();
            let weights: Vec<f64> = layer.iter().map(|&v| weight[v]).collect();
            let fitted = non_decreasing(&targets, &weights);
            for ((&v, f), o) in layer.iter().zip(fitted).zip(offset) {
                x[v] = f + o;
            }
        };
        // Each round ends going up, so a vertex ends over the middle of what it
        // points to wherever the spacing allows.
        for _ in 0..8 {
            for r in 1..depth {
                pull(r, Toward::Up, &mut x);
            }
            for r in (0..depth.saturating_sub(1)).rev() {
                pull(r, Toward::Down, &mut x);
            }
        }
        // Shapes start on whole units where the spacing allows it.
        let mut left = vec![0.0_f64; self.shapes];
        for layer in &self.layers {
            let mut prev_end: Option<f64> = None;
            for &v in layer.iter().filter(|&&v| !self.is_dummy(v)) {
                let mut start = (x[v] - self.width[v] / 2.0).round();
                if let Some(end) = prev_end {
                    start = start.max(end + gap);
                }
                left[v] = start;
                prev_end = Some(start + self.width[v]);
            }
        }
        // The part's extent takes in the lines of its long edges, so the next part
        // does not sit on them.
        let lines = || (self.shapes..count).map(|v| x[v]);
        let first = left
            .iter()
            .copied()
            .chain(lines())
            .fold(f64::INFINITY, f64::min);
        let last = lines().fold(f64::NEG_INFINITY, f64::max);
        let mut width = (last - first).max(0.0);
        for (v, l) in left.iter_mut().enumerate() {
            *l -= first;
            width = width.max(*l + self.width[v]);
        }
        (left, width)
    }
}

/// The non-decreasing sequence closest to `targets` in weighted squared distance
/// (isotonic regression, pool adjacent violators).
fn non_decreasing(targets: &[f64], weights: &[f64]) -> Vec<f64> {
    // Blocks of equal value: total weight, weighted sum, length.
    let mut blocks: Vec<(f64, f64, usize)> = Vec::with_capacity(targets.len());
    for (&t, &w) in targets.iter().zip(weights) {
        blocks.push((w, w * t, 1));
        while blocks.len() > 1 {
            let (bw, bs, bn) = blocks[blocks.len() - 1];
            let (aw, as_, an) = blocks[blocks.len() - 2];
            if as_ / aw <= bs / bw {
                break;
            }
            blocks.pop();
            let last = blocks.len() - 1;
            blocks[last] = (aw + bw, as_ + bs, an + bn);
        }
    }
    let mut out = Vec::with_capacity(targets.len());
    for (w, s, len) in blocks {
        out.extend(std::iter::repeat_n(s / w, len));
    }
    out
}
