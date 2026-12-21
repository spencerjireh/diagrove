// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxEdgeStyle.js,
// with the elbow styles as replaced in src/main/webapp/js/grapheditor/Graph.js,
// the isometric style from src/main/webapp/js/grapheditor/Shapes.js and
// getPortConstraints / reversePortConstraints from
// src/main/webapp/mxgraph/src/util/mxUtils.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Edge styles: functions that add the intermediate points of an edge between its
//! two ends.
//!
//! Upstream computes in view coordinates and converts to model units where the
//! result must not depend on zoom. Diagrove always routes at scale 1 with no
//! translation, so both are the same here. Shapes whose outline does not reach
//! their bounds (clouds, rounded polygons, outline perimeters) have narrower
//! "channel bounds" upstream; none of those perimeters exist here yet, so the
//! channel is always the terminal's bounds.

use diagrove_geom::{Point, Rect};

use crate::{js_round, mask, Direction, Edge, Terminal};

/// Default jetty size and buffer around terminals (mxEdgeStyle.orthBuffer).
pub const ORTH_BUFFER: f64 = 10.0;

/// Default first-segment length of the entity relation style
/// (mxConstants.ENTITY_SEGMENT).
pub const ENTITY_SEGMENT: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeStyle {
    Orthogonal,
    Segment,
    Elbow,
    SideToSide,
    TopToBottom,
    EntityRelation,
    Loop,
    Isometric,
}

impl EdgeStyle {
    /// Maps an `edgeStyle` (or `loopStyle`) value to its router. Values that are
    /// not registered upstream (including `none`) give `None`: no edge style.
    pub fn from_style(name: &str) -> Option<EdgeStyle> {
        match name {
            "orthogonalEdgeStyle" => Some(EdgeStyle::Orthogonal),
            "segmentEdgeStyle" => Some(EdgeStyle::Segment),
            "elbowEdgeStyle" => Some(EdgeStyle::Elbow),
            "sideToSideEdgeStyle" => Some(EdgeStyle::SideToSide),
            "topToBottomEdgeStyle" => Some(EdgeStyle::TopToBottom),
            "entityRelationEdgeStyle" => Some(EdgeStyle::EntityRelation),
            "loopEdgeStyle" => Some(EdgeStyle::Loop),
            "isometricEdgeStyle" => Some(EdgeStyle::Isometric),
            _ => None,
        }
    }

    /// Whether floating ends are projected orthogonally onto the perimeter when the
    /// edge does not set `orthogonal` itself (mxGraph.isOrthogonalEdgeStyle).
    pub fn is_orthogonal(self) -> bool {
        matches!(
            self,
            EdgeStyle::Segment
                | EdgeStyle::Elbow
                | EdgeStyle::SideToSide
                | EdgeStyle::TopToBottom
                | EdgeStyle::EntityRelation
                | EdgeStyle::Orthogonal
        )
    }
}

/// Resolves `sourceJettySize` / `targetJettySize` (mxEdgeStyle.getJettySize).
///
/// `value` is the style value that applies to this end: the end's own key if set,
/// otherwise `jettySize`, otherwise `None`. `arrow` and `arrow_size` are the marker
/// at this end and its size, used for `auto`.
pub fn jetty_size(value: Option<&str>, arrow: &str, arrow_size: f64) -> f64 {
    match value.map(str::trim) {
        None => ORTH_BUFFER,
        Some("auto") => {
            if arrow != "none" {
                ((arrow_size + ORTH_BUFFER) / ORTH_BUFFER).ceil().max(2.0) * ORTH_BUFFER
            } else {
                2.0 * ORTH_BUFFER
            }
        }
        Some(v) => v
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .unwrap_or(ORTH_BUFFER),
    }
}

/// What an edge style reads besides the terminals: the edge's style and the ends
/// that are already fixed.
pub(crate) struct Ctx<'a> {
    pub edge: &'a Edge,
    pub p0: Option<Point>,
    pub pe: Option<Point>,
}

/// Runs `style`. `result` holds the first point of the edge (possibly unknown) and
/// receives the intermediate points.
pub(crate) fn apply(
    style: EdgeStyle,
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    match style {
        EdgeStyle::Orthogonal => orth_connector(cx, source, target, hints, result),
        EdgeStyle::Segment => segment_connector(cx, source, target, hints, result),
        EdgeStyle::Elbow => elbow_connector(cx, source, target, hints, result),
        EdgeStyle::SideToSide => side_to_side(cx, source, target, hints, result),
        EdgeStyle::TopToBottom => top_to_bottom(cx, source, target, hints, result),
        EdgeStyle::EntityRelation => entity_relation(cx, source, target, result),
        EdgeStyle::Loop => loop_style(cx, source, hints, result),
        EdgeStyle::Isometric => isometric_connector(cx, source, target, hints, result),
    }
}

/// mxUtils.contains: borders count as inside.
fn contains(r: &Rect, x: f64, y: f64) -> bool {
    r.x <= x && r.right() >= x && r.y <= y && r.bottom() >= y
}

fn round10(v: f64) -> f64 {
    js_round(v * 10.0) / 10.0
}

fn round10_point(p: Point) -> Point {
    Point::new(round10(p.x), round10(p.y))
}

/// mxEdgeStyle.scaleCellState at scale 1: the bounds rounded to a tenth.
fn scale_state(t: &Terminal) -> Terminal {
    let b = t.bounds;
    Terminal {
        bounds: Rect::new(
            round10(b.x),
            round10(b.y),
            round10(b.width),
            round10(b.height),
        ),
        ..*t
    }
}

/// mxUtils.reversePortConstraints: swaps west with east and north with south.
fn reverse_port_constraints(constraint: u32) -> u32 {
    ((constraint & mask::WEST) << 3)
        | ((constraint & mask::NORTH) << 1)
        | ((constraint & mask::SOUTH) >> 1)
        | ((constraint & mask::EAST) >> 3)
}

/// mxUtils.getPortConstraints: the sides of `terminal` this edge may use.
fn port_constraints(terminal: &Terminal, edge: &Edge, source: bool, default: u32) -> u32 {
    let value = terminal.port_constraint.or(if source {
        edge.source_port_constraint
    } else {
        edge.target_port_constraint
    });
    let Some(directions) = value else {
        return default;
    };

    let mut rotation = 0.0;
    if terminal.port_constraint_rotation {
        rotation = terminal.rotation % 360.0;
        if rotation > 180.0 {
            rotation -= 360.0;
        } else if rotation <= -180.0 {
            rotation += 360.0;
        }
    }
    let mut quad = 0;
    if rotation > 45.0 {
        quad = 1;
        if rotation >= 135.0 {
            quad = 2;
        }
    } else if rotation < -45.0 {
        quad = 3;
        if rotation <= -135.0 {
            quad = 2;
        }
    }

    use mask::{EAST, NORTH, SOUTH, WEST};
    let mut out = mask::NONE;
    if directions & NORTH != 0 {
        out |= [NORTH, EAST, SOUTH, WEST][quad];
    }
    if directions & WEST != 0 {
        out |= [WEST, NORTH, EAST, SOUTH][quad];
    }
    if directions & SOUTH != 0 {
        out |= [SOUTH, WEST, NORTH, EAST][quad];
    }
    if directions & EAST != 0 {
        out |= [EAST, SOUTH, WEST, NORTH][quad];
    }
    out
}

/// Entity relation style, as used in database schema diagrams: leaves and enters
/// the terminals horizontally with a fixed first segment.
fn entity_relation(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    result: &mut Vec<Option<Point>>,
) {
    let segment = cx.edge.segment.unwrap_or(ENTITY_SEGMENT);
    let (p0, pe) = (cx.p0, cx.pe);

    let mut is_source_left = false;
    if let Some(s) = source {
        if let Some(rx) = s.relative_x {
            is_source_left = rx <= 0.5;
        } else if let Some(t) = target {
            is_source_left = pe.map_or(t.bounds.right(), |p| p.x) < p0.map_or(s.bounds.x, |p| p.x);
        }
    }

    let source_state = if let Some(p) = p0 {
        Terminal::at(p)
    } else if let Some(s) = source {
        let constraint = port_constraints(s, cx.edge, true, mask::NONE);
        if constraint != mask::NONE && constraint != mask::WEST + mask::EAST {
            is_source_left = constraint == mask::WEST;
        }
        *s
    } else {
        return;
    };

    let mut is_target_left = true;
    if let Some(t) = target {
        if let Some(rx) = t.relative_x {
            is_target_left = rx <= 0.5;
        } else {
            is_target_left =
                p0.map_or(source_state.bounds.right(), |p| p.x) < pe.map_or(t.bounds.x, |p| p.x);
        }
    }

    let target_state = if let Some(p) = pe {
        Terminal::at(p)
    } else if let Some(t) = target {
        let constraint = port_constraints(t, cx.edge, false, mask::NONE);
        if constraint != mask::NONE && constraint != mask::WEST + mask::EAST {
            is_target_left = constraint == mask::WEST;
        }
        *t
    } else {
        return;
    };

    let (sb, tb) = (source_state.bounds, target_state.bounds);
    let x0 = if is_source_left { sb.x } else { sb.right() };
    let y0 = source_state.routing_center_y();
    let xe = if is_target_left { tb.x } else { tb.right() };
    let ye = target_state.routing_center_y();

    let dep = Point::new(x0 + if is_source_left { -segment } else { segment }, y0);
    let arr = Point::new(xe + if is_target_left { -segment } else { segment }, ye);

    if is_source_left == is_target_left {
        // Both leave on the same side: go around.
        let x = if is_source_left {
            x0.min(xe) - segment
        } else {
            x0.max(xe) + segment
        };
        result.push(Some(Point::new(x, y0)));
        result.push(Some(Point::new(x, ye)));
    } else if (dep.x < arr.x) == is_source_left {
        let mid_y = y0 + (ye - y0) / 2.0;
        result.push(Some(dep));
        result.push(Some(Point::new(dep.x, mid_y)));
        result.push(Some(Point::new(arr.x, mid_y)));
        result.push(Some(arr));
    } else {
        result.push(Some(dep));
        result.push(Some(arr));
    }
}

/// Self-reference: a bracket next to one side of the terminal.
fn loop_style(
    cx: &Ctx,
    source: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    if cx.p0.is_some() && cx.pe.is_some() {
        result.extend(hints.iter().copied().map(Some));
        return;
    }
    let Some(s) = source else {
        return;
    };
    let b = s.bounds;
    let pt = hints.first().copied().filter(|p| !contains(&b, p.x, p.y));

    let (mut x, mut dx, mut y, mut dy) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let seg = cx.edge.segment.unwrap_or(cx.edge.grid_size);
    let dir = cx.edge.loop_direction;

    if matches!(dir, Direction::North | Direction::South) {
        x = s.routing_center_x();
        dx = seg;
    } else {
        y = s.routing_center_y();
        dy = seg;
    }

    match pt {
        Some(p) if p.x >= b.x && p.x <= b.right() => {
            x = s.routing_center_x();
            dx = (x - p.x).abs().max(dy);
            y = p.y;
            dy = 0.0;
        }
        Some(p) => {
            x = p.x;
            dy = (y - p.y).abs().max(dy);
        }
        None => match dir {
            Direction::North => y = b.y - 2.0 * dx,
            Direction::South => y = b.bottom() + 2.0 * dx,
            Direction::East => x = b.x - 2.0 * dy,
            Direction::West => x = b.right() + 2.0 * dy,
        },
    }

    result.push(Some(Point::new(x - dx, y - dy)));
    result.push(Some(Point::new(x + dx, y + dy)));
}

/// Elbow style: side to side, or top to bottom when the terminals overlap
/// horizontally or `elbow=vertical` is set.
fn elbow_connector(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    let mut vertical = false;
    let mut horizontal = false;

    if let (Some(s), Some(t)) = (source, target) {
        let (s, t) = (s.bounds, t.bounds);
        if let Some(pt) = hints.first() {
            let left = s.x.min(t.x);
            let right = s.right().max(t.right());
            let top = s.y.min(t.y);
            let bottom = s.bottom().max(t.bottom());
            vertical = pt.y < top || pt.y > bottom;
            horizontal = pt.x < left || pt.x > right;
        } else {
            let left = s.x.max(t.x);
            let right = s.right().min(t.right());
            vertical = left == right;
            if !vertical {
                let top = s.y.max(t.y);
                let bottom = s.bottom().min(t.bottom());
                horizontal = top == bottom;
            }
        }
    }

    if !horizontal && (vertical || cx.edge.elbow_vertical) {
        top_to_bottom(cx, source, target, hints, result);
    } else {
        side_to_side(cx, source, target, hints, result);
    }
}

/// The terminals as the elbow styles see them: ends that are already known
/// replace the terminal by an empty state at that point.
fn elbow_states(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
) -> Option<(Terminal, Terminal)> {
    let s = cx.p0.map(Terminal::at).or(source.copied())?;
    let t = cx.pe.map(Terminal::at).or(target.copied())?;
    Some((s, t))
}

/// Vertical elbow: one vertical segment between the terminals.
fn side_to_side(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    let pt = hints.first().copied();
    let Some((source, target)) = elbow_states(cx, source, target) else {
        return;
    };
    let (sb, tb) = (source.bounds, target.bounds);
    let start_len = result.len();

    let l = sb.x.max(tb.x);
    let r = sb.right().min(tb.right());
    let x = pt.map_or_else(|| js_round(r + (l - r) / 2.0), |p| p.x);

    let mut y1 = source.routing_center_y();
    let mut y2 = target.routing_center_y();
    if let Some(p) = pt {
        if p.y >= sb.y && p.y <= sb.bottom() {
            y1 = p.y;
        }
        if p.y >= tb.y && p.y <= tb.bottom() {
            y2 = p.y;
        }
    }

    if !contains(&tb, x, y1) && !contains(&sb, x, y1) {
        result.push(Some(Point::new(x, y1)));
    }
    if !contains(&tb, x, y2) && !contains(&sb, x, y2) {
        result.push(Some(Point::new(x, y2)));
    }

    if result.len() == start_len {
        if let Some(p) = pt {
            if !contains(&tb, x, p.y) && !contains(&sb, x, p.y) {
                result.push(Some(Point::new(x, p.y)));
            }
        } else {
            let t = sb.y.max(tb.y);
            let b = sb.bottom().min(tb.bottom());
            result.push(Some(Point::new(x, t + (b - t) / 2.0)));
        }
    }
}

/// Horizontal elbow: one horizontal segment between the terminals.
fn top_to_bottom(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    let pt = hints.first().copied();
    let Some((source, target)) = elbow_states(cx, source, target) else {
        return;
    };
    let (sb, tb) = (source.bounds, target.bounds);
    let start_len = result.len();

    let t = sb.y.max(tb.y);
    let b = sb.bottom().min(tb.bottom());

    let mut x = source.routing_center_x();
    if let Some(p) = pt {
        if p.x >= sb.x && p.x <= sb.right() {
            x = p.x;
        }
    }
    let y = pt.map_or_else(|| js_round(b + (t - b) / 2.0), |p| p.y);

    if !contains(&tb, x, y) && !contains(&sb, x, y) {
        result.push(Some(Point::new(x, y)));
    }

    x = match pt {
        Some(p) if p.x >= tb.x && p.x <= tb.right() => p.x,
        _ => target.routing_center_x(),
    };
    if !contains(&tb, x, y) && !contains(&sb, x, y) {
        result.push(Some(Point::new(x, y)));
    }

    if result.len() == start_len {
        if let Some(p) = pt {
            if !contains(&tb, p.x, y) && !contains(&sb, p.x, y) {
                result.push(Some(Point::new(p.x, y)));
            }
        } else {
            let l = sb.x.max(tb.x);
            let r = sb.right().min(tb.right());
            result.push(Some(Point::new(l + (r - l) / 2.0, y)));
        }
    }
}

/// Isometric style: segments along the two isometric axes (30 degrees off the
/// horizontal), through the first waypoint or the midpoint.
fn isometric_connector(
    cx: &Ctx,
    source: Option<&Terminal>,
    target: Option<&Terminal>,
    hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    let p0 = cx.p0.or(source.map(|s| s.bounds.center()));
    let pe = cx.pe.or(target.map(|t| t.bounds.center()));
    let (Some(p0), Some(pe)) = (p0, pe) else {
        return;
    };

    // Unit vectors of the isometric axes: (1, 0) turned by -30 and -150 degrees.
    let (a2, a1) = (-30.0_f64).to_radians().sin_cos();
    let (b2, b1) = (-150.0_f64).to_radians().sin_cos();
    // The `elbow` key is shared with the elbow style. Upstream takes the other
    // axis first for any value except `horizontal`; only `vertical` does here.
    let elbow = !cx.edge.elbow_vertical;

    let mut last = p0;
    let mut iso_line_to = |x: f64, y: f64, both: bool, result: &mut Vec<Option<Point>>| {
        let c1 = x - last.x;
        let c2 = y - last.y;
        // Solves for the isometric base vectors.
        let h = (b2 * c1 - b1 * c2) / (a1 * b2 - a2 * b1);
        let v = (a2 * c1 - a1 * c2) / (a2 * b1 - a1 * b2);
        let h_step = Point::new(a1 * h, a2 * h);
        let v_step = Point::new(b1 * v, b2 * v);
        let (first, second) = if elbow {
            (h_step, v_step)
        } else {
            (v_step, h_step)
        };
        if both {
            last = last + first;
            result.push(Some(last));
        }
        last = last + second;
        result.push(Some(last));
    };

    let pt = hints.first().copied().unwrap_or(Point::new(
        p0.x + (pe.x - p0.x) / 2.0,
        p0.y + (pe.y - p0.y) / 2.0,
    ));
    iso_line_to(pt.x, pt.y, true, result);
    iso_line_to(pe.x, pe.y, false, result);
}

/// Orthogonal style through explicit waypoints: segments alternate between
/// horizontal and vertical, each waypoint fixing one coordinate.
fn segment_connector(
    cx: &Ctx,
    source_scaled: Option<&Terminal>,
    target_scaled: Option<&Terminal>,
    control_hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    let first = cx.p0.map(round10_point);
    let last = cx.pe.map(round10_point);
    let source = source_scaled.map(scale_state);
    let target = target_scaled.map(scale_state);
    let source_channel = source.map(|s| s.bounds);
    let target_channel = target.map(|t| t.bounds);
    let tol = 1.0;

    // Points in model units, filtered before they are added to the result.
    let mut temp_points: Vec<Point> = Vec::new();
    let mut last_pushed: Option<Point> = result.first().copied().flatten();
    // Whether the first segment leaving the source is horizontal.
    let mut horizontal = true;
    let hint: Option<Point>;

    let mut pt = match (first, &source) {
        (None, Some(s)) => Some(Point::new(s.routing_center_x(), s.routing_center_y())),
        (p, _) => p,
    };

    // Upstream only assigns the end point it later compares against when there
    // are waypoints.
    let mut pe: Option<Point> = None;

    let outside_h = |fixed: Option<Point>, channel: Option<Rect>, h: Point| match fixed {
        Some(p) => p.y != h.y,
        None => channel.is_some_and(|c| h.y < c.y || h.y > c.bottom()),
    };
    let outside_v = |fixed: Option<Point>, channel: Option<Rect>, h: Point| match fixed {
        Some(p) => p.x != h.x,
        None => channel.is_some_and(|c| h.x < c.x || h.x > c.right()),
    };

    if !control_hints.is_empty() {
        let mut hints: Vec<Point> = control_hints.to_vec();

        // Aligns the first and last hint to fixed points.
        if let Some(p) = pt {
            if (hints[0].x - p.x).abs() < tol {
                hints[0].x = p.x;
            }
            if (hints[0].y - p.y).abs() < tol {
                hints[0].y = p.y;
            }
        }
        pe = last;
        if let Some(p) = pe {
            let n = hints.len() - 1;
            if (hints[n].x - p.x).abs() < tol {
                hints[n].x = p.x;
            }
            if (hints[n].y - p.y).abs() < tol {
                hints[n].y = p.y;
            }
        }

        let mut h = hints[0];

        let mut current_pt = first;
        let mut current_channel = if current_pt.is_some() {
            None
        } else {
            source_channel
        };
        let mut current_hint = h;

        // Checks alignment with fixed points and with the channels of the
        // terminals, at the source and target segments only.
        for i in 0..2 {
            let fixed_vert_align = current_pt.is_some_and(|p| p.x == current_hint.x);
            let fixed_hoz_align = current_pt.is_some_and(|p| p.y == current_hint.y);
            let in_hoz_chan = current_channel
                .is_some_and(|c| current_hint.y >= c.y && current_hint.y <= c.bottom());
            let in_vert_chan = current_channel
                .is_some_and(|c| current_hint.x >= c.x && current_hint.x <= c.right());

            let hoz_chan = fixed_hoz_align || (current_pt.is_none() && in_hoz_chan);
            let vert_chan = fixed_vert_align || (current_pt.is_none() && in_vert_chan);

            // A hint in both channels of a floating end, or exactly on a fixed
            // point, says nothing about the source: try the target end.
            let undecided =
                i == 0 && ((hoz_chan && vert_chan) || (fixed_vert_align && fixed_hoz_align));
            if !undecided {
                if current_pt.is_some()
                    && !fixed_hoz_align
                    && !fixed_vert_align
                    && (in_hoz_chan || in_vert_chan)
                {
                    horizontal = !in_hoz_chan;
                    break;
                }
                if vert_chan || hoz_chan {
                    horizontal = hoz_chan;
                    if i == 1 {
                        // Works back from the target end.
                        horizontal = if hints.len() % 2 == 0 {
                            hoz_chan
                        } else {
                            vert_chan
                        };
                    }
                    break;
                }
            }

            current_pt = last;
            current_channel = if current_pt.is_some() {
                None
            } else {
                target_channel
            };
            // A single waypoint that sits exactly on a fixed end point is removed
            // on the first pass, which leaves no hints on the second. Upstream then
            // reads `hints[hints.length - 1]` as undefined and never uses it;
            // indexing would panic here.
            if let Some(&last_hint) = hints.last() {
                current_hint = last_hint;
            }

            if fixed_vert_align && fixed_hoz_align {
                hints.remove(0);
            }
        }

        let Some(mut p) = pt else {
            return;
        };

        if horizontal && outside_h(first, source_channel, h) {
            temp_points.push(Point::new(p.x, h.y));
        } else if !horizontal && outside_v(first, source_channel, h) {
            temp_points.push(Point::new(h.x, p.y));
        }

        if horizontal {
            p.y = h.y;
        } else {
            p.x = h.x;
        }

        for next_hint in &hints {
            horizontal = !horizontal;
            h = *next_hint;
            if horizontal {
                p.y = h.y;
            } else {
                p.x = h.x;
            }
            temp_points.push(p);
        }
        hint = Some(h);
    } else {
        hint = pt;
        horizontal = true;
    }

    // Adds the last point.
    pt = match (last, &target) {
        (None, Some(t)) => Some(Point::new(t.routing_center_x(), t.routing_center_y())),
        (p, _) => p,
    };
    if let (Some(p), Some(h)) = (pt, hint) {
        if horizontal && outside_h(last, target_channel, h) {
            temp_points.push(Point::new(p.x, h.y));
        } else if !horizontal && outside_v(last, target_channel, h) {
            temp_points.push(Point::new(h.x, p.y));
        }
    }

    // Bends inside the terminals are dropped, unless a self-loop asks to keep them.
    if !(cx.edge.is_loop && cx.edge.inner_loop_waypoints) {
        if let (None, Some(c)) = (first, source_channel) {
            while temp_points.first().is_some_and(|p| contains(&c, p.x, p.y)) {
                temp_points.remove(0);
            }
        }
        if let (None, Some(c)) = (last, target_channel) {
            while temp_points.last().is_some_and(|p| contains(&c, p.x, p.y)) {
                temp_points.pop();
            }
        }
    }

    // Adds the points that are at least the tolerance away from the previous one.
    for p in temp_points {
        let p = round10_point(p);
        let far = last_pushed.is_none_or(|l| (l.x - p.x).abs() >= tol || (l.y - p.y).abs() >= tol);
        if far {
            result.push(Some(p));
            last_pushed = Some(p);
        }
    }

    // Removes the last point if it is within the tolerance of the end point and
    // lines up the one before it.
    if let (Some(pe), Some(Some(l))) = (pe, result.last().copied()) {
        if (pe.x - l.x).abs() <= tol && (pe.y - l.y).abs() <= tol {
            result.pop();
            if let Some(Some(prev)) = result.last_mut() {
                if (prev.x - pe.x).abs() < tol {
                    prev.x = pe.x;
                }
                if (prev.y - pe.y).abs() < tol {
                    prev.y = pe.y;
                }
            }
        }
    }
}

// Route pattern entries: the low four bits are a direction, the rest are flags.
const SIDE_MASK: u32 = 480;
const CENTER_MASK: u32 = 512;
const SOURCE_MASK: u32 = 1024;
const TARGET_MASK: u32 = 2048;

const DIR_VECTORS: [[f64; 2]; 7] = [
    [-1.0, 0.0],
    [0.0, -1.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [-1.0, 0.0],
    [0.0, -1.0],
    [1.0, 0.0],
];

/// Routes indexed by the side the edge leaves the source on and the side it
/// enters the target on, both relative to the quadrant the target lies in.
const ROUTE_PATTERNS: [[&[u32]; 4]; 4] = [
    [
        &[513, 2308, 2081, 2562],
        &[513, 1090, 514, 2184, 2114, 2561],
        &[513, 1090, 514, 2564, 2184, 2562],
        &[513, 2308, 2561, 1090, 514, 2568, 2308],
    ],
    [
        &[514, 1057, 513, 2308, 2081, 2562],
        &[514, 2184, 2114, 2561],
        &[514, 2184, 2562, 1057, 513, 2564, 2184],
        &[514, 1057, 513, 2568, 2308, 2561],
    ],
    [
        &[1090, 514, 1057, 513, 2308, 2081, 2562],
        &[2114, 2561],
        &[1090, 2562, 1057, 513, 2564, 2184],
        &[1090, 514, 1057, 513, 2308, 2561, 2568],
    ],
    [
        &[2081, 2562],
        &[1057, 513, 1090, 514, 2184, 2114, 2561],
        &[1057, 513, 1090, 514, 2184, 2562, 2564],
        &[1057, 2561, 1090, 514, 2568, 2308],
    ],
];

/// Local orthogonal router: picks the sides to leave and enter on from the
/// relative position of the terminals and their port constraints, then follows a
/// fixed pattern of moves for that combination.
fn orth_connector(
    cx: &Ctx,
    source_scaled: Option<&Terminal>,
    target_scaled: Option<&Terminal>,
    control_hints: &[Point],
    result: &mut Vec<Option<Point>>,
) {
    use mask::{EAST, NORTH, SOUTH, WEST};

    let p0 = cx.p0.map(round10_point);
    let pe = cx.pe.map(round10_point);
    let source = source_scaled.map(scale_state);
    let target = target_scaled.map(scale_state);

    let source_buffer = cx.edge.source_jetty;
    let target_buffer = cx.edge.target_jetty;
    // Upstream widens both buffers for self-loops, but compares the scaled copies
    // of the terminals, which are never the same object, so that never applies.
    let total_buffer = target_buffer + source_buffer;

    // Fixed points closer than the buffers fall back to the segment connector,
    // as do edges with waypoints.
    let mut too_short = false;
    if let (Some(a), Some(b)) = (p0, pe) {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        too_short = dx * dx + dy * dy < total_buffer * total_buffer;
    }
    if too_short || !control_hints.is_empty() {
        segment_connector(cx, source_scaled, target_scaled, control_hints, result);
        return;
    }

    let rect_of = |t: &Option<Terminal>, p: Option<Point>| -> Option<Rect> {
        match (t, p) {
            (Some(t), _) => Some(t.bounds),
            (None, Some(p)) => Some(Rect::new(p.x, p.y, 1.0, 1.0)),
            (None, None) => None,
        }
    };
    let (Some(mut source_rect), Some(mut target_rect)) =
        (rect_of(&source, p0), rect_of(&target, pe))
    else {
        return;
    };

    // Sides of the source and target that the edge may connect to.
    let mut port_constraint = [mask::ALL, mask::ALL];
    if let Some(s) = &source {
        port_constraint[0] = port_constraints(s, cx.edge, true, mask::ALL);
        if s.rotation != 0.0 && s.rotation.to_radians().is_finite() {
            source_rect = source_rect.rotated_bounds(s.rotation);
        }
    }
    if let Some(t) = &target {
        port_constraint[1] = port_constraints(t, cx.edge, false, mask::ALL);
        if t.rotation != 0.0 && t.rotation.to_radians().is_finite() {
            target_rect = target_rect.rotated_bounds(t.rotation);
        }
    }

    if source_rect.width == 0.0
        || source_rect.height == 0.0
        || target_rect.width == 0.0
        || target_rect.height == 0.0
    {
        return;
    }

    let mut dir = [0_u32, 0_u32];

    // geo -> [source, target] [x, y, width, height]
    let geo = [
        [
            source_rect.x,
            source_rect.y,
            source_rect.width,
            source_rect.height,
        ],
        [
            target_rect.x,
            target_rect.y,
            target_rect.width,
            target_rect.height,
        ],
    ];
    let buffer = [source_buffer, target_buffer];

    let mut limits = [[0.0_f64; 9]; 2];
    for i in 0..2 {
        limits[i][1] = geo[i][0] - buffer[i];
        limits[i][2] = geo[i][1] - buffer[i];
        limits[i][4] = geo[i][0] + geo[i][2] + buffer[i];
        limits[i][8] = geo[i][1] + geo[i][3] + buffer[i];
    }

    // Works out which quadrant the target is in.
    let source_cen_x = geo[0][0] + geo[0][2] / 2.0;
    let source_cen_y = geo[0][1] + geo[0][3] / 2.0;
    let target_cen_x = geo[1][0] + geo[1][2] / 2.0;
    let target_cen_y = geo[1][1] + geo[1][3] / 2.0;
    let dx = source_cen_x - target_cen_x;
    let dy = source_cen_y - target_cen_y;

    // 0 | 1
    // -----
    // 3 | 2
    let mut quad: u32 = 0;
    if dx < 0.0 {
        quad = if dy < 0.0 { 2 } else { 1 };
    } else if dy <= 0.0 {
        quad = 3;
        // Special case on x = 0 and negative y.
        if dx == 0.0 {
            quad = 2;
        }
    }

    // Connection constraints: where on each terminal the edge is attached, and
    // the side that implies for a fixed point on the border.
    let mut constraint = [[0.5_f64, 0.5], [0.5, 0.5]];
    if source.is_none() {
        constraint[0] = [0.0, 0.0];
    }
    if target.is_none() {
        constraint[1] = [0.0, 0.0];
    }
    let mut current_term = if source.is_some() { p0 } else { None };
    for i in 0..2 {
        if let Some(ct) = current_term {
            constraint[i][0] = (ct.x - geo[i][0]) / geo[i][2];
            if (ct.x - geo[i][0]).abs() <= 1.0 {
                dir[i] = WEST;
            } else if (ct.x - geo[i][0] - geo[i][2]).abs() <= 1.0 {
                dir[i] = EAST;
            }

            constraint[i][1] = (ct.y - geo[i][1]) / geo[i][3];
            if (ct.y - geo[i][1]).abs() <= 1.0 {
                dir[i] = NORTH;
            } else if (ct.y - geo[i][1] - geo[i][3]).abs() <= 1.0 {
                dir[i] = SOUTH;
            }
        }
        current_term = if target.is_some() { pe } else { None };
    }

    let source_top_dist = geo[0][1] - (geo[1][1] + geo[1][3]);
    let source_left_dist = geo[0][0] - (geo[1][0] + geo[1][2]);
    let source_bottom_dist = geo[1][1] - (geo[0][1] + geo[0][3]);
    let source_right_dist = geo[1][0] - (geo[0][0] + geo[0][2]);

    let mut vertex_separations = [0.0_f64; 5];
    vertex_separations[1] = (source_left_dist - total_buffer).max(0.0);
    vertex_separations[2] = (source_top_dist - total_buffer).max(0.0);
    vertex_separations[4] = (source_bottom_dist - total_buffer).max(0.0);
    vertex_separations[3] = (source_right_dist - total_buffer).max(0.0);

    // Preferred sides by the relative position of the terminals, in preferred and
    // available order.
    let mut hor_pref = [0_u32; 2];
    let mut vert_pref = [0_u32; 2];
    hor_pref[0] = if source_left_dist >= source_right_dist {
        WEST
    } else {
        EAST
    };
    vert_pref[0] = if source_top_dist >= source_bottom_dist {
        NORTH
    } else {
        SOUTH
    };
    hor_pref[1] = reverse_port_constraints(hor_pref[0]);
    vert_pref[1] = reverse_port_constraints(vert_pref[0]);

    let preferred_horiz_dist = source_left_dist.max(source_right_dist);
    let preferred_vert_dist = source_top_dist.max(source_bottom_dist);

    let mut pref_ordering = [[0_u32; 2]; 2];
    let mut preferred_order_set = false;

    // If the preferred port is not available, switch it.
    for i in 0..2 {
        if dir[i] != 0 {
            continue;
        }
        if hor_pref[i] & port_constraint[i] == 0 {
            hor_pref[i] = reverse_port_constraints(hor_pref[i]);
        }
        if vert_pref[i] & port_constraint[i] == 0 {
            vert_pref[i] = reverse_port_constraints(vert_pref[i]);
        }
        pref_ordering[i][0] = vert_pref[i];
        pref_ordering[i][1] = hor_pref[i];
    }

    if preferred_vert_dist > 0.0 && preferred_horiz_dist > 0.0 {
        // Possibility of a two segment connection.
        if hor_pref[0] & port_constraint[0] > 0 && vert_pref[1] & port_constraint[1] > 0 {
            pref_ordering[0][0] = hor_pref[0];
            pref_ordering[0][1] = vert_pref[0];
            pref_ordering[1][0] = vert_pref[1];
            pref_ordering[1][1] = hor_pref[1];
            preferred_order_set = true;
        } else if vert_pref[0] & port_constraint[0] > 0 && hor_pref[1] & port_constraint[1] > 0 {
            pref_ordering[0][0] = vert_pref[0];
            pref_ordering[0][1] = hor_pref[0];
            pref_ordering[1][0] = hor_pref[1];
            pref_ordering[1][1] = vert_pref[1];
            preferred_order_set = true;
        }
    }

    if preferred_vert_dist > 0.0 && !preferred_order_set {
        pref_ordering[0][0] = vert_pref[0];
        pref_ordering[0][1] = hor_pref[0];
        pref_ordering[1][0] = vert_pref[1];
        pref_ordering[1][1] = hor_pref[1];
        preferred_order_set = true;
    }

    if preferred_horiz_dist > 0.0 && !preferred_order_set {
        pref_ordering[0][0] = hor_pref[0];
        pref_ordering[0][1] = vert_pref[0];
        pref_ordering[1][0] = hor_pref[1];
        pref_ordering[1][1] = vert_pref[1];
    }

    // The preferences are now an ordered list of sides per terminal; compact the
    // list where a side is not available and take the first.
    for i in 0..2 {
        if dir[i] != 0 {
            continue;
        }
        if pref_ordering[i][0] & port_constraint[i] == 0 {
            pref_ordering[i][0] = pref_ordering[i][1];
        }

        let mut dir_pref = pref_ordering[i][0] & port_constraint[i];
        dir_pref |= (pref_ordering[i][1] & port_constraint[i]) << 8;
        dir_pref |= (pref_ordering[1 - i][i] & port_constraint[i]) << 16;
        dir_pref |= (pref_ordering[1 - i][1 - i] & port_constraint[i]) << 24;

        if dir_pref & 0xF == 0 {
            dir_pref <<= 8;
        }
        if dir_pref & 0xF00 == 0 {
            dir_pref = (dir_pref & 0xF) | (dir_pref >> 8);
        }
        if dir_pref & 0xF0000 == 0 {
            dir_pref = (dir_pref & 0xFFFF) | ((dir_pref & 0xF00_0000) >> 8);
        }

        dir[i] = dir_pref & 0xF;

        if matches!(port_constraint[i], WEST | NORTH | EAST | SOUTH) {
            dir[i] = port_constraint[i];
        }
    }

    // Index of the route pattern: the sides relative to the quadrant.
    let index_of = |d: u32| -> usize {
        let mut index = (if d == EAST { 3 } else { d }) as i32 - quad as i32;
        if index < 1 {
            index += 4;
        }
        index as usize
    };
    let (source_index, target_index) = (index_of(dir[0]), index_of(dir[1]));
    if !(1..=4).contains(&source_index) || !(1..=4).contains(&target_index) {
        // Only reachable with a port constraint that names no side.
        return;
    }
    let route_pattern = ROUTE_PATTERNS[source_index - 1][target_index - 1];

    let mut way_points = [[0.0_f64; 2]; 12];
    way_points[0] = [geo[0][0], geo[0][1]];
    match dir[0] {
        WEST => {
            way_points[0][0] -= source_buffer;
            way_points[0][1] += constraint[0][1] * geo[0][3];
        }
        SOUTH => {
            way_points[0][0] += constraint[0][0] * geo[0][2];
            way_points[0][1] += geo[0][3] + source_buffer;
        }
        EAST => {
            way_points[0][0] += geo[0][2] + source_buffer;
            way_points[0][1] += constraint[0][1] * geo[0][3];
        }
        NORTH => {
            way_points[0][0] += constraint[0][0] * geo[0][2];
            way_points[0][1] -= source_buffer;
        }
        _ => {}
    }

    let mut current_index = 0_usize;

    // Orientation: 0 horizontal, 1 vertical.
    let mut last_orientation = usize::from(dir[0] & (EAST | WEST) == 0);
    let initial_orientation = last_orientation;

    for &step in route_pattern {
        let next_direction = step & 0xF;

        // Rotates the direction by the quadrant to get the real direction.
        let mut direction_index = (if next_direction == EAST {
            3
        } else {
            next_direction
        } + quad) as usize;
        if direction_index > 4 {
            direction_index -= 4;
        }
        let direction = DIR_VECTORS[direction_index - 1];
        let current_orientation = usize::from(direction_index % 2 == 0);

        // A new point is only started when the orientation changes; otherwise the
        // same point keeps moving.
        if current_orientation != last_orientation {
            current_index += 1;
            way_points[current_index] = way_points[current_index - 1];
        }

        let tar = step & TARGET_MASK > 0;
        let sou = step & SOURCE_MASK > 0;
        let mut side = ((step & SIDE_MASK) >> 5) << quad;
        if side > 0xF {
            side >>= 4;
        }
        let center = step & CENTER_MASK > 0;

        if (sou || tar) && side < 9 {
            let sou_tar = usize::from(!sou);
            let limit = if center && current_orientation == 0 {
                geo[sou_tar][0] + constraint[sou_tar][0] * geo[sou_tar][2]
            } else if center {
                geo[sou_tar][1] + constraint[sou_tar][1] * geo[sou_tar][3]
            } else {
                limits[sou_tar][side as usize]
            };

            let axis = current_orientation;
            let delta = (limit - way_points[current_index][axis]) * direction[axis];
            if delta > 0.0 {
                way_points[current_index][axis] += direction[axis] * delta;
            }
        } else if center {
            // Which centre the route travels to depends on the direction.
            let half = (vertex_separations[direction_index] / 2.0).abs();
            way_points[current_index][0] += direction[0] * half;
            way_points[current_index][1] += direction[1] * half;
        }

        if current_index > 0
            && way_points[current_index][current_orientation]
                == way_points[current_index - 1][current_orientation]
        {
            current_index -= 1;
        } else {
            last_orientation = current_orientation;
        }
    }

    for (i, wp) in way_points.iter().enumerate().take(current_index + 1) {
        if i == current_index {
            // The last point can leave the last segment in the same direction as
            // the jetty. The number of points must be consistent with the relative
            // orientation of the two ends: the same orientation needs an even
            // number of points, a different one an odd number.
            let target_orientation = usize::from(dir[1] & (EAST | WEST) == 0);
            let same_orient = usize::from(target_orientation != initial_orientation);
            if same_orient != (current_index + 1) % 2 {
                break;
            }
        }
        result.push(Some(Point::new(round10(wp[0]), round10(wp[1]))));
    }

    // Removes duplicates.
    let mut index = 1;
    while index < result.len() {
        match (result[index - 1], result[index]) {
            (Some(a), Some(b)) if a.x == b.x && a.y == b.y => {
                result.remove(index);
            }
            _ => index += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(x: f64, y: f64) -> Terminal {
        Terminal::new(Rect::new(x, y, 120.0, 60.0))
    }

    fn run(
        style: EdgeStyle,
        edge: &Edge,
        source: Option<&Terminal>,
        target: Option<&Terminal>,
        p0: Option<Point>,
        pe: Option<Point>,
        hints: &[Point],
    ) -> Vec<Point> {
        let cx = Ctx { edge, p0, pe };
        let mut result = vec![p0];
        apply(style, &cx, source, target, hints, &mut result);
        result.into_iter().skip(1).flatten().collect()
    }

    fn pts(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn orth(source: &Terminal, target: &Terminal) -> Vec<Point> {
        run(
            EdgeStyle::Orthogonal,
            &Edge::default(),
            Some(source),
            Some(target),
            None,
            None,
            &[],
        )
    }

    #[test]
    fn names_map_to_styles() {
        assert_eq!(
            EdgeStyle::from_style("orthogonalEdgeStyle"),
            Some(EdgeStyle::Orthogonal)
        );
        assert_eq!(EdgeStyle::from_style("none"), None);
        assert!(EdgeStyle::EntityRelation.is_orthogonal());
        assert!(!EdgeStyle::Isometric.is_orthogonal());
        assert!(!EdgeStyle::Loop.is_orthogonal());
    }

    #[test]
    fn jetty_sizes() {
        assert_eq!(jetty_size(None, "classic", 6.0), 10.0);
        assert_eq!(jetty_size(Some("auto"), "classic", 6.0), 20.0);
        assert_eq!(jetty_size(Some("auto"), "none", 6.0), 20.0);
        assert_eq!(jetty_size(Some("auto"), "block", 24.0), 40.0);
        assert_eq!(jetty_size(Some("35"), "classic", 6.0), 35.0);
    }

    #[test]
    fn orthogonal_target_below_right_uses_two_bends() {
        // Both gaps are positive: a horizontal run, then down into the top.
        let route = orth(&term(40.0, 40.0), &term(280.0, 180.0));
        assert_eq!(route, pts(&[(340.0, 70.0)]));
    }

    #[test]
    fn orthogonal_aligned_terminals_need_no_bend() {
        // The jetties and the centre stop are collinear, so nothing is added.
        let route = orth(&term(40.0, 40.0), &term(280.0, 40.0));
        assert!(route.is_empty());
    }

    #[test]
    fn orthogonal_target_left_and_above_need_no_bend() {
        assert!(orth(&term(280.0, 40.0), &term(40.0, 40.0)).is_empty());
        assert!(orth(&term(40.0, 240.0), &term(40.0, 40.0)).is_empty());
    }

    #[test]
    fn orthogonal_target_above_left_bends_once() {
        // Mirror image of the below-right case: left, then up into the bottom.
        let route = orth(&term(280.0, 180.0), &term(40.0, 40.0));
        assert_eq!(route, pts(&[(100.0, 210.0)]));
    }

    #[test]
    fn orthogonal_shared_column_bends_between_the_rows() {
        // The boxes overlap horizontally but their centres do not line up: down,
        // across halfway between them, down again.
        let route = orth(&term(40.0, 40.0), &term(100.0, 200.0));
        assert_eq!(route, pts(&[(100.0, 150.0), (160.0, 150.0)]));
    }

    #[test]
    fn orthogonal_port_constraints_force_sides() {
        let edge = Edge {
            source_port_constraint: Some(mask::SOUTH),
            target_port_constraint: Some(mask::SOUTH),
            ..Edge::default()
        };
        let route = run(
            EdgeStyle::Orthogonal,
            &edge,
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 40.0)),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(100.0, 110.0), (340.0, 110.0)]));
    }

    #[test]
    fn orthogonal_with_waypoints_is_the_segment_connector() {
        let hints = pts(&[(220.0, 200.0)]);
        let a = run(
            EdgeStyle::Orthogonal,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &hints,
        );
        let b = run(
            EdgeStyle::Segment,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &hints,
        );
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn segment_without_waypoints_adds_nothing_between_aligned_terminals() {
        let route = run(
            EdgeStyle::Segment,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 40.0)),
            None,
            None,
            &[],
        );
        assert!(route.is_empty());
    }

    #[test]
    fn segment_waypoint_outside_both_channels() {
        // The hint is level with neither terminal, so the route leaves the source
        // vertically to the hint's y, runs to the hint's x and then to the
        // target's row.
        let route = run(
            EdgeStyle::Segment,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &pts(&[(220.0, 140.0)]),
        );
        assert_eq!(
            route,
            pts(&[(100.0, 140.0), (220.0, 140.0), (220.0, 210.0)])
        );
    }

    #[test]
    fn elbow_side_to_side_bends_in_the_middle() {
        let route = run(
            EdgeStyle::Elbow,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(220.0, 70.0), (220.0, 210.0)]));
    }

    #[test]
    fn elbow_vertical_bends_between_the_rows() {
        let edge = Edge {
            elbow_vertical: true,
            ..Edge::default()
        };
        let route = run(
            EdgeStyle::Elbow,
            &edge,
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(100.0, 140.0), (340.0, 140.0)]));
    }

    #[test]
    fn entity_relation_leaves_right_and_enters_left() {
        let route = run(
            EdgeStyle::EntityRelation,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(280.0, 180.0)),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(190.0, 70.0), (250.0, 210.0)]));
    }

    #[test]
    fn entity_relation_overlapping_goes_around() {
        // The target is not clear of the source on either side: both ends leave
        // on the right and the route goes around.
        let route = run(
            EdgeStyle::EntityRelation,
            &Edge::default(),
            Some(&term(40.0, 40.0)),
            Some(&term(80.0, 180.0)),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(230.0, 70.0), (230.0, 210.0)]));
    }

    #[test]
    fn loop_is_a_bracket_right_of_the_shape() {
        let s = term(40.0, 40.0);
        let route = run(
            EdgeStyle::Loop,
            &Edge::default(),
            Some(&s),
            Some(&s),
            None,
            None,
            &[],
        );
        assert_eq!(route, pts(&[(180.0, 60.0), (180.0, 80.0)]));
    }

    #[test]
    fn isometric_segments_follow_the_axes() {
        let route = run(
            EdgeStyle::Isometric,
            &Edge::default(),
            None,
            None,
            Some(Point::new(0.0, 0.0)),
            Some(Point::new(200.0, 0.0)),
            &[],
        );
        assert_eq!(route.len(), 3);
        // Every segment is 30 degrees off the horizontal.
        let mut prev = Point::new(0.0, 0.0);
        for p in route.iter().copied().chain([Point::new(200.0, 0.0)]) {
            let (dx, dy) = (p.x - prev.x, p.y - prev.y);
            if dx.hypot(dy) > 1e-9 {
                let slope = (dy / dx).abs();
                assert!((slope - (30.0_f64).to_radians().tan()).abs() < 1e-9);
            }
            prev = p;
        }
    }

    #[test]
    fn port_constraints_turn_with_the_shape() {
        let mut t = term(0.0, 0.0);
        t.port_constraint = Some(mask::NORTH);
        assert_eq!(
            port_constraints(&t, &Edge::default(), true, mask::ALL),
            mask::NORTH
        );
        t.rotation = 90.0;
        assert_eq!(
            port_constraints(&t, &Edge::default(), true, mask::ALL),
            mask::NORTH
        );
        t.port_constraint_rotation = true;
        assert_eq!(
            port_constraints(&t, &Edge::default(), true, mask::ALL),
            mask::EAST
        );
        t.rotation = 270.0;
        assert_eq!(
            port_constraints(&t, &Edge::default(), true, mask::ALL),
            mask::WEST
        );
    }
}
