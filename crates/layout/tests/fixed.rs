//! Fixed cases with their expected positions, and the refusals.

mod common;

use common::*;
use diagrove_layout::{plan, Algorithm, Direction, Layout, LayoutError, Spacing};
use diagrove_replica::{Op, Replica};

/// `a` to `b` and `c`, both to `d`: 120 by 60 shapes scattered around (200, 100).
fn diamond() -> Replica {
    let mut r = empty();
    shape(&mut r, "a", "1", (300.0, 400.0, 120.0, 60.0));
    shape(&mut r, "b", "1", (200.0, 100.0, 120.0, 60.0));
    shape(&mut r, "c", "1", (500.0, 250.0, 120.0, 60.0));
    shape(&mut r, "d", "1", (350.0, 120.0, 120.0, 60.0));
    edge(&mut r, "ab", "a", "b");
    edge(&mut r, "ac", "a", "c");
    edge(&mut r, "bd", "b", "d");
    edge(&mut r, "cd", "c", "d");
    r
}

#[test]
fn layered_diamond_in_the_four_directions() {
    let expected = [
        (
            Direction::Down,
            [
                (280.0, 100.0),
                (200.0, 220.0),
                (360.0, 220.0),
                (280.0, 340.0),
            ],
        ),
        (
            Direction::Up,
            [
                (280.0, 340.0),
                (200.0, 220.0),
                (360.0, 220.0),
                (280.0, 100.0),
            ],
        ),
        (
            Direction::Right,
            [
                (200.0, 150.0),
                (380.0, 100.0),
                (380.0, 200.0),
                (560.0, 150.0),
            ],
        ),
        (
            Direction::Left,
            [
                (560.0, 150.0),
                (380.0, 100.0),
                (380.0, 200.0),
                (200.0, 150.0),
            ],
        ),
    ];
    for (direction, positions) in expected {
        let mut r = diamond();
        let ops = run(
            &mut r,
            &Layout {
                direction,
                ..request(Algorithm::Layered)
            },
        );
        for (id, want) in ["a", "b", "c", "d"].into_iter().zip(positions) {
            assert_eq!(at(r.document(), id), want, "{id} going {direction:?}");
        }
        // Four moves, then the four edges lose their waypoints.
        assert_eq!(ops.len(), 8);
        for id in ["ab", "ac", "bd", "cd"] {
            let g = element(r.document(), id).geometry.as_ref().unwrap();
            assert!(g.points.is_empty(), "{id} keeps waypoints");
        }
    }
}

#[test]
fn layered_chain_with_a_back_edge_and_a_loop() {
    let mut r = empty();
    shape(&mut r, "a", "1", (40.0, 40.0, 100.0, 40.0));
    shape(&mut r, "b", "1", (40.0, 40.0, 100.0, 40.0));
    shape(&mut r, "c", "1", (40.0, 40.0, 100.0, 40.0));
    shape(&mut r, "x", "1", (900.0, 900.0, 50.0, 50.0));
    edge(&mut r, "ab", "a", "b");
    edge(&mut r, "bc", "b", "c");
    edge(&mut r, "ca", "c", "a");
    edge(&mut r, "bb", "b", "b");
    run(&mut r, &request(Algorithm::Layered));
    // The cycle is broken at the edge that closes it, `c` to `a`, which runs beside
    // `b`; `x` is a part of its own, beside the chain and in the first rank.
    assert_eq!(at(r.document(), "a"), (85.0, 45.0));
    assert_eq!(at(r.document(), "b"), (40.0, 150.0));
    assert_eq!(at(r.document(), "c"), (85.0, 250.0));
    assert_eq!(at(r.document(), "x"), (225.0, 40.0));
}

#[test]
fn layered_long_edge_passes_beside_the_shape_between() {
    let mut r = empty();
    shape(&mut r, "a", "1", (0.0, 0.0, 100.0, 40.0));
    shape(&mut r, "b", "1", (0.0, 0.0, 100.0, 40.0));
    shape(&mut r, "c", "1", (0.0, 0.0, 100.0, 40.0));
    edge(&mut r, "ab", "a", "b");
    edge(&mut r, "bc", "b", "c");
    edge(&mut r, "ac", "a", "c");
    run(&mut r, &request(Algorithm::Layered));
    let (a, b, c) = (
        at(r.document(), "a"),
        at(r.document(), "b"),
        at(r.document(), "c"),
    );
    assert_eq!((a.1, b.1, c.1), (0.0, 100.0, 200.0));
    // `b` leaves room for the line from `a` to `c`.
    assert_eq!(b.0, 0.0);
    assert!(a.0 > 0.0 && c.0 > 0.0, "a {a:?} c {c:?}");
}

#[test]
fn tree_centres_parents_over_children() {
    let mut r = empty();
    shape(&mut r, "root", "1", (100.0, 100.0, 80.0, 40.0));
    shape(&mut r, "k1", "1", (0.0, 300.0, 100.0, 50.0));
    shape(&mut r, "k2", "1", (0.0, 300.0, 60.0, 30.0));
    shape(&mut r, "k3", "1", (0.0, 300.0, 100.0, 50.0));
    shape(&mut r, "g1", "1", (0.0, 300.0, 40.0, 40.0));
    shape(&mut r, "g2", "1", (0.0, 300.0, 40.0, 40.0));
    edge(&mut r, "e1", "root", "k1");
    edge(&mut r, "e2", "root", "k2");
    edge(&mut r, "e3", "root", "k3");
    edge(&mut r, "e4", "k2", "g1");
    edge(&mut r, "e5", "k2", "g2");
    run(&mut r, &request(Algorithm::Tree));
    let d = r.document();
    // The set's box started at (0, 100).
    assert_eq!(at(d, "k1"), (0.0, 200.0));
    assert_eq!(at(d, "g1"), (140.0, 310.0));
    assert_eq!(at(d, "g2"), (220.0, 310.0));
    assert_eq!(at(d, "k2"), (170.0, 210.0));
    assert_eq!(at(d, "k3"), (300.0, 200.0));
    assert_eq!(at(d, "root"), (160.0, 100.0));

    let mut r2 = empty();
    shape(&mut r2, "p", "1", (0.0, 0.0, 40.0, 40.0));
    shape(&mut r2, "q", "1", (0.0, 0.0, 40.0, 40.0));
    edge(&mut r2, "e", "p", "q");
    run(
        &mut r2,
        &Layout {
            direction: Direction::Left,
            spacing: Spacing {
                node: 10.0,
                rank: 25.0,
            },
            ..request(Algorithm::Tree)
        },
    );
    assert_eq!(at(r2.document(), "q"), (0.0, 0.0));
    assert_eq!(at(r2.document(), "p"), (65.0, 0.0));
}

#[test]
fn tree_refuses_what_is_not_a_forest() {
    let cases: [&[(&str, &str)]; 4] = [
        &[("a", "b"), ("b", "c"), ("c", "a")],
        &[("a", "a")],
        &[("a", "c"), ("b", "c")],
        &[("a", "b"), ("a", "b")],
    ];
    for edges in cases {
        let mut r = empty();
        for id in ["a", "b", "c"] {
            shape(&mut r, id, "1", (0.0, 0.0, 40.0, 40.0));
        }
        for (i, (s, t)) in edges.iter().enumerate() {
            edge(&mut r, &format!("e{i}"), s, t);
        }
        assert_eq!(
            plan(r.document(), &request(Algorithm::Tree)),
            Err(LayoutError::NotAForest),
            "{edges:?}"
        );
        // The same edges are fine for the other two.
        assert!(plan(r.document(), &request(Algorithm::Layered)).is_ok());
        assert!(plan(r.document(), &request(Algorithm::Grid)).is_ok());
    }
}

#[test]
fn grid_fills_rows_in_the_order_given() {
    let mut r = empty();
    for (i, id) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
        shape(
            &mut r,
            id,
            "1",
            (500.0 - 30.0 * i as f64, 70.0 * i as f64, 80.0, 40.0),
        );
    }
    edge(&mut r, "ae", "a", "e");
    // Paint order: a b c / d e.
    let ops = run(&mut r, &request(Algorithm::Grid));
    let d = r.document();
    let got: Vec<(f64, f64)> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|id| at(d, id))
        .collect();
    assert_eq!(
        got,
        [
            (380.0, 0.0),
            (500.0, 0.0),
            (620.0, 0.0),
            (380.0, 100.0),
            (500.0, 100.0)
        ]
    );
    assert!(
        matches!(ops.last(), Some(Op::SetWaypoints { edge, points, .. })
        if edge == "ae" && points.is_empty())
    );

    // The order named, and cells as large as the largest shape of the row and column.
    let mut r = empty();
    shape(&mut r, "a", "1", (10.0, 20.0, 100.0, 100.0));
    shape(&mut r, "b", "1", (10.0, 20.0, 20.0, 20.0));
    shape(&mut r, "c", "1", (10.0, 20.0, 60.0, 40.0));
    shape(&mut r, "other", "1", (10.0, 20.0, 60.0, 40.0));
    run(
        &mut r,
        &Layout {
            ids: ids(&["c", "a", "b"]),
            spacing: Spacing {
                node: 10.0,
                rank: 5.0,
            },
            ..request(Algorithm::Grid)
        },
    );
    let d = r.document();
    assert_eq!(at(d, "c"), (10.0, 50.0));
    assert_eq!(at(d, "a"), (80.0, 20.0));
    assert_eq!(at(d, "b"), (30.0, 125.0));
    assert_eq!(at(d, "other"), (10.0, 20.0));
}

#[test]
fn shapes_inside_a_container() {
    let mut r = empty();
    shape(&mut r, "box", "1", (300.0, 200.0, 400.0, 300.0));
    shape(&mut r, "in1", "box", (20.0, 30.0, 80.0, 40.0));
    shape(&mut r, "in2", "box", (200.0, 30.0, 80.0, 40.0));
    shape(&mut r, "deep", "in1", (5.0, 5.0, 10.0, 10.0));
    shape(&mut r, "out", "1", (0.0, 0.0, 80.0, 40.0));
    edge(&mut r, "e", "in2", "in1");
    edge(&mut r, "cross", "out", "in1");

    // The children, in the container's coordinates; the container does not change.
    run(
        &mut r,
        &Layout {
            ids: ids(&["in1", "in2"]),
            ..request(Algorithm::Layered)
        },
    );
    let d = r.document();
    assert_eq!(at(d, "in2"), (20.0, 30.0));
    assert_eq!(at(d, "in1"), (20.0, 130.0));
    assert_eq!(rect(d, "box"), (300.0, 200.0, 400.0, 300.0));
    assert_eq!(rect(d, "deep"), (5.0, 5.0, 10.0, 10.0));
    // An edge with one end outside the set keeps its waypoints.
    assert_eq!(
        element(d, "cross").geometry.as_ref().unwrap().points.len(),
        1
    );
    assert!(element(d, "e").geometry.as_ref().unwrap().points.is_empty());

    // The whole page: the container moves as one shape and its contents keep their
    // geometry, which is relative to it.
    run(&mut r, &request(Algorithm::Grid));
    let d = r.document();
    assert_eq!(at(d, "in2"), (20.0, 30.0));
    assert_eq!(at(d, "in1"), (20.0, 130.0));
    assert_eq!(at(d, "box"), (0.0, 0.0));
    assert_eq!(at(d, "out"), (440.0, 130.0));

    // Shapes of different parents are refused.
    assert_eq!(
        plan(
            r.document(),
            &Layout {
                ids: ids(&["in1", "out"]),
                ..request(Algorithm::Grid)
            }
        ),
        Err(LayoutError::MixedParents)
    );
}

#[test]
fn hidden_layers_are_left_out_and_layers_share_the_page() {
    let mut r = empty();
    shape(&mut r, "a", "1", (50.0, 50.0, 40.0, 40.0));
    for (layer, name) in [("l2", "Second"), ("l3", "Hidden")] {
        r.apply(Op::AddLayer {
            page: PAGE.into(),
            id: Some(layer.into()),
            name: name.into(),
        })
        .unwrap();
    }
    shape(&mut r, "b", "l2", (300.0, 300.0, 40.0, 40.0));
    shape(&mut r, "h", "l3", (60.0, 60.0, 40.0, 40.0));
    r.apply(Op::SetFlag {
        page: PAGE.into(),
        id: "l3".into(),
        flag: diagrove_replica::Flag::Visible,
        value: false,
    })
    .unwrap();
    run(&mut r, &request(Algorithm::Grid));
    let d = r.document();
    assert_eq!(at(d, "a"), (50.0, 50.0));
    assert_eq!(at(d, "b"), (130.0, 50.0));
    assert_eq!(at(d, "h"), (60.0, 60.0));
}

#[test]
fn nothing_to_do() {
    let mut r = empty();
    assert_eq!(plan(r.document(), &request(Algorithm::Layered)), Ok(vec![]));
    shape(&mut r, "only", "1", (12.5, -7.25, 30.0, 30.0));
    for algorithm in [Algorithm::Layered, Algorithm::Tree, Algorithm::Grid] {
        assert_eq!(plan(r.document(), &request(algorithm)), Ok(vec![]));
        let named = Layout {
            ids: ids(&[]),
            ..request(algorithm)
        };
        assert_eq!(plan(r.document(), &named), Ok(vec![]));
    }
}

#[test]
fn refusals() {
    let mut r = empty();
    shape(&mut r, "a", "1", (0.0, 0.0, 40.0, 40.0));
    shape(&mut r, "b", "1", (0.0, 0.0, 40.0, 40.0));
    edge(&mut r, "e", "a", "b");
    let d = r.document();
    let base = request(Algorithm::Layered);

    let no_page = Layout {
        page: "nowhere".into(),
        ..base.clone()
    };
    assert_eq!(
        plan(d, &no_page),
        Err(LayoutError::NoPage("nowhere".into()))
    );
    let missing = Layout {
        ids: ids(&["a", "zz"]),
        ..base.clone()
    };
    assert_eq!(plan(d, &missing), Err(LayoutError::NoElement("zz".into())));
    for not_a_shape in ["e", "1", "0"] {
        let wrong = Layout {
            ids: ids(&["a", not_a_shape]),
            ..base.clone()
        };
        assert_eq!(
            plan(d, &wrong),
            Err(LayoutError::WrongKind(not_a_shape.into()))
        );
    }
    for (node, rank) in [
        (-1.0, 60.0),
        (40.0, 1000.5),
        (f64::NAN, 60.0),
        (40.0, f64::INFINITY),
    ] {
        let bad = Layout {
            spacing: Spacing { node, rank },
            ..base.clone()
        };
        assert!(matches!(plan(d, &bad), Err(LayoutError::InvalidValue(_))));
    }
    for (node, rank) in [(0.0, 0.0), (1000.0, 1000.0)] {
        let edge_of_range = Layout {
            spacing: Spacing { node, rank },
            ..base.clone()
        };
        assert!(plan(d, &edge_of_range).is_ok());
    }
    // A repeated id counts once.
    let twice = Layout {
        ids: ids(&["a", "b", "a"]),
        ..base.clone()
    };
    let once = Layout {
        ids: ids(&["a", "b"]),
        ..base
    };
    assert_eq!(plan(d, &twice), plan(d, &once));
}

#[test]
fn json_form_of_the_contract() {
    let full: Layout = serde_json::from_str(
        r#"{"page":"p1","ids":["a","b"],"algorithm":"layered",
            "direction":"right","spacing":{"node":40,"rank":60}}"#,
    )
    .unwrap();
    assert_eq!(full.direction, Direction::Right);
    assert_eq!(full.ids, ids(&["a", "b"]));
    let short: Layout =
        serde_json::from_str(r#"{"page":"p1","ids":null,"algorithm":"grid"}"#).unwrap();
    assert_eq!(short.direction, Direction::Down);
    assert_eq!(short.spacing, Spacing::default());
    assert_eq!(short.ids, None);
    assert!(serde_json::from_str::<Layout>(r#"{"page":"p1","algorithm":"spiral"}"#).is_err());
}
