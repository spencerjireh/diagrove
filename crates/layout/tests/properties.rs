//! The contract's invariants (docs/specs/09-agent-api.md, "Batch", `Layout`) over
//! generated graphs: cycles, self-loops, repeated edges, disconnected parts, single
//! shapes, very different sizes, shapes of the page and shapes inside a container.

mod common;

use common::*;
use diagrove_layout::{plan, Algorithm, Direction, Layout, LayoutError, Spacing};
use diagrove_model::Document;
use diagrove_replica::{Op, Replica};
use proptest::prelude::*;

const EPS: f64 = 1e-6;

#[derive(Clone, Debug)]
struct Case {
    /// x, y, width, height of shape `s<i>`.
    shapes: Vec<(f64, f64, f64, f64)>,
    /// Edge `e<i>` from one shape to another, by index.
    edges: Vec<(usize, usize)>,
    /// The shapes live in a container at (300, 200) instead of on the layer.
    contained: bool,
    /// `ids`: the shapes with these indices, in this order; `None` is `ids: null`.
    named: Option<Vec<usize>>,
    direction: Direction,
    spacing: Spacing,
}

fn size() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => (10u32..200).prop_map(f64::from),
        1 => (200u32..900).prop_map(f64::from),
        1 => (20u32..400).prop_map(|v| f64::from(v) / 4.0),
    ]
}

fn spacing() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(0.0),
        Just(40.0),
        Just(60.0),
        Just(1000.0),
        (0u32..300).prop_map(f64::from),
        (0u32..400).prop_map(|v| f64::from(v) / 8.0),
    ]
}

fn direction() -> impl Strategy<Value = Direction> {
    prop_oneof![
        Just(Direction::Down),
        Just(Direction::Right),
        Just(Direction::Up),
        Just(Direction::Left),
    ]
}

/// Any graph. `forest` makes the edges a forest (in a shuffled numbering).
fn case(forest: bool) -> impl Strategy<Value = Case> {
    (1usize..18)
        .prop_flat_map(move |n| {
            let shapes = prop::collection::vec(
                (
                    (-400i32..1600).prop_map(f64::from),
                    (-400i32..1600).prop_map(f64::from),
                    size(),
                    size(),
                ),
                n,
            );
            let edges = if forest {
                // Shape `i` may hang under an earlier one of a shuffled order.
                (
                    Just((0..n).collect::<Vec<_>>()).prop_shuffle(),
                    prop::collection::vec(
                        prop::option::weighted(0.8, any::<prop::sample::Index>()),
                        n,
                    ),
                )
                    .prop_map(|(order, parents)| {
                        let mut edges = Vec::new();
                        for (i, parent) in parents.iter().enumerate().skip(1) {
                            if let Some(p) = parent {
                                edges.push((order[p.index(i)], order[i]));
                            }
                        }
                        edges
                    })
                    .prop_shuffle()
                    .boxed()
            } else {
                prop::collection::vec((0..n, 0..n), 0..2 * n + 1).boxed()
            };
            let named = prop::option::of(
                (Just((0..n).collect::<Vec<_>>()).prop_shuffle(), 1..=n).prop_map(
                    |(mut order, keep)| {
                        order.truncate(keep);
                        order
                    },
                ),
            );
            (
                shapes,
                edges,
                any::<bool>(),
                named,
                direction(),
                spacing(),
                spacing(),
            )
        })
        .prop_map(
            |(shapes, edges, contained, named, direction, node, rank)| Case {
                shapes,
                edges,
                // `ids: null` is the shapes of the layers, so those stay on the layer.
                contained: contained && named.is_some(),
                named,
                direction,
                spacing: Spacing { node, rank },
            },
        )
}

fn build(case: &Case) -> Replica {
    let mut r = empty();
    // Things that must not change: a shape outside the set, on a hidden layer so
    // that `ids: null` leaves it out too, and an edge to it.
    r.apply(Op::AddLayer {
        page: PAGE.into(),
        id: Some("hidden".into()),
        name: "Hidden".into(),
    })
    .unwrap();
    r.apply(Op::SetFlag {
        page: PAGE.into(),
        id: "hidden".into(),
        flag: diagrove_replica::Flag::Visible,
        value: false,
    })
    .unwrap();
    shape(&mut r, "outside", "hidden", (-900.0, -900.0, 50.0, 50.0));
    let parent = if case.contained {
        shape(&mut r, "box", "1", (300.0, 200.0, 700.0, 500.0));
        "box"
    } else {
        "1"
    };
    for (i, rect) in case.shapes.iter().enumerate() {
        shape(&mut r, &format!("s{i}"), parent, *rect);
        // Every shape is a container of its own with one child.
        shape(
            &mut r,
            &format!("s{i}c"),
            &format!("s{i}"),
            (3.0, 4.0, 5.0, 6.0),
        );
    }
    for (i, (s, t)) in case.edges.iter().enumerate() {
        edge(&mut r, &format!("e{i}"), &format!("s{s}"), &format!("s{t}"));
    }
    edge(&mut r, "away", "s0", "outside");
    r
}

/// The indices of the shapes of the set, in the order the layout takes them.
fn set(case: &Case) -> Vec<usize> {
    match &case.named {
        Some(order) => order.clone(),
        None => (0..case.shapes.len()).collect(),
    }
}

fn layout_request(case: &Case, algorithm: Algorithm) -> Layout {
    Layout {
        page: PAGE.into(),
        ids: case
            .named
            .as_ref()
            .map(|order| order.iter().map(|i| format!("s{i}")).collect()),
        algorithm,
        direction: case.direction,
        spacing: case.spacing,
    }
}

/// A shape's interval across the ranks and its interval along them.
type Spans = ((f64, f64), (f64, f64));

/// A shape's intervals for the direction.
fn spans(rect: (f64, f64, f64, f64), columns: bool) -> Spans {
    let (x, y, w, h) = rect;
    if columns {
        ((x, x + w), (y, y + h))
    } else {
        ((y, y + h), (x, x + w))
    }
}

/// What every layout promises. Returns the ids of the set.
fn check_common(
    case: &Case,
    before: &Document,
    after: &Document,
    ops: &[Op],
    columns: bool,
) -> Result<Vec<String>, TestCaseError> {
    let ids: Vec<String> = set(case).iter().map(|i| format!("s{i}")).collect();
    let taking_part = |source: &Option<String>, target: &Option<String>| {
        source.as_ref().is_some_and(|s| ids.contains(s))
            && target.as_ref().is_some_and(|t| ids.contains(t))
    };

    // Only the positions of the set and the waypoints of its edges change.
    let (old, new) = (&before.pages[0], &after.pages[0]);
    prop_assert_eq!(old.elements().len(), new.elements().len());
    for (o, n) in old.elements().iter().zip(new.elements()) {
        let mut expected = o.clone();
        if ids.contains(&o.id) {
            let (og, ng) = (
                expected.geometry.as_mut().unwrap(),
                n.geometry.as_ref().unwrap(),
            );
            og.x = ng.x;
            og.y = ng.y;
        } else if taking_part(&o.source, &o.target) {
            prop_assert!(n.geometry.as_ref().unwrap().points.is_empty());
            expected.geometry.as_mut().unwrap().points.clear();
        }
        prop_assert_eq!(&expected, n);
    }
    // The operations are moves of the set and cleared waypoints, nothing else.
    for op in ops {
        match op {
            Op::Move { id, .. } => prop_assert!(ids.contains(id)),
            Op::SetWaypoints { edge, points, .. } => {
                let e = element(before, edge);
                prop_assert!(points.is_empty() && taking_part(&e.source, &e.target));
            }
            other => prop_assert!(false, "unexpected {other:?}"),
        }
    }

    // The top-left corner of the set's box stays.
    let corner = |doc: &Document| {
        let rects: Vec<_> = ids.iter().map(|id| rect(doc, id)).collect();
        (
            rects.iter().map(|r| r.0).fold(f64::INFINITY, f64::min),
            rects.iter().map(|r| r.1).fold(f64::INFINITY, f64::min),
        )
    };
    let (was, is) = (corner(before), corner(after));
    prop_assert!((was.0 - is.0).abs() < 1e-9 && (was.1 - is.1).abs() < 1e-9);

    // Ranks, found from the picture alone: shapes whose intervals across the ranks
    // overlap share a rank. Ranks are `rank` apart, shapes of a rank `node` apart.
    let mut by_start: Vec<_> = ids
        .iter()
        .map(|id| spans(rect(after, id), columns))
        .collect();
    by_start.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    let mut bands: Vec<Vec<Spans>> = Vec::new();
    let mut end = f64::NEG_INFINITY;
    for s in by_start {
        if bands.is_empty() || s.0 .0 >= end - EPS {
            if !bands.is_empty() {
                prop_assert!(
                    s.0 .0 - end >= case.spacing.rank - EPS,
                    "ranks {} apart, less than {}",
                    s.0 .0 - end,
                    case.spacing.rank
                );
            }
            bands.push(Vec::new());
            end = s.0 .1;
        }
        end = end.max(s.0 .1);
        bands.last_mut().unwrap().push(s);
    }
    for band in &bands {
        for (i, a) in band.iter().enumerate() {
            for b in &band[i + 1..] {
                let apart = (b.1 .0 - a.1 .1).max(a.1 .0 - b.1 .1);
                prop_assert!(
                    apart >= case.spacing.node - EPS,
                    "shapes of a rank {apart} apart, less than {}",
                    case.spacing.node
                );
            }
        }
    }
    // No two shapes overlap (which the above implies; stated on its own).
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            let (a, b) = (rect(after, a), rect(after, b));
            let apart_x = (b.0 - (a.0 + a.2)).max(a.0 - (b.0 + b.2));
            let apart_y = (b.1 - (a.1 + a.3)).max(a.1 - (b.1 + b.3));
            prop_assert!(apart_x >= -EPS || apart_y >= -EPS, "{a:?} overlaps {b:?}");
        }
    }
    Ok(ids)
}

/// `target` is a rank after `source` in the direction, at least `rank` away.
fn points_onward(
    after: &Document,
    source: &str,
    target: &str,
    direction: Direction,
    rank: f64,
) -> bool {
    let (s, t) = (rect(after, source), rect(after, target));
    let gap = match direction {
        Direction::Down => t.1 - (s.1 + s.3),
        Direction::Up => s.1 - (t.1 + t.3),
        Direction::Right => t.0 - (s.0 + s.2),
        Direction::Left => s.0 - (t.0 + t.2),
    };
    gap >= rank - EPS
}

/// The edges among the set, as index pairs.
fn edges_of_set(case: &Case) -> Vec<(usize, usize)> {
    let members = set(case);
    case.edges
        .iter()
        .copied()
        .filter(|(s, t)| members.contains(s) && members.contains(t))
        .collect()
}

/// `reach[a][b]`: a path of one or more edges from `a` to `b`.
fn reach(n: usize, edges: &[(usize, usize)]) -> Vec<Vec<bool>> {
    let mut reach = vec![vec![false; n]; n];
    for &(s, t) in edges {
        reach[s][t] = true;
    }
    for k in 0..n {
        for a in 0..n {
            for b in 0..n {
                reach[a][b] = reach[a][b] || (reach[a][k] && reach[k][b]);
            }
        }
    }
    reach
}

fn is_columns(direction: Direction) -> bool {
    matches!(direction, Direction::Right | Direction::Left)
}

/// Runs the layout through the replica and checks what holds for every algorithm.
fn laid_out(
    case: &Case,
    algorithm: Algorithm,
    columns: bool,
) -> Result<(Replica, Vec<String>), TestCaseError> {
    let mut r = build(case);
    let request = layout_request(case, algorithm);
    let before = r.document().clone();
    let ops = plan(&before, &request).expect("the layout runs");
    // Deterministic: again, and on a document built again.
    prop_assert_eq!(&ops, &plan(&before, &request).unwrap());
    prop_assert_eq!(&ops, &plan(build(case).document(), &request).unwrap());
    // Every operation is accepted, one by one and as one transaction.
    let mut single = build(case);
    for op in &ops {
        prop_assert!(single.apply(op.clone()).is_ok(), "refused {op:?}");
    }
    prop_assert!(r.transact(ops.clone()).is_ok());
    prop_assert_eq!(single.document(), r.document());
    let ids = check_common(case, &before, r.document(), &ops, columns)?;
    // Arranged once, there is nothing left to move.
    let again = plan(r.document(), &request).unwrap();
    prop_assert!(
        again.iter().all(|op| !matches!(op, Op::Move { .. })),
        "a second layout moves shapes: {again:?}"
    );
    Ok((r, ids))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn layered(case in case(false)) {
        let (r, _) = laid_out(&case, Algorithm::Layered, is_columns(case.direction))?;
        // An edge that is on no cycle points in the direction.
        let edges = edges_of_set(&case);
        let reach = reach(case.shapes.len(), &edges);
        for &(s, t) in &edges {
            if !reach[t][s] {
                prop_assert!(
                    points_onward(r.document(), &format!("s{s}"), &format!("s{t}"),
                        case.direction, case.spacing.rank),
                    "s{} to s{} does not point {:?}", s, t, case.direction
                );
            }
        }
    }

    #[test]
    fn tree(case in case(true)) {
        let columns = is_columns(case.direction);
        let (r, _) = laid_out(&case, Algorithm::Tree, columns)?;
        let after = r.document();
        let edges = edges_of_set(&case);
        for &(s, t) in &edges {
            let onward = points_onward(after, &format!("s{s}"), &format!("s{t}"),
                case.direction, case.spacing.rank);
            prop_assert!(onward, "a child is not a rank after its parent");
        }
        // A parent is centred over the box of its children.
        for p in set(&case) {
            let children: Vec<_> = edges
                .iter()
                .filter(|(s, _)| *s == p)
                .map(|(_, t)| spans(rect(after, &format!("s{t}")), columns).1)
                .collect();
            if children.is_empty() {
                continue;
            }
            let lo = children.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
            let hi = children.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
            let own = spans(rect(after, &format!("s{p}")), columns).1;
            prop_assert!(((own.0 + own.1) - (lo + hi)).abs() < EPS,
                "s{p} at {own:?} is not centred over {lo}..{hi}");
        }
    }

    #[test]
    fn tree_refuses_exactly_what_is_not_a_forest(case in case(false)) {
        let edges = edges_of_set(&case);
        let n = case.shapes.len();
        let mut incoming = vec![0usize; n];
        for &(_, t) in &edges {
            incoming[t] += 1;
        }
        let reach = reach(n, &edges);
        let forest = incoming.iter().all(|&k| k <= 1) && (0..n).all(|v| !reach[v][v]);
        let r = build(&case);
        let got = plan(r.document(), &layout_request(&case, Algorithm::Tree));
        if forest {
            prop_assert!(got.is_ok());
        } else {
            prop_assert_eq!(got, Err(LayoutError::NotAForest));
        }
    }

    #[test]
    fn grid(case in case(false)) {
        // Rows whatever the direction.
        let (r, ids) = laid_out(&case, Algorithm::Grid, false)?;
        let after = r.document();
        let mut columns = 0;
        while columns * columns < ids.len() {
            columns += 1;
        }
        // In the order given: along a row to the right, row after row downwards.
        for (i, pair) in ids.windows(2).enumerate() {
            let (a, b) = (rect(after, &pair[0]), rect(after, &pair[1]));
            if (i + 1) % columns == 0 {
                prop_assert!(b.1 - (a.1 + a.3) >= -EPS, "{} is not below {}", pair[1], pair[0]);
            } else {
                prop_assert!(b.0 - (a.0 + a.2) >= case.spacing.node - EPS);
                prop_assert!(b.1 < a.1 + a.3 + EPS && a.1 < b.1 + b.3 + EPS);
            }
        }
        for (i, id) in ids.iter().enumerate().skip(columns) {
            let (above, below) = (rect(after, &ids[i - columns]), rect(after, id));
            prop_assert!(below.1 - (above.1 + above.3) >= case.spacing.rank - EPS);
        }
    }
}

/// Large inputs finish quickly and keep the invariants that are cheap to check.
#[test]
fn a_thousand_shapes() {
    let n = 1000usize;
    let mut r = empty();
    let mut state = 12345u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 33) as usize) % below
    };
    let mut ops = Vec::new();
    for i in 0..n {
        let init = diagrove_replica::ElementInit::shape(
            "",
            "",
            diagrove_geom::Rect::new(0.0, 0.0, 40.0 + next(80) as f64, 30.0 + next(40) as f64),
        );
        ops.push(Op::CreateElement {
            page: PAGE.into(),
            id: Some(format!("s{i}")),
            parent: "1".into(),
            place: diagrove_replica::Place::Top,
            init: Box::new(init),
        });
    }
    for i in 0..1500 {
        let (s, t) = (next(n), next(n));
        ops.push(Op::CreateElement {
            page: PAGE.into(),
            id: Some(format!("e{i}")),
            parent: "1".into(),
            place: diagrove_replica::Place::Top,
            init: Box::new(diagrove_replica::ElementInit::edge(
                "",
                Some(&format!("s{s}")),
                Some(&format!("s{t}")),
            )),
        });
    }
    r.transact(ops).unwrap();
    let started = std::time::Instant::now();
    for algorithm in [Algorithm::Layered, Algorithm::Grid] {
        let ops = plan(r.document(), &request(algorithm)).unwrap();
        assert!(ops.len() >= n);
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "took {:?}",
        started.elapsed()
    );
}
