//! `tree`: a forest with every parent centred over its children.

use crate::LayoutError;

/// The rank (depth) of every shape and where it starts along its rank.
///
/// `cross[i]` is the size of shape `i` along a rank, `edges` are (parent, child)
/// pairs. The edges form a forest when no shape has two incoming edges and there is
/// no cycle (a self-loop is one); anything else is `NotAForest`. Roots and children
/// keep the order of the set. A subtree takes an interval of its rank that no other
/// subtree enters, so shapes of one rank are at least `gap` apart.
pub(crate) fn layout(
    cross: &[f64],
    edges: &[(usize, usize)],
    gap: f64,
) -> Result<(Vec<usize>, Vec<f64>), LayoutError> {
    let n = cross.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(p, c) in edges {
        if p == c || parent[c].is_some() {
            return Err(LayoutError::NotAForest);
        }
        parent[c] = Some(p);
        children[p].push(c);
    }
    for list in &mut children {
        list.sort_unstable();
    }

    // Parents before children, tree by tree. A cycle has no root and is never reached.
    let mut order = Vec::with_capacity(n);
    let mut depth = vec![0usize; n];
    for root in (0..n).filter(|&v| parent[v].is_none()) {
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            order.push(v);
            for &c in children[v].iter().rev() {
                depth[c] = depth[v] + 1;
                stack.push(c);
            }
        }
    }
    if order.len() != n {
        return Err(LayoutError::NotAForest);
    }

    // Bottom-up, in a frame of its own for each subtree, starting at 0: the subtree's
    // extent, where the shape itself starts, and where each child's frame starts.
    let mut extent = vec![0.0_f64; n];
    let mut own = vec![0.0_f64; n];
    let mut frame = vec![0.0_f64; n];
    for &v in order.iter().rev() {
        let kids = &children[v];
        let (Some(&first), Some(&last)) = (kids.first(), kids.last()) else {
            extent[v] = cross[v];
            continue;
        };
        let mut next = 0.0;
        for &c in kids {
            frame[c] = next;
            next += extent[c] + gap;
        }
        let span = next - gap;
        // Centred over the box of the children themselves.
        let lo = frame[first] + own[first];
        let hi = frame[last] + own[last] + cross[last];
        let start = (lo + hi) / 2.0 - cross[v] / 2.0;
        let shift = (-start).max(0.0);
        own[v] = start + shift;
        for &c in kids {
            frame[c] += shift;
        }
        extent[v] = (span + shift).max(own[v] + cross[v]);
    }

    // Top-down: frames to positions, the trees side by side.
    let mut base = vec![0.0_f64; n];
    let mut next = 0.0;
    for &v in &order {
        match parent[v] {
            Some(p) => base[v] = base[p] + frame[v],
            None => {
                base[v] = next;
                next += extent[v] + gap;
            }
        }
    }
    let at = (0..n).map(|v| base[v] + own[v]).collect();
    Ok((depth, at))
}
