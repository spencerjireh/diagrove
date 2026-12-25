//! Difference constraints `pos[v] >= pos[u] + w` over an acyclic graph: the smallest
//! solution, the slack every variable has, and the bounds one variable has while the
//! others stand still. Both axes of the compound layout are solved with it.

pub(super) struct Constraints {
    n: usize,
    /// Constraints leaving a variable, grouped by it: (target, weight).
    out_start: Vec<usize>,
    out: Vec<(usize, f64)>,
    /// Constraints entering a variable, grouped by it: (source, weight).
    in_start: Vec<usize>,
    inc: Vec<(usize, f64)>,
    /// A topological order. Variables on a cycle (there should be none) come last, in
    /// index order, so every pass still ends.
    topo: Vec<usize>,
}

impl Constraints {
    pub(super) fn new(n: usize, edges: &[(usize, usize, f64)]) -> Self {
        let mut out_start = vec![0usize; n + 1];
        let mut in_start = vec![0usize; n + 1];
        for &(u, v, _) in edges {
            out_start[u + 1] += 1;
            in_start[v + 1] += 1;
        }
        for i in 0..n {
            out_start[i + 1] += out_start[i];
            in_start[i + 1] += in_start[i];
        }
        let mut out = vec![(0usize, 0.0f64); edges.len()];
        let mut inc = vec![(0usize, 0.0f64); edges.len()];
        let mut out_at = out_start.clone();
        let mut in_at = in_start.clone();
        for &(u, v, w) in edges {
            out[out_at[u]] = (v, w);
            out_at[u] += 1;
            inc[in_at[v]] = (u, w);
            in_at[v] += 1;
        }
        let mut waiting: Vec<usize> = (0..n).map(|v| in_start[v + 1] - in_start[v]).collect();
        let mut topo: Vec<usize> = Vec::with_capacity(n);
        let mut placed = vec![false; n];
        for v in 0..n {
            if waiting[v] == 0 {
                topo.push(v);
                placed[v] = true;
            }
        }
        let mut at = 0;
        while at < topo.len() {
            let u = topo[at];
            at += 1;
            for &(v, _) in &out[out_start[u]..out_start[u + 1]] {
                waiting[v] -= 1;
                if waiting[v] == 0 && !placed[v] {
                    placed[v] = true;
                    topo.push(v);
                }
            }
        }
        if topo.len() < n {
            debug_assert!(false, "the constraints have a cycle");
            topo.extend((0..n).filter(|&v| !placed[v]));
        }
        Constraints {
            n,
            out_start,
            out,
            in_start,
            inc,
            topo,
        }
    }

    fn outs(&self, v: usize) -> &[(usize, f64)] {
        &self.out[self.out_start[v]..self.out_start[v + 1]]
    }

    fn ins(&self, v: usize) -> &[(usize, f64)] {
        &self.inc[self.in_start[v]..self.in_start[v + 1]]
    }

    /// The smallest solution: every variable as low as the constraints allow, the
    /// unconstrained ones at 0.
    pub(super) fn lowest(&self) -> Vec<f64> {
        let mut pos = vec![0.0f64; self.n];
        for &u in &self.topo {
            let p = pos[u];
            for &(v, w) in self.outs(u) {
                if p + w > pos[v] {
                    pos[v] = p + w;
                }
            }
        }
        pos
    }

    /// For every variable, the longest chain of constraints that starts at it.
    pub(super) fn tails(&self) -> Vec<f64> {
        let mut tail = vec![0.0f64; self.n];
        for &u in self.topo.iter().rev() {
            let mut t = 0.0f64;
            for &(v, w) in self.outs(u) {
                if tail[v] + w > t {
                    t = tail[v] + w;
                }
            }
            tail[u] = t;
        }
        tail
    }

    /// The lowest `v` may stand with the others where they are.
    pub(super) fn low(&self, pos: &[f64], v: usize) -> f64 {
        let mut lo = f64::NEG_INFINITY;
        for &(u, w) in self.ins(v) {
            if pos[u] + w > lo {
                lo = pos[u] + w;
            }
        }
        lo
    }

    /// The highest `v` may stand with the others where they are.
    pub(super) fn high(&self, pos: &[f64], v: usize) -> f64 {
        let mut hi = f64::INFINITY;
        for &(u, w) in self.outs(v) {
            if pos[u] - w < hi {
                hi = pos[u] - w;
            }
        }
        hi
    }

    /// As [`Constraints::high`], leaving out the constraint to `skip`.
    pub(super) fn high_but(&self, pos: &[f64], v: usize, skip: usize) -> f64 {
        let mut hi = f64::INFINITY;
        for &(u, w) in self.outs(v) {
            if u != skip && pos[u] - w < hi {
                hi = pos[u] - w;
            }
        }
        hi
    }

    /// As [`Constraints::low`], leaving out the constraint from `skip`.
    pub(super) fn low_but(&self, pos: &[f64], v: usize, skip: usize) -> f64 {
        let mut lo = f64::NEG_INFINITY;
        for &(u, w) in self.ins(v) {
            if u != skip && pos[u] + w > lo {
                lo = pos[u] + w;
            }
        }
        lo
    }
}
