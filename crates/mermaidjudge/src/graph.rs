//! What the layout rules of 06 ("Layout", flowchart) say about a flowchart's structure
//! before any position is looked at: what is inside what, which edges are on a common
//! cycle, and which direction governs an edge. The judge's readings of the contract's
//! wording are here, each marked "Reading:".

use crate::structure::{Direction, Flowchart};
use std::collections::HashMap;

/// An end of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndRef {
    Node(usize),
    Sub(usize),
}

pub struct FlowGraph<'a> {
    pub f: &'a Flowchart,
    node_ix: HashMap<&'a str, usize>,
    sub_ix: HashMap<&'a str, usize>,
    /// The subgraph a node is directly in.
    pub node_parent: Vec<Option<usize>>,
    /// The subgraph a subgraph is directly in.
    pub sub_parent: Vec<Option<usize>>,
    /// The strongly connected component of each node in the graph where an edge that
    /// ends at a subgraph stands for an edge to each node inside it.
    component: Vec<usize>,
}

impl<'a> FlowGraph<'a> {
    pub fn new(f: &'a Flowchart) -> Self {
        let node_ix: HashMap<&str, usize> = f
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let sub_ix: HashMap<&str, usize> = f
            .subgraphs
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.as_str(), i))
            .collect();
        let mut node_parent = vec![None; f.nodes.len()];
        let mut sub_parent = vec![None; f.subgraphs.len()];
        for (j, s) in f.subgraphs.iter().enumerate() {
            for n in &s.nodes {
                if let Some(&i) = node_ix.get(n.as_str()) {
                    node_parent[i] = Some(j);
                }
            }
            for c in &s.subgraphs {
                if let Some(&k) = sub_ix.get(c.as_str()) {
                    if k != j {
                        sub_parent[k] = Some(j);
                    }
                }
            }
        }
        let mut g = FlowGraph {
            f,
            node_ix,
            sub_ix,
            node_parent,
            sub_parent,
            component: Vec::new(),
        };
        g.component = g.components();
        g
    }

    /// The end an id names: a node, else a subgraph.
    pub fn end(&self, id: &str) -> Option<EndRef> {
        if let Some(&i) = self.node_ix.get(id) {
            return Some(EndRef::Node(i));
        }
        self.sub_ix.get(id).map(|&j| EndRef::Sub(j))
    }

    pub fn node(&self, id: &str) -> Option<usize> {
        self.node_ix.get(id).copied()
    }

    pub fn sub(&self, id: &str) -> Option<usize> {
        self.sub_ix.get(id).copied()
    }

    /// The subgraphs around a subgraph, innermost first (not itself). Stops if the
    /// structure nests a subgraph in itself.
    pub fn around_sub(&self, j: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = self.sub_parent[j];
        while let Some(p) = at {
            if p == j || out.contains(&p) {
                break;
            }
            out.push(p);
            at = self.sub_parent[p];
        }
        out
    }

    /// The subgraphs an end is strictly inside, innermost first.
    pub fn around(&self, e: EndRef) -> Vec<usize> {
        match e {
            EndRef::Node(i) => match self.node_parent[i] {
                Some(p) => {
                    let mut out = vec![p];
                    out.extend(self.around_sub(p));
                    out
                }
                None => Vec::new(),
            },
            EndRef::Sub(j) => self.around_sub(j),
        }
    }

    pub fn inside(&self, e: EndRef, sub: usize) -> bool {
        self.around(e).contains(&sub)
    }

    /// The nodes inside a subgraph at any depth.
    pub fn nodes_in(&self, sub: usize) -> Vec<usize> {
        (0..self.f.nodes.len())
            .filter(|&i| self.inside(EndRef::Node(i), sub))
            .collect()
    }

    fn expand(&self, e: EndRef) -> Vec<usize> {
        match e {
            EndRef::Node(i) => vec![i],
            EndRef::Sub(j) => self.nodes_in(j),
        }
    }

    pub fn ends(&self, edge: usize) -> Option<(EndRef, EndRef)> {
        let e = &self.f.edges[edge];
        Some((self.end(&e.from)?, self.end(&e.to)?))
    }

    fn components(&self) -> Vec<usize> {
        let n = self.f.nodes.len();
        let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut prev: Vec<Vec<usize>> = vec![Vec::new(); n];
        for k in 0..self.f.edges.len() {
            let Some((a, b)) = self.ends(k) else { continue };
            for &u in &self.expand(a) {
                for &v in &self.expand(b) {
                    next[u].push(v);
                    prev[v].push(u);
                }
            }
        }
        // Kosaraju, without recursion.
        let mut order = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        for start in 0..n {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let mut stack = vec![(start, 0usize)];
            while let Some((u, at)) = stack.pop() {
                if at < next[u].len() {
                    stack.push((u, at + 1));
                    let v = next[u][at];
                    if !seen[v] {
                        seen[v] = true;
                        stack.push((v, 0));
                    }
                } else {
                    order.push(u);
                }
            }
        }
        let mut component = vec![usize::MAX; n];
        let mut count = 0;
        for &start in order.iter().rev() {
            if component[start] != usize::MAX {
                continue;
            }
            component[start] = count;
            let mut stack = vec![start];
            while let Some(u) = stack.pop() {
                for &v in &prev[u] {
                    if component[v] == usize::MAX {
                        component[v] = count;
                        stack.push(v);
                    }
                }
            }
            count += 1;
        }
        component
    }

    /// Whether the direction rule speaks about an edge: "An edge whose ends are not
    /// on a common cycle points in the diagram's direction."
    ///
    /// Reading: an edge that ends at a subgraph stands for an edge to every node
    /// inside it, so it is on a common cycle when any node inside is on a cycle with
    /// the other end. An edge from a node to itself, and an edge between a subgraph
    /// and something inside it, cannot point anywhere and are left out.
    pub fn directed(&self, edge: usize) -> bool {
        let Some((a, b)) = self.ends(edge) else {
            return false;
        };
        if a == b {
            return false;
        }
        if let EndRef::Sub(j) = a {
            if self.inside(b, j) {
                return false;
            }
        }
        if let EndRef::Sub(j) = b {
            if self.inside(a, j) {
                return false;
            }
        }
        let (from, to) = (self.expand(a), self.expand(b));
        !from
            .iter()
            .any(|&u| to.iter().any(|&v| self.component[u] == self.component[v]))
    }

    /// "A subgraph with its own direction whose members have no edge to anything
    /// outside it".
    ///
    /// Reading: its members are the nodes and subgraphs inside it at any depth; an
    /// edge that ends at the subgraph itself is not an edge of a member.
    pub fn own_direction(&self, sub: usize) -> Option<Direction> {
        let dir = self.f.subgraphs[sub].direction?;
        for k in 0..self.f.edges.len() {
            let Some((a, b)) = self.ends(k) else { continue };
            if self.inside(a, sub) != self.inside(b, sub) {
                return None;
            }
        }
        Some(dir)
    }

    /// The direction that governs an edge and the subgraph it comes from: the
    /// innermost subgraph with its own direction (as above) that both ends are
    /// inside, else the diagram's.
    pub fn governing(&self, edge: usize) -> (Direction, Option<usize>) {
        if let Some((a, b)) = self.ends(edge) {
            for s in self.around(a) {
                if self.inside(b, s) {
                    if let Some(d) = self.own_direction(s) {
                        return (d, Some(s));
                    }
                }
            }
        }
        (self.f.direction, None)
    }
}
