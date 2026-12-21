//! C2: merges keep what people meant. Each scenario is two editors' edits
//! made concurrently through the server. The merged document is judged
//! against 03's merge rules (the expectation written in each case) and
//! against the same two updates merged by the judge's own replica offline:
//! the server must relay the CRDT faithfully, adding nothing and dropping
//! nothing (03 "Storage layout", "Undo", "Invariants", DM2).

use std::time::{Duration, Instant};

use diagrove_geom::{Point, Rect};
use diagrove_model::Document;
use diagrove_replica::{ElementInit, Op, Place, Replica, StyleValue};

use super::{case, ensure, need, Case, Check, Ctx, Fail, PATIENCE};
use crate::client::Client;

const M: &str = "03 Document model, Storage layout and DM2 (merge rules); 08 Updates";

fn el<'a>(d: &'a Document, page: usize, id: &str) -> Option<&'a diagrove_model::Element> {
    d.pages.get(page)?.get(id)
}

struct Pair {
    a: Client,
    b: Client,
    page: String,
    base: Vec<u8>,
    marks: (usize, usize),
    ctxdoc: (diagrove_authjudge::judge::User, String),
}

fn pair(ctx: &Ctx, tag: &str, text: &[u8]) -> Result<Pair, Fail> {
    let mut o = ctx.user(&format!("merge {tag}"))?;
    let d = ctx.create(&mut o, text)?;
    let p = ctx.user(&format!("merge {tag} b"))?;
    ctx.grant(&mut o, &d, &p, "editor")?;
    let a = ctx.connect("a", ctx.ep_session(&o, &d))?;
    let b = ctx.connect("b", ctx.ep_session(&p, &d))?;
    let page = need(
        a.replica
            .as_ref()
            .and_then(|r| r.page_keys().next().map(str::to_owned)),
        "page",
    )?;
    let base = need(a.replica.as_ref().map(Replica::snapshot), "snapshot")?;
    Ok(Pair {
        marks: (a.sent.len(), b.sent.len()),
        a,
        b,
        page,
        base,
        ctxdoc: (o, d),
    })
}

/// Waits until both replicas hold the same changes.
fn converge(p: &mut Pair) -> Check {
    ensure!(
        p.a.settle(PATIENCE) && p.b.settle(PATIENCE),
        "edits were not acknowledged"
    );
    let end = Instant::now() + PATIENCE * 2;
    while p.a.vv() != p.b.vv() && Instant::now() < end {
        p.a.pump(Duration::from_millis(20));
        p.b.pump(Duration::from_millis(20));
    }
    ensure!(p.a.vv() == p.b.vv(), "the two replicas did not converge");
    Ok(())
}

/// Both sides' edits made with neither having seen the other's.
fn concurrent(p: &mut Pair, a: Vec<Op>, b: Vec<Op>) -> Check {
    ensure!(p.a.edit(a), "a's edit failed locally");
    ensure!(p.b.edit(b), "b's edit failed locally");
    converge(p)
}

/// The merged document: both live replicas, a fresh client, the server's
/// sealed text and the offline merge must all agree. Returns it.
fn merged(ctx: &Ctx, p: &mut Pair) -> Result<Document, Fail> {
    let da = need(
        p.a.replica.as_ref().map(|r| r.document().clone()),
        "a's document",
    )?;
    let db = need(
        p.b.replica.as_ref().map(|r| r.document().clone()),
        "b's document",
    )?;
    ensure!(
        da == db,
        "the two replicas converged to different documents"
    );
    let mut off = Replica::load(&p.base, 0x0ff1_1e00)
        .map_err(|e| Fail::Mismatch(format!("offline load: {e:?}")))?;
    for s in p.a.sent[p.marks.0..]
        .iter()
        .chain(p.b.sent[p.marks.1..].iter())
    {
        off.import(&s.bytes)
            .map_err(|e| Fail::Mismatch(format!("offline import: {e:?}")))?;
    }
    ensure!(
        off.document() == &da,
        "the server's merge differs from the same updates merged offline"
    );
    let fresh = ctx.connect("fresh", ctx.ep_session(&p.ctxdoc.0, &p.ctxdoc.1))?;
    ensure!(
        fresh.replica.as_ref().is_some_and(|r| r.document() == &da),
        "a fresh client's document differs"
    );
    let (o, d) = (&mut p.ctxdoc.0, p.ctxdoc.1.clone());
    let (_, text) = ctx.read(o, &d)?;
    ensure!(
        super::docs::import(&text).is_some_and(|x| super::docs::same(&x, &da)),
        "the sealed text does not import to the merged document"
    );
    let r = need(p.a.replica.as_ref(), "replica")?;
    ensure!(
        super::docs::same(&r.rebuilt_document(), &da),
        "rebuilt_document() differs from document() (03 Invariants)"
    );
    Ok(da)
}

fn containers(tag: &str) -> Vec<u8> {
    format!(
        "<mxfile><diagram id=\"p1\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"g1\" value=\"{tag} 1\" style=\"container=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"0\" y=\"0\" width=\"300\" height=\"300\" as=\"geometry\"/></mxCell>\
<mxCell id=\"g2\" value=\"2\" style=\"container=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"400\" y=\"0\" width=\"300\" height=\"300\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram></mxfile>"
    )
    .into_bytes()
}

pub fn cases() -> Vec<Case> {
    vec![
        case(
            "C2",
            "merges",
            "move against restyle keeps both",
            M,
            |ctx| {
                let mut p = pair(ctx, "move restyle", &super::docs::base("mr"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::Move {
                        page: pg.clone(),
                        id: "a".into(),
                        to: Point { x: 200.0, y: 210.0 },
                    }],
                    vec![Op::SetStyle {
                        page: pg,
                        id: "a".into(),
                        key: "fillColor".into(),
                        value: StyleValue::Value("#ff0000".into()),
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                let a = need(el(&d, 0, "a"), "a")?;
                let g = need(a.geometry.as_ref(), "a's geometry")?;
                ensure!(
                    (g.x, g.y) == (200.0, 210.0),
                    "a is at ({}, {}), expected the move (200, 210)",
                    g.x,
                    g.y
                );
                ensure!(
                    a.style.get("fillColor") == Some("#ff0000"),
                    "the restyle was lost"
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "move against resize keeps both (DM2)",
            M,
            |ctx| {
                let mut p = pair(ctx, "move resize", &super::docs::base("mz"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::Move {
                        page: pg.clone(),
                        id: "a".into(),
                        to: Point { x: 77.0, y: 88.0 },
                    }],
                    vec![Op::Resize {
                        page: pg,
                        id: "a".into(),
                        to: Rect {
                            x: 40.0,
                            y: 40.0,
                            width: 333.0,
                            height: 44.0,
                        },
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                let g = need(
                    el(&d, 0, "a").and_then(|a| a.geometry.clone()),
                    "a's geometry",
                )?;
                ensure!(
                    (g.width, g.height) == (333.0, 44.0),
                    "size ({}, {}), expected the resize",
                    g.width,
                    g.height
                );
                // A resize to the same origin writes pos too; DM2 keeps x and y together.
                ensure!(
                    (g.x, g.y) == (77.0, 88.0) || (g.x, g.y) == (40.0, 40.0),
                    "position ({}, {}) mixes the two writes",
                    g.x,
                    g.y
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "delete against edit: the element stays deleted",
            M,
            |ctx| {
                let mut p = pair(ctx, "delete edit", &super::docs::base("de"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::DeleteElements {
                        page: pg.clone(),
                        ids: vec!["b".into()],
                        include_edges: false,
                    }],
                    vec![Op::SetLabel {
                        page: pg,
                        id: "b".into(),
                        text: "edited meanwhile".into(),
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                ensure!(
                    el(&d, 0, "b").is_none(),
                    "the deleted element came back after a concurrent edit"
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "delete against connect: the edge keeps its terminal naming the missing element",
            M,
            |ctx| {
                let mut p = pair(ctx, "delete connect", &super::docs::base("dc"))?;
                let pg = p.page.clone();
                let layer = need(super::page_and_layer(&p.b), "layer")?.1;
                concurrent(
                    &mut p,
                    vec![Op::DeleteElements {
                        page: pg.clone(),
                        ids: vec!["b".into()],
                        include_edges: false,
                    }],
                    vec![Op::CreateElement {
                        page: pg,
                        id: Some("e2".into()),
                        parent: layer,
                        place: Place::Top,
                        init: Box::new(ElementInit::edge("", Some("a"), Some("b"))),
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                ensure!(el(&d, 0, "b").is_none(), "b came back");
                let e2 = need(el(&d, 0, "e2"), "the new edge e2")?;
                ensure!(
                    e2.target.as_deref() == Some("b"),
                    "e2's target is {:?}; nothing is rewritten on merge",
                    e2.target
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "reparent against reparent into a cycle: one move wins everywhere",
            M,
            |ctx| {
                let mut p = pair(ctx, "cycle", &containers("cy"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::Reparent {
                        page: pg.clone(),
                        id: "g1".into(),
                        parent: "g2".into(),
                        place: Place::Top,
                        keep_position: true,
                    }],
                    vec![Op::Reparent {
                        page: pg,
                        id: "g2".into(),
                        parent: "g1".into(),
                        place: Place::Top,
                        keep_position: true,
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                let g1 = need(el(&d, 0, "g1"), "g1")?.parent.clone();
                let g2 = need(el(&d, 0, "g2"), "g2")?.parent.clone();
                let one_in_two = g1.as_deref() == Some("g2");
                let two_in_one = g2.as_deref() == Some("g1");
                ensure!(
                    one_in_two != two_in_one,
                    "parents g1 {g1:?}, g2 {g2:?}: exactly one move must win"
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "group against move: the group holds both, the moved element once",
            M,
            |ctx| {
                let mut p = pair(ctx, "group move", &super::docs::base("gm"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::Group {
                        page: pg.clone(),
                        ids: vec!["a".into(), "b".into()],
                        group_id: Some("grp".into()),
                        style: "group;".into(),
                    }],
                    vec![Op::Move {
                        page: pg,
                        id: "a".into(),
                        to: Point { x: 500.0, y: 500.0 },
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                ensure!(el(&d, 0, "grp").is_some(), "the group is missing");
                for id in ["a", "b"] {
                    let parent = need(el(&d, 0, id), id)?.parent.clone();
                    ensure!(
                        parent.as_deref() == Some("grp"),
                        "{id}'s parent is {parent:?}, expected the group"
                    );
                }
                let n = d.pages[0].elements().iter().filter(|e| e.id == "a").count();
                ensure!(n == 1, "a appears {n} times");
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "typing in one label keeps both insertions",
            M,
            |ctx| {
                let mut p = pair(ctx, "typing", &super::docs::base("ty"))?;
                let pg = p.page.clone();
                let before = need(
                    p.a.replica
                        .as_ref()
                        .and_then(|r| r.document().pages[0].get("a").map(|e| e.label.clone())),
                    "label",
                )?;
                let end = before.chars().count();
                concurrent(
                    &mut p,
                    vec![Op::SpliceLabel {
                        page: pg.clone(),
                        id: "a".into(),
                        at: 0,
                        delete: 0,
                        insert: "[left]".into(),
                    }],
                    vec![Op::SpliceLabel {
                        page: pg,
                        id: "a".into(),
                        at: end,
                        delete: 0,
                        insert: "[right]".into(),
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                let l = need(el(&d, 0, "a"), "a")?.label.clone();
                ensure!(l == format!("[left]{before}[right]"), "the label is {l:?}");
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "page removal against edits on it: the page stays removed",
            M,
            |ctx| {
                let mut p = pair(ctx, "page removal", &super::docs::two_pages("pr"))?;
                let keys: Vec<String> = need(p.a.replica.as_ref(), "replica")?
                    .page_keys()
                    .map(str::to_owned)
                    .collect();
                ensure!(keys.len() == 2, "setup: {} pages", keys.len());
                let p2 = keys[1].clone();
                concurrent(
                    &mut p,
                    vec![Op::RemovePage { page: p2.clone() }],
                    vec![Op::SetLabel {
                        page: p2.clone(),
                        id: "c".into(),
                        text: "edited on a removed page".into(),
                    }],
                )?;
                let d = merged(ctx, &mut p)?;
                ensure!(
                    d.pages.len() == 1,
                    "{} pages after the merge, expected 1",
                    d.pages.len()
                );
                ensure!(
                    !d.pages.iter().any(|pg| pg.get("c").is_some()),
                    "the removed page's element is still there"
                );
                Ok(())
            },
        ),
        case(
            "C2",
            "merges",
            "undo of a delete against an edit: the element returns with the edit",
            "03 Undo",
            |ctx| {
                let mut p = pair(ctx, "undo delete", &super::docs::base("ud"))?;
                let pg = p.page.clone();
                concurrent(
                    &mut p,
                    vec![Op::DeleteElements {
                        page: pg.clone(),
                        ids: vec!["b".into()],
                        include_edges: false,
                    }],
                    vec![Op::SetLabel {
                        page: pg,
                        id: "b".into(),
                        text: "edited while deleted".into(),
                    }],
                )?;
                ensure!(p.a.undo(), "a's undo did nothing");
                converge(&mut p)?;
                let d = merged(ctx, &mut p)?;
                let b = need(el(&d, 0, "b"), "b after the undo")?;
                ensure!(
                    b.label == "edited while deleted",
                    "b came back with label {:?}, expected the concurrent edit",
                    b.label
                );
                Ok(())
            },
        ),
    ]
}
