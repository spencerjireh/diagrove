//! `grid`: rows of `ceil(sqrt(n))` shapes in the order given.

use crate::Box2;

/// The number of columns for `n` shapes: the smallest `c` with `c * c >= n`.
pub(crate) fn columns(n: usize) -> usize {
    let mut c = 0usize;
    while c.saturating_mul(c) < n {
        c += 1;
    }
    c
}

/// Top-left corners. A column is as wide as its widest shape and a row as high as its
/// highest; a shape is centred in its cell. Columns are `node` apart, rows `rank`.
pub(crate) fn layout(boxes: &[Box2], node: f64, rank: f64) -> Vec<(f64, f64)> {
    let cols = columns(boxes.len());
    if cols == 0 {
        return Vec::new();
    }
    let rows = boxes.len().div_ceil(cols);
    let mut widths = vec![0.0_f64; cols];
    let mut heights = vec![0.0_f64; rows];
    for (i, b) in boxes.iter().enumerate() {
        widths[i % cols] = widths[i % cols].max(b.width);
        heights[i / cols] = heights[i / cols].max(b.height);
    }
    let starts = |sizes: &[f64], gap: f64| -> Vec<f64> {
        let mut next = 0.0;
        sizes
            .iter()
            .map(|s| {
                let at = next;
                next += s + gap;
                at
            })
            .collect()
    };
    let xs = starts(&widths, node);
    let ys = starts(&heights, rank);
    boxes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let (c, r) = (i % cols, i / cols);
            (
                xs[c] + (widths[c] - b.width) / 2.0,
                ys[r] + (heights[r] - b.height) / 2.0,
            )
        })
        .collect()
}
