// Ported from jgraph/drawio src/main/webapp/mxgraph/src/util/mxGuide.js (move,
// moveDistance, snapDistance, getDelta, getGuideTolerance, redrawDistanceGuides) and
// mxgraph/src/handler/mxGraphHandler.js (getGuideStates, getGuideState,
// getStateBounds, the isStateIgnored rule of start) with the page-centre guides of
// js/grapheditor/Graph.js, at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: rewritten in Rust; works in page units, with the zoom passed in where
// upstream measures in screen pixels; returns the guide lines instead of drawing.

//! Alignment and equal-distance guides for a move, following draw.io.

use diagrove_geom::{Point, Rect};

use crate::geometry::{js_round, snap_delta};

/// Something a moved selection can align with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideState {
    pub rect: Rect,
    /// False for the page sheets, whose centres are guides too.
    pub cell: bool,
}

/// A line to draw while a guide holds the selection.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideLine {
    pub from: Point,
    pub to: Point,
    /// Aligned with a page sheet rather than a shape.
    pub page: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guided {
    /// The move to make, in page units.
    pub delta: Point,
    /// Alignment lines.
    pub lines: Vec<GuideLine>,
    /// Equal-distance markers: pairs of points joined by a line with end ticks.
    pub distances: Vec<(Point, Point)>,
}

/// `mxGraphHandler.getGuideState`: a shape turned by a quarter has its extents
/// swapped around its centre.
pub fn guide_rect(rect: Rect, rotation: f64) -> Rect {
    let rot = ((rotation % 360.0) + 360.0) % 360.0;
    if rot % 180.0 == 90.0 {
        let c = rect.center();
        Rect::new(
            c.x - rect.height / 2.0,
            c.y - rect.width / 2.0,
            rect.height,
            rect.width,
        )
    } else {
        rect
    }
}

struct Axis {
    delta: f64,
    tolerance: f64,
    /// The state that won, with the coordinate it aligned on.
    winner: Option<(usize, f64)>,
    overridden: bool,
}

/// `mxGuide.move`: adjusts `delta` so that `bounds`, moved by it, aligns with one of
/// `states` or keeps equal distances to its neighbours, and otherwise snaps it to
/// the grid (`grid: None` with snapping off). `zoom` converts upstream's pixel
/// tolerances.
pub fn guide_move(
    states: &[GuideState],
    bounds: Rect,
    delta: Point,
    grid: Option<f64>,
    zoom: f64,
) -> Guided {
    let px = 1.0 / zoom;
    let base = grid.map_or(2.0, |g| g / 2.0);
    // Minimum of 2px keeps the guides usable at low zoom levels.
    let tt = (2.0 * px).max(base);
    let mut delta = delta;
    let mut out = Guided::default();

    let dist = move_distance(
        states,
        bounds,
        delta,
        (2.0 * px).max(tt / 2.0),
        px,
        &mut out,
    );
    let (dist_x, dist_y) = dist;
    if let Some(x) = dist_x {
        delta.x = x;
    }
    if let Some(y) = dist_y {
        delta.y = y;
    }

    let b = Rect::new(
        bounds.x + delta.x,
        bounds.y + delta.y,
        bounds.width,
        bounds.height,
    );
    let (left, right, center) = (b.x, b.right(), b.center().x);
    let (top, bottom, middle) = (b.y, b.bottom(), b.center().y);
    let nearer = |state: usize, current: Option<(usize, f64)>| match current {
        Some((current, _)) if current != state => {
            let d = |i: usize| {
                let c = states[i].rect.center();
                (c.x - center).powi(2) + (c.y - middle).powi(2)
            };
            d(state) < d(current)
        }
        _ => false,
    };
    let better = |d: f64, axis: &Axis, state: usize| {
        d < axis.tolerance || (d == axis.tolerance && nearer(state, axis.winner))
    };
    // Snaps the near side, centre or far side of the moved bounds to `value`.
    let snap_axis = |axis: &mut Axis,
                     value: f64,
                     state: usize,
                     center_align: bool,
                     (lo, mid, hi): (f64, f64, f64),
                     (origin, size): (f64, f64)| {
        let mut hit = false;
        if center_align {
            if better((value - mid).abs(), axis, state) {
                axis.delta = value - (origin + size / 2.0);
                axis.tolerance = (value - mid).abs();
                hit = true;
            }
        } else if better((value - lo).abs(), axis, state) {
            axis.delta = value - origin;
            axis.tolerance = (value - lo).abs();
            hit = true;
        } else if better((value - hi).abs(), axis, state) {
            axis.delta = value - origin - size;
            axis.tolerance = (value - hi).abs();
            hit = true;
        }
        if hit {
            axis.winner = Some((state, value));
            axis.overridden = true;
        }
    };

    let mut ax = Axis {
        delta: delta.x,
        tolerance: tt,
        winner: None,
        overridden: false,
    };
    let mut ay = Axis {
        delta: delta.y,
        tolerance: tt,
        winner: None,
        overridden: false,
    };
    for (i, state) in states.iter().enumerate() {
        let r = state.rect;
        let xs = (left, center, right);
        let xo = (bounds.x, bounds.width);
        snap_axis(&mut ax, r.center().x, i, true, xs, xo);
        snap_axis(&mut ax, r.x, i, false, xs, xo);
        snap_axis(&mut ax, r.right(), i, false, xs, xo);
        if !state.cell {
            snap_axis(&mut ax, r.center().x, i, false, xs, xo);
        }
        let ys = (top, middle, bottom);
        let yo = (bounds.y, bounds.height);
        snap_axis(&mut ay, r.center().y, i, true, ys, yo);
        snap_axis(&mut ay, r.y, i, false, ys, yo);
        snap_axis(&mut ay, r.bottom(), i, false, ys, yo);
        if !state.cell {
            snap_axis(&mut ay, r.center().y, i, false, ys, yo);
        }
    }
    delta = Point::new(ax.delta, ay.delta);

    // Equal distances win over conflicting alignments.
    if let Some(x) = dist_x {
        if delta.x != x {
            delta.x = x;
            ax.overridden = false;
        }
    }
    if let Some(y) = dist_y {
        if delta.y != y {
            delta.y = y;
            ay.overridden = false;
        }
    }

    // Moves the cells to the raster where no guide holds them.
    delta = snap_delta(
        delta,
        bounds,
        grid,
        (
            ax.overridden || dist_x.is_some(),
            ay.overridden || dist_y.is_some(),
        ),
    );
    // getDelta: page guides give whole units.
    let page_x = ax.winner.is_some_and(|(i, _)| !states[i].cell);
    let page_y = ay.winner.is_some_and(|(i, _)| !states[i].cell);
    if page_x {
        delta.x = js_round(bounds.x + delta.x) - bounds.x;
    }
    if page_y {
        delta.y = js_round(bounds.y + delta.y) - bounds.y;
    }

    if let (true, Some((i, value))) = (ax.overridden, ax.winner) {
        let r = states[i].rect;
        out.lines.push(GuideLine {
            from: Point::new(value, (bounds.y + delta.y).min(r.y)),
            to: Point::new(value, (bounds.bottom() + delta.y).max(r.bottom())),
            page: !states[i].cell,
        });
    }
    if let (true, Some((i, value))) = (ay.overridden, ay.winner) {
        let r = states[i].rect;
        out.lines.push(GuideLine {
            from: Point::new((bounds.x + delta.x).min(r.x), value),
            to: Point::new((bounds.right() + delta.x).max(r.right()), value),
            page: !states[i].cell,
        });
    }
    out.delta = delta;
    out
}

/// `mxGuide.moveDistance`: the delta per axis at which the moved bounds keep equal
/// distances with the cells in line with them.
fn move_distance(
    states: &[GuideState],
    bounds: Rect,
    delta: Point,
    tolerance: f64,
    px: f64,
    out: &mut Guided,
) -> (Option<f64>, Option<f64>) {
    let b = Rect::new(
        bounds.x + delta.x,
        bounds.y + delta.y,
        bounds.width,
        bounds.height,
    );
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    // A minimum distance of 4px avoids matches with a distance of 0.
    let gap = 4.0 * px;
    for state in states.iter().filter(|s| s.cell) {
        let s = state.rect;
        if ((b.x >= s.x && b.x <= s.right()) || (s.x >= b.x && s.x <= b.right()))
            && (b.y > s.bottom() + gap || b.bottom() + gap < s.y)
        {
            vertical.push((s, false));
        } else if ((b.y >= s.y && b.y <= s.bottom()) || (s.y >= b.y && s.y <= b.bottom()))
            && (b.x > s.right() + gap || b.right() + gap < s.x)
        {
            horizontal.push((s, false));
        }
    }
    let shift = 5.0 * px;
    let x = (horizontal.len() > 1)
        .then(|| snap_distance(horizontal, b, true, tolerance, shift, out))
        .flatten();
    let y = (vertical.len() > 1)
        .then(|| snap_distance(vertical, b, false, tolerance, shift, out))
        .flatten();
    (x.map(|x| x - bounds.x), y.map(|y| y - bounds.y))
}

/// `mxGuide.snapDistance`. Each entry is a rectangle and whether it is the moved
/// bounds.
fn snap_distance(
    mut cells: Vec<(Rect, bool)>,
    b: Rect,
    horizontal: bool,
    tolerance: f64,
    shift: f64,
    out: &mut Guided,
) -> Option<f64> {
    let pos = |r: &Rect| if horizontal { r.x } else { r.y };
    let len = |r: &Rect| if horizontal { r.width } else { r.height };
    cells.push((b, true));
    cells.sort_by(|a, c| pos(&a.0).total_cmp(&pos(&c.0)));

    let first_moving = cells[0].1;
    let last_moving = cells[cells.len() - 1].1;
    let mut passed = false;
    let mut eq_count = 0usize;
    let mut dist = 0.0;
    let mut fixed_dist = 0.0;
    let mut mid_dist = 0.0;

    // Uses the mid space as the target distance if the moved bounds are between
    // two cells.
    if !first_moving && !last_moving {
        for i in 1..cells.len() - 1 {
            if cells[i].1 {
                mid_dist =
                    (pos(&cells[i + 1].0) - pos(&cells[i - 1].0) - len(&cells[i - 1].0) - len(&b))
                        / 2.0;
                dist = mid_dist;
                fixed_dist = dist;
                break;
            }
        }
    }

    let mut i: isize = 0;
    while (i as usize) + 1 < cells.len() {
        let iu = i as usize;
        let (s1, s2) = (cells[iu], cells[iu + 1]);
        let moving = s1.1 || s2.1;
        let cur = pos(&s2.0) - pos(&s1.0) - len(&s1.0);
        passed = passed || s1.1;
        if dist == 0.0 && eq_count == 0 {
            dist = cur;
            eq_count = 1;
        } else if (dist - cur).abs()
            <= if moving || (iu == 1 && passed) {
                tolerance
            } else {
                0.0
            }
        {
            eq_count += 1;
        } else if eq_count > 1 && passed {
            // Stops and ignores the following cells.
            cells.truncate(iu + 1);
            break;
        } else if cells.len() - iu >= 3 && !passed {
            // Resets and starts counting again.
            eq_count = 0;
            dist = mid_dist;
            fixed_dist = dist;
            cells.drain(0..if iu == 0 { 1 } else { iu });
            i = -1;
        } else {
            break;
        }
        if fixed_dist == 0.0 && !moving {
            fixed_dist = cur;
            dist = fixed_dist;
        }
        i += 1;
    }

    // Three cells with the moved bounds in the middle have no fixed distance and
    // snap to the mid space instead.
    let mid_space = cells.len() == 3 && cells[1].1;
    if mid_space {
        fixed_dist = 0.0;
    }
    if !(eq_count > 1 && eq_count == cells.len() - 1 && (fixed_dist > 0.0 || mid_space)) {
        return None;
    }

    // Guides are drawn at the far side of the first cell that does not move.
    let first = cells[if cells[0].1 { 1 } else { 0 }].0;
    let cross = if horizontal {
        first.bottom()
    } else {
        first.right()
    };
    let mut points = Vec::new();
    let mut result = 0.0;
    if fixed_dist > 0.0 {
        for w in cells.windows(2) {
            let (s1, s2) = (w[0], w[1]);
            if s1.1 {
                result = js_round(pos(&s2.0) - len(&b) - fixed_dist);
                points.push(result + len(&b) + shift);
                points.push(pos(&s2.0) - shift);
            } else if s2.1 {
                points.push(pos(&s1.0) + len(&s1.0) + shift);
                result = js_round(pos(&s1.0) + len(&s1.0) + fixed_dist);
                points.push(result - shift);
            } else {
                points.push(pos(&s1.0) + len(&s1.0) + shift);
                points.push(pos(&s2.0) - shift);
            }
        }
    } else {
        let (s1, s3) = (cells[0].0, cells[2].0);
        result = js_round(pos(&s1) + len(&s1) + (pos(&s3) - pos(&s1) - len(&s1) - len(&b)) / 2.0);
        points.push(pos(&s1) + len(&s1) + shift);
        points.push(result - shift);
        points.push(result + len(&b) + shift);
        points.push(pos(&s3) - shift);
    }
    for pair in points.chunks_exact(2) {
        let at = |v: f64| {
            if horizontal {
                Point::new(v, cross)
            } else {
                Point::new(cross, v)
            }
        };
        out.distances.push((at(pair[0]), at(pair[1])));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: f64, y: f64, w: f64, h: f64) -> GuideState {
        GuideState {
            rect: Rect::new(x, y, w, h),
            cell: true,
        }
    }

    fn moved(states: &[GuideState], bounds: Rect, d: (f64, f64), grid: bool) -> (f64, f64) {
        let g = guide_move(
            states,
            bounds,
            Point::new(d.0, d.1),
            grid.then_some(10.0),
            1.0,
        );
        (g.delta.x, g.delta.y)
    }

    // The expected deltas were produced by running upstream's mxGuide.move from the
    // pinned commit in Node with the same states, bounds and deltas (scale 1).

    #[test]
    fn aligns_with_edges_and_centres_of_other_shapes() {
        let states = [
            cell(300.0, 103.0, 120.0, 60.0),
            cell(47.0, 400.0, 80.0, 40.0),
        ];
        let bounds = Rect::new(40.0, 80.0, 120.0, 60.0);
        // Top edges align (103), the x axis falls back to the grid.
        assert_eq!(moved(&states, bounds, (52.0, 21.0), true), (50.0, 23.0));
        // Left edges align with the second shape (47).
        assert_eq!(moved(&states, bounds, (9.0, 150.0), true), (7.0, 150.0));
        // Centres: the second shape's centre x is 87; ours is 100 + dx.
        assert_eq!(moved(&states, bounds, (-11.0, 150.0), true), (-13.0, 150.0));
        // Out of reach of any guide: plain grid snapping.
        assert_eq!(moved(&states, bounds, (64.0, 54.0), true), (60.0, 50.0));
    }

    #[test]
    fn without_the_grid_the_tolerance_is_two_units() {
        let states = [cell(300.0, 103.0, 120.0, 60.0)];
        let bounds = Rect::new(40.0, 80.0, 120.0, 60.0);
        assert_eq!(moved(&states, bounds, (52.4, 21.4), false), (52.0, 23.0));
        assert_eq!(moved(&states, bounds, (52.4, 19.4), false), (52.0, 19.0));
    }

    #[test]
    fn keeps_equal_distances_in_a_row() {
        // Three shapes 40 apart; a fourth dropped 38 after the last snaps to 40.
        let states = [
            cell(0.0, 0.0, 100.0, 50.0),
            cell(140.0, 0.0, 100.0, 50.0),
            cell(280.0, 0.0, 100.0, 50.0),
        ];
        let bounds = Rect::new(430.0, 7.0, 100.0, 50.0);
        let g = guide_move(&states, bounds, Point::new(-12.0, 0.0), Some(10.0), 1.0);
        assert_eq!((g.delta.x, g.delta.y), (-10.0, 0.0));
        assert_eq!(g.distances.len(), 3);
        // A column: two shapes 40 apart, the third 38 below; x aligns with them.
        let states = [cell(0.0, 0.0, 50.0, 50.0), cell(0.0, 90.0, 50.0, 50.0)];
        let bounds = Rect::new(3.0, 200.0, 50.0, 50.0);
        let g = guide_move(&states, bounds, Point::new(0.0, -22.0), Some(10.0), 1.0);
        assert_eq!((g.delta.x, g.delta.y), (-3.0, -20.0));
        assert_eq!(g.distances.len(), 2);
        // Two shapes and a gap that differs by more than the tolerance: grid only.
        let states = [cell(0.0, 0.0, 100.0, 50.0), cell(140.0, 0.0, 100.0, 50.0)];
        let bounds = Rect::new(300.0, 0.0, 100.0, 50.0);
        let g = guide_move(&states, bounds, Point::new(-17.0, 0.0), Some(10.0), 1.0);
        assert_eq!((g.delta.x, g.distances.len()), (-20.0, 0));
        // Between two shapes: grid only here too.
        let states = [cell(0.0, 0.0, 100.0, 50.0), cell(400.0, 0.0, 100.0, 50.0)];
        let bounds = Rect::new(180.0, 0.0, 100.0, 50.0);
        let g = guide_move(&states, bounds, Point::new(17.0, 0.0), Some(10.0), 1.0);
        assert_eq!((g.delta.x, g.distances.len()), (20.0, 0));
    }

    #[test]
    fn page_centres_are_guides_and_give_whole_units() {
        let states = [GuideState {
            rect: Rect::new(0.0, 0.0, 827.0, 1169.0),
            cell: false,
        }];
        let bounds = Rect::new(340.0, 80.0, 120.0, 60.0);
        // The page's centre x is 413.5; the shape's centre is 400 + dx.
        let g = guide_move(&states, bounds, Point::new(12.0, 3.0), Some(10.0), 1.0);
        assert_eq!((g.delta.x, g.delta.y), (14.0, 0.0));
        assert!(g.lines.iter().any(|l| l.page));
    }

    #[test]
    fn quarter_turned_shapes_swap_their_extents() {
        let r = guide_rect(Rect::new(100.0, 100.0, 120.0, 60.0), 90.0);
        assert_eq!(r, Rect::new(130.0, 70.0, 60.0, 120.0));
        let r = guide_rect(Rect::new(100.0, 100.0, 120.0, 60.0), 45.0);
        assert_eq!(r, Rect::new(100.0, 100.0, 120.0, 60.0));
    }
}
