//! G5: the `Layout` operation (09 "Batch"). No position is compared with any
//! layout engine: the cases check the invariants the contract states, over
//! several graphs.

use std::collections::BTreeMap;

use diagrove_authjudge::judge::Browser;
use serde_json::{json, Value};

use super::fixtures::{self as fx, BOX_STYLE, EDGE_STYLE};
use super::{
    bounds, case, changed, elements, ensure, geometry, need, ops, ops_ok, ops_refused, short,
    str_of, Box4, Case, Check, Ctx, Fail,
};

const EPS: f64 = 0.01;

type Graph = (
    &'static [(&'static str, f64, f64)],
    &'static [(&'static str, &'static str, &'static str)],
);

/// A graph without a cycle: two shapes share a rank, one edge skips a rank,
/// one component stands apart and one shape has no edge.
const DAG: Graph = (
    &[
        ("a", 120.0, 60.0),
        ("b", 80.0, 40.0),
        ("c", 200.0, 100.0),
        ("d", 60.0, 60.0),
        ("e", 140.0, 50.0),
        ("f", 100.0, 80.0),
        ("g", 90.0, 30.0),
        ("h", 70.0, 70.0),
    ],
    &[
        ("ab", "a", "b"),
        ("ac", "a", "c"),
        ("bd", "b", "d"),
        ("cd", "c", "d"),
        ("de", "d", "e"),
        ("ae", "a", "e"),
        ("fg", "f", "g"),
    ],
);

/// A cycle a, b, c and a tail c, d, e whose edges are not part of it.
const CYCLIC: Graph = (
    &[
        ("a", 120.0, 60.0),
        ("b", 80.0, 40.0),
        ("c", 100.0, 100.0),
        ("d", 60.0, 60.0),
        ("e", 140.0, 50.0),
    ],
    &[
        ("ab", "a", "b"),
        ("bc", "b", "c"),
        ("ca", "c", "a"),
        ("cd", "c", "d"),
        ("de", "d", "e"),
    ],
);

/// Two trees; every parent's children are leaves of one size, or one child.
const FOREST: Graph = (
    &[
        ("r", 160.0, 60.0),
        ("m", 100.0, 50.0),
        ("n", 140.0, 70.0),
        ("m1", 80.0, 40.0),
        ("m2", 80.0, 40.0),
        ("n1", 60.0, 30.0),
        ("n2", 60.0, 30.0),
        ("n3", 60.0, 30.0),
        ("s", 90.0, 90.0),
        ("s1", 50.0, 50.0),
        ("s2", 50.0, 50.0),
    ],
    &[
        ("rm", "r", "m"),
        ("rn", "r", "n"),
        ("mm1", "m", "m1"),
        ("mm2", "m", "m2"),
        ("nn1", "n", "n1"),
        ("nn2", "n", "n2"),
        ("nn3", "n", "n3"),
        ("ss1", "s", "s1"),
        ("ss2", "s", "s2"),
    ],
);

fn layout(
    ids: Value,
    algorithm: &str,
    direction: Option<&str>,
    spacing: Option<(f64, f64)>,
) -> Value {
    let mut l = json!({"page": "p1", "ids": ids, "algorithm": algorithm});
    if let Some(d) = direction {
        l["direction"] = json!(d);
    }
    if let Some((node, rank)) = spacing {
        l["spacing"] = json!({"node": node, "rank": rank});
    }
    json!({"Layout": l})
}

/// What is read of a page before and after a layout.
struct Seen {
    list: Vec<Value>,
    boxes: BTreeMap<String, Box4>,
}

fn look(b: &mut Browser, doc: &str) -> Result<Seen, Fail> {
    let list = elements(b, doc, "p1")?;
    let mut boxes = BTreeMap::new();
    for e in &list {
        if str_of(e, "kind") == "shape" {
            boxes.insert(str_of(e, "id").to_owned(), bounds(e)?);
        }
    }
    Ok(Seen { list, boxes })
}

impl Seen {
    fn at(&self, id: &str) -> Result<Box4, Fail> {
        need(self.boxes.get(id).copied(), &format!("the box of {id}"))
    }
    fn el(&self, id: &str) -> Result<&Value, Fail> {
        need(super::find(&self.list, id), &format!("element {id}"))
    }
}

fn corner(s: &Seen, set: &[&str]) -> Result<(f64, f64), Fail> {
    let mut c = (f64::INFINITY, f64::INFINITY);
    for id in set {
        let b = s.at(id)?;
        c = (c.0.min(b.x), c.1.min(b.y));
    }
    Ok(c)
}

/// What holds after any layout.
fn kept(before: &Seen, after: &Seen, set: &[&str], edges: &[&str]) -> Check {
    for (i, a) in set.iter().enumerate() {
        let x = after.at(a)?;
        let was = before.at(a)?;
        ensure!(
            (x.w - was.w).abs() <= EPS && (x.h - was.h).abs() <= EPS,
            "the layout changed the size of {a} from {}x{} to {}x{}",
            was.w,
            was.h,
            x.w,
            x.h
        );
        let (e0, e1) = (before.el(a)?, after.el(a)?);
        ensure!(
            e0["label"] == e1["label"] && e0["style"] == e1["style"],
            "the layout changed the label or style of {a}"
        );
        for b in &set[i + 1..] {
            let y = after.at(b)?;
            let apart = x.right() <= y.x + EPS
                || y.right() <= x.x + EPS
                || x.bottom() <= y.y + EPS
                || y.bottom() <= x.y + EPS;
            ensure!(
                apart,
                "after the layout {a} ({x:?}) and {b} ({y:?}) overlap"
            );
        }
    }
    let (c0, c1) = (corner(before, set)?, corner(after, set)?);
    ensure!(
        (c0.0 - c1.0).abs() <= 0.5 && (c0.1 - c1.1).abs() <= 0.5,
        "the top-left of the set's box moved from {c0:?} to {c1:?}"
    );
    for e in edges {
        let el = after.el(e)?;
        ensure!(
            el["geometry"]["points"] == json!([]),
            "the edge {e} took part in the layout and still has waypoints {}",
            el["geometry"]["points"]
        );
    }
    Ok(())
}

/// The extent of a box along the flow, and across it.
fn along(b: Box4, direction: &str) -> ((f64, f64), (f64, f64)) {
    let (h, v) = ((b.x, b.right()), (b.y, b.bottom()));
    if matches!(direction, "down" | "up") {
        (v, h)
    } else {
        (h, v)
    }
}

/// Shapes in one rank at least `node` apart, ranks at least `rank` apart:
/// two shapes whose extents along the flow overlap share a rank.
fn spaced(after: &Seen, set: &[&str], direction: &str, node: f64, rank: f64) -> Check {
    for (i, a) in set.iter().enumerate() {
        for b in &set[i + 1..] {
            let (fa, ca) = along(after.at(a)?, direction);
            let (fb, cb) = along(after.at(b)?, direction);
            if fa.0 < fb.1 - EPS && fb.0 < fa.1 - EPS {
                let gap = (cb.0 - ca.1).max(ca.0 - cb.1);
                ensure!(
                    gap >= node - EPS,
                    "{a} and {b} share a rank and are {gap} apart (expected at least {node})"
                );
            } else {
                let gap = (fb.0 - fa.1).max(fa.0 - fb.1);
                ensure!(
                    gap >= rank - EPS,
                    "{a} and {b} are in different ranks {gap} apart (expected at least {rank})"
                );
            }
        }
    }
    Ok(())
}

/// Every edge given points in `direction`, its ends in different ranks.
fn points(after: &Seen, pairs: &[(&str, &str)], direction: &str, rank: f64) -> Check {
    for (s, t) in pairs {
        let (a, b) = (after.at(s)?, after.at(t)?);
        let gap = match direction {
            "down" => b.y - a.bottom(),
            "up" => a.y - b.bottom(),
            "right" => b.x - a.right(),
            _ => a.x - b.right(),
        };
        ensure!(
            gap >= rank - EPS,
            "the edge from {s} ({a:?}) to {t} ({b:?}) does not point {direction}: the gap along the flow is {gap} (expected at least {rank})"
        );
    }
    Ok(())
}

fn ids_of(g: Graph) -> Vec<&'static str> {
    g.0.iter().map(|n| n.0).collect()
}

fn edge_ids(g: Graph) -> Vec<&'static str> {
    g.1.iter().map(|e| e.0).collect()
}

fn pairs_of(g: Graph) -> Vec<(&'static str, &'static str)> {
    g.1.iter().map(|e| (e.1, e.2)).collect()
}

/// Lays out a graph on a fresh document and checks what always holds.
fn run_on(
    ctx: &Ctx,
    what: &str,
    g: Graph,
    algorithm: &str,
    direction: Option<&str>,
    spacing: Option<(f64, f64)>,
) -> Result<Seen, Fail> {
    let mut s = ctx.scene(what, &fx::graph(g.0, g.1))?;
    let before = look(&mut s.agent, &s.doc)?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([layout(Value::Null, algorithm, direction, spacing)]),
    )?;
    let after = look(&mut s.agent, &s.doc)?;
    let set = ids_of(g);
    kept(&before, &after, &set, &edge_ids(g))?;
    let (node, rank) = spacing.unwrap_or((40.0, 60.0));
    spaced(&after, &set, direction.unwrap_or("down"), node, rank)?;
    let moved: Vec<&str> = set
        .iter()
        .copied()
        .filter(|id| before.boxes.get(*id) != after.boxes.get(*id))
        .collect();
    let got = changed(&answer);
    for id in &moved {
        ensure!(
            got.contains(&(*id).to_owned()),
            "{id} moved but is not in changed: {got:?}"
        );
    }
    ensure!(!moved.is_empty(), "the layout moved nothing");
    Ok(after)
}

fn layered_default(ctx: &Ctx) -> Check {
    let after = run_on(ctx, "g5 layered", DAG, "layered", None, None)?;
    points(&after, &pairs_of(DAG), "down", 60.0)
}

fn layered_directions(ctx: &Ctx) -> Check {
    for d in ["right", "up", "left", "down"] {
        let after = run_on(
            ctx,
            &format!("g5 layered {d}"),
            DAG,
            "layered",
            Some(d),
            Some((25.0, 90.0)),
        )?;
        points(&after, &pairs_of(DAG), d, 90.0)?;
    }
    Ok(())
}

fn layered_cycle(ctx: &Ctx) -> Check {
    for d in ["down", "right"] {
        let after = run_on(
            ctx,
            &format!("g5 cycle {d}"),
            CYCLIC,
            "layered",
            Some(d),
            None,
        )?;
        points(&after, &[("c", "d"), ("d", "e")], d, 60.0)?;
    }
    Ok(())
}

fn spacing(ctx: &Ctx) -> Check {
    run_on(
        ctx,
        "g5 spacing wide",
        DAG,
        "layered",
        None,
        Some((130.0, 210.0)),
    )?;
    run_on(
        ctx,
        "g5 spacing zero",
        DAG,
        "layered",
        None,
        Some((0.0, 0.0)),
    )?;
    run_on(
        ctx,
        "g5 spacing max",
        CYCLIC,
        "layered",
        None,
        Some((1000.0, 1000.0)),
    )?;
    run_on(
        ctx,
        "g5 spacing tree",
        FOREST,
        "tree",
        None,
        Some((15.0, 35.0)),
    )?;
    run_on(
        ctx,
        "g5 spacing grid",
        DAG,
        "grid",
        None,
        Some((12.0, 34.0)),
    )?;
    Ok(())
}

fn centre(b: Box4, direction: &str) -> f64 {
    let (_, c) = along(b, direction);
    (c.0 + c.1) / 2.0
}

fn tree(ctx: &Ctx) -> Check {
    for d in ["down", "right"] {
        let after = run_on(ctx, &format!("g5 tree {d}"), FOREST, "tree", Some(d), None)?;
        points(&after, &pairs_of(FOREST), d, 60.0)?;
        for (parent, kids) in [
            ("m", &["m1", "m2"][..]),
            ("n", &["n1", "n2", "n3"]),
            ("s", &["s1", "s2"]),
        ] {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for k in kids {
                let (_, c) = along(after.at(k)?, d);
                lo = lo.min(c.0);
                hi = hi.max(c.1);
            }
            let want = (lo + hi) / 2.0;
            let got = centre(after.at(parent)?, d);
            ensure!(
                (got - want).abs() <= 1.0,
                "tree {d}: the centre of {parent} is at {got} and the middle of its children at {want} (expected the parent centred over them)"
            );
        }
    }
    Ok(())
}

fn tree_refusal(ctx: &Ctx) -> Check {
    for (what, g) in [("a shape with two parents", DAG), ("a cycle", CYCLIC)] {
        let mut s = ctx.scene("g5 not a forest", &fx::graph(g.0, g.1))?;
        let before = look(&mut s.agent, &s.doc)?;
        ops_refused(
            &mut s.agent,
            &s.doc,
            json!([layout(Value::Null, "tree", None, None)]),
            0,
            "layout",
        )
        .map_err(|e| match e {
            Fail::Mismatch(m) => Fail::Mismatch(format!("a tree layout of {what}: {m}")),
            e => e,
        })?;
        let after = look(&mut s.agent, &s.doc)?;
        ensure!(
            before.boxes == after.boxes,
            "the refused layout moved shapes"
        );
    }
    // The same graph without the edges that break the forest is laid out.
    let mut s = ctx.scene("g5 forest part", &fx::graph(DAG.0, DAG.1))?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([layout(json!(["a", "b", "c", "f", "g"]), "tree", None, None)]),
    )?;
    Ok(())
}

fn grid_rows(after: &Seen, order: &[&str], node: f64, rank: f64) -> Check {
    let n = order.len();
    let cols = (n as f64).sqrt().ceil() as usize;
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (after.at(order[i])?, after.at(order[j])?);
            if i / cols == j / cols {
                ensure!(
                    a.y < b.bottom() - EPS && b.y < a.bottom() - EPS,
                    "grid of {n}: {} and {} are not in one row (rows hold {cols} shapes: ceil(sqrt({n})))",
                    order[i],
                    order[j]
                );
                ensure!(
                    b.x - a.right() >= node - EPS,
                    "grid: {} is not after {} in its row by at least {node} (rows fill in the order given)",
                    order[j],
                    order[i]
                );
            } else {
                ensure!(
                    b.y - a.bottom() >= rank - EPS,
                    "grid of {n}: {} is not in a row below {} by at least {rank} (rows hold {cols} shapes: ceil(sqrt({n})))",
                    order[j],
                    order[i]
                );
            }
        }
    }
    Ok(())
}

fn grid(ctx: &Ctx) -> Check {
    // ids null: paint order, which is the fixture's order.
    let after = run_on(ctx, "g5 grid 8", DAG, "grid", None, None)?;
    grid_rows(&after, &ids_of(DAG), 40.0, 60.0)?;
    // An order given, of 5 and of 7 shapes.
    for order in [
        &["e", "a", "h", "c", "b"][..],
        &["g", "f", "e", "d", "c", "b", "a"],
    ] {
        let mut s = ctx.scene("g5 grid order", &fx::graph(DAG.0, DAG.1))?;
        let before = look(&mut s.agent, &s.doc)?;
        ops_ok(
            &mut s.agent,
            &s.doc,
            json!([layout(json!(order), "grid", None, Some((20.0, 30.0)))]),
        )?;
        let after = look(&mut s.agent, &s.doc)?;
        kept(&before, &after, order, &[])?;
        grid_rows(&after, order, 20.0, 30.0)?;
    }
    Ok(())
}

/// A page with a container and its child, a hidden layer, and a second
/// layer: for `ids` null and for moving containers.
fn nested() -> Vec<u8> {
    fx::file(&[fx::page(
        "p1",
        "Nested",
        &[
            fx::layer("1", None, true),
            fx::shape("a", "A", BOX_STYLE, "1", (100.0, 100.0, 120.0, 60.0)),
            fx::shape("b", "B", BOX_STYLE, "1", (130.0, 120.0, 120.0, 60.0)),
            fx::shape(
                "box",
                "Box",
                "swimlane;startSize=30;",
                "1",
                (700.0, 900.0, 220.0, 160.0),
            ),
            fx::shape("in1", "In 1", BOX_STYLE, "box", (20.0, 50.0, 80.0, 40.0)),
            fx::shape("in2", "In 2", BOX_STYLE, "box", (120.0, 50.0, 80.0, 40.0)),
            fx::edge(
                "ein",
                "",
                EDGE_STYLE,
                "box",
                Some("in1"),
                Some("in2"),
                &fx::waypoints(&[(110.0, 20.0)]),
            ),
            fx::edge(
                "ab",
                "",
                EDGE_STYLE,
                "1",
                Some("a"),
                Some("b"),
                &fx::waypoints(&[(15.0, 25.0)]),
            ),
            fx::edge(
                "bbox",
                "",
                EDGE_STYLE,
                "1",
                Some("b"),
                Some("box"),
                &fx::waypoints(&[(16.0, 26.0)]),
            ),
            fx::layer("hid", Some("Hidden"), false),
            fx::shape(
                "ghost",
                "Ghost",
                BOX_STYLE,
                "hid",
                (105.0, 105.0, 120.0, 60.0),
            ),
            fx::layer("l2", Some("Second"), true),
            fx::shape("c", "C", BOX_STYLE, "l2", (110.0, 110.0, 90.0, 90.0)),
        ]
        .concat(),
    )])
}

fn all_shapes(ctx: &Ctx) -> Check {
    for algorithm in ["layered", "grid"] {
        let mut s = ctx.scene("g5 ids null", &nested())?;
        let before = look(&mut s.agent, &s.doc)?;
        ops_ok(
            &mut s.agent,
            &s.doc,
            json!([layout(Value::Null, algorithm, None, None)]),
        )?;
        let after = look(&mut s.agent, &s.doc)?;
        let set = ["a", "b", "box", "c"];
        kept(&before, &after, &set, &["ab", "bbox"])?;
        spaced(&after, &set, "down", 40.0, 60.0)?;
        ensure!(
            after.at("ghost")? == before.at("ghost")?,
            "{algorithm} with ids null moved a shape of a hidden layer"
        );
        ensure!(
            after.at("box")? != before.at("box")?,
            "{algorithm} with ids null left the container where it was, on top of nothing"
        );
        for id in ["in1", "in2"] {
            ensure!(
                geometry(after.el(id)?)? == geometry(before.el(id)?)?,
                "{algorithm}: the stored geometry of {id}, inside a container, changed"
            );
            let (b0, b1) = (before.at(id)?, after.at(id)?);
            let (c0, c1) = (before.at("box")?, after.at("box")?);
            ensure!(
                (b1.x - c1.x - (b0.x - c0.x)).abs() <= EPS && (b1.y - c1.y - (b0.y - c0.y)).abs() <= EPS,
                "{algorithm}: {id} did not move with its container (it is at {b1:?}, the container at {c1:?})"
            );
        }
        ensure!(
            after.el("ein")?["geometry"]["points"] == before.el("ein")?["geometry"]["points"],
            "{algorithm}: the waypoints of an edge inside a container, which took no part, changed"
        );
    }
    Ok(())
}

fn named(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g5 ids", &fx::graph(DAG.0, DAG.1))?;
    let before = look(&mut s.agent, &s.doc)?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([layout(
            json!(["a", "b", "c", "d"]),
            "layered",
            Some("right"),
            None
        )]),
    )?;
    let after = look(&mut s.agent, &s.doc)?;
    let set = ["a", "b", "c", "d"];
    kept(&before, &after, &set, &["ab", "ac", "bd", "cd"])?;
    spaced(&after, &set, "right", 40.0, 60.0)?;
    points(
        &after,
        &[("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")],
        "right",
        60.0,
    )?;
    for id in ["e", "f", "g", "h"] {
        ensure!(
            after.at(id)? == before.at(id)?,
            "a layout of a, b, c and d moved {id}, which was not named"
        );
    }
    // Children of one container are a set too.
    let mut s = ctx.scene("g5 ids nested", &nested())?;
    let before = look(&mut s.agent, &s.doc)?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([layout(json!(["in1", "in2"]), "layered", None, None)]),
    )?;
    let after = look(&mut s.agent, &s.doc)?;
    kept(&before, &after, &["in1", "in2"], &["ein"])?;
    points(&after, &[("in1", "in2")], "down", 60.0)?;
    ensure!(
        after.at("box")? == before.at("box")?,
        "a layout of a container's children moved the container"
    );
    Ok(())
}

fn refusals(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g5 refusals", &nested())?;
    let before = look(&mut s.agent, &s.doc)?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 5.0, 5.0),
            layout(json!(["a", "in1"]), "layered", None, None)
        ]),
        1,
        "mixed_parents",
    )?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([layout(json!(["a", "c"]), "grid", None, None)]),
        0,
        "mixed_parents",
    )?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([layout(json!(["a", "nobody"]), "grid", None, None)]),
        0,
        "no_element",
    )?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([{"Layout": {"page": "nope", "ids": null, "algorithm": "grid"}}]),
        0,
        "no_page",
    )?;
    // The contract gives the range of spacing and the names of algorithms
    // and directions, not the status of a value outside them: 400 and 422
    // are both taken, an applied layout is not.
    let bad = [
        (
            "a spacing over 1000",
            json!({"Layout": {"page": "p1", "ids": null, "algorithm": "layered", "spacing": {"node": 1001, "rank": 60}}}),
        ),
        (
            "a negative spacing",
            json!({"Layout": {"page": "p1", "ids": null, "algorithm": "layered", "spacing": {"node": 40, "rank": -1}}}),
        ),
        (
            "an unknown algorithm",
            json!({"Layout": {"page": "p1", "ids": null, "algorithm": "radial"}}),
        ),
        (
            "an unknown direction",
            json!({"Layout": {"page": "p1", "ids": null, "algorithm": "layered", "direction": "sideways"}}),
        ),
    ];
    for (what, op) in bad {
        let r = ops(&mut s.agent, &s.doc, json!([op]));
        ensure!(
            (r.status == 400 || r.status == 422) && r.error_code().as_deref() == Some("invalid"),
            "a layout with {what} answered {} {} (expected 400 or 422 invalid)",
            r.status,
            short(&r)
        );
    }
    let after = look(&mut s.agent, &s.doc)?;
    ensure!(before.boxes == after.boxes, "a refused layout moved shapes");
    Ok(())
}

fn deterministic(ctx: &Ctx) -> Check {
    for (algorithm, g) in [
        ("layered", DAG),
        ("layered", CYCLIC),
        ("tree", FOREST),
        ("grid", DAG),
    ] {
        let mut seen: Vec<BTreeMap<String, Box4>> = Vec::new();
        for _ in 0..3 {
            let mut s = ctx.scene("g5 deterministic", &fx::graph(g.0, g.1))?;
            ops_ok(
                &mut s.agent,
                &s.doc,
                json!([layout(Value::Null, algorithm, None, None)]),
            )?;
            seen.push(look(&mut s.agent, &s.doc)?.boxes);
        }
        ensure!(
            seen[0] == seen[1] && seen[1] == seen[2],
            "the same document and {algorithm} layout gave different positions: {:?} and {:?} and {:?}",
            seen[0],
            seen[1],
            seen[2]
        );
    }
    Ok(())
}

fn in_batch(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g5 in a batch", &fx::basic())?;
    let before = look(&mut s.agent, &s.doc)?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_shape("p1", "n1", "1", "N1", BOX_STYLE, (40.0, 40.0, 100.0, 50.0)),
            fx::op_shape("p1", "n2", "1", "N2", BOX_STYLE, (45.0, 45.0, 100.0, 50.0)),
            fx::op_edge("p1", Some("bn1"), "1", "b", "n1"),
            fx::op_edge("p1", Some("n1n2"), "1", "n1", "n2"),
            layout(Value::Null, "layered", None, None),
        ]),
    )?;
    let after = look(&mut s.agent, &s.doc)?;
    let set = ["a", "b", "n1", "n2"];
    for id in set {
        let x = after.at(id)?;
        for other in set {
            if other != id {
                let y = after.at(other)?;
                let apart = x.right() <= y.x + EPS
                    || y.right() <= x.x + EPS
                    || x.bottom() <= y.y + EPS
                    || y.bottom() <= x.y + EPS;
                ensure!(
                    apart,
                    "{id} and {other} overlap after a layout in the batch that created them"
                );
            }
        }
    }
    spaced(&after, &set, "down", 40.0, 60.0)?;
    points(
        &after,
        &[("a", "b"), ("b", "n1"), ("n1", "n2")],
        "down",
        60.0,
    )?;
    let c = corner(&after, &set)?;
    let c0 = corner(&before, &["a", "b"])?;
    ensure!(
        (c.0 - c0.0).abs() <= 0.5 && (c.1 - c0.1).abs() <= 0.5,
        "the top-left of the set's box moved from {c0:?} to {c:?}"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G5", area, name, cites, run);
    const AFTER: &str = "09 Batch, Layout: After any layout";
    vec![
        c("layered", "layered: no overlap, default spacing, edges point down, sizes and top-left kept, waypoints cleared", AFTER, layered_default),
        c("layered", "layered in each direction: every edge points in direction", "09 Batch, Layout: every edge of the set that is not part of a cycle points in `direction`", layered_directions),
        c("layered", "layered with a cycle: the edges that are not part of it point in direction", "09 Batch, Layout: every edge of the set that is not part of a cycle points in `direction`", layered_cycle),
        c("spacing", "spacing: shapes in a rank at least node apart, ranks at least rank apart, 0 to 1000", "09 Batch, Layout: shapes in one rank are at least `node` apart and ranks at least `rank` apart", spacing),
        c("tree", "tree: a forest is laid out with each parent centred over its children", "09 Batch, Layout: `tree` ... centres a parent over its children", tree),
        c("tree", "tree: edges that do not form a forest are refused with code layout", "09 Batch, Layout: `tree` requires the edges of the set to form a forest (`layout` refusal otherwise)", tree_refusal),
        c("grid", "grid: rows of ceil(sqrt(n)) shapes in the order given, paint order for null", "09 Batch, Layout: `grid` ignores edges and fills rows of `ceil(sqrt(n))` shapes in the order given", grid),
        c("set", "ids null: the top-level shapes of visible layers; children move with their container", "09 Batch, Layout: `ids` null means every top-level shape of the page's visible layers", all_shapes),
        c("set", "ids: only the named shapes move, with the edges among them", "09 Batch, Layout: otherwise the named shapes; every edge with both ends in the set takes part", named),
        c("set", "shapes of mixed parents, unknown ids and pages, and values out of range are refused", "09 Batch, Layout: which must share one parent (`mixed_parents` otherwise); both spacings are 0 to 1000", refusals),
        c("deterministic", "the same document and operation give the same positions", "09 Batch, Layout: The result is deterministic", deterministic),
        c("set", "a layout in the batch that created its shapes and edges", "09 Batch: An operation may use ids that an earlier operation of the same batch created", in_batch),
    ]
}
