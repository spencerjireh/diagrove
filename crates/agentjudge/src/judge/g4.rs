//! G4: the batch (09 "Batch"). Every operation of 03's JSON form is sent and
//! its effect read back through `elements`, `pages` and the outline.

use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::{Body, Browser};
use serde_json::{json, Value};

use super::fixtures::{self as fx, EDGE_STYLE};
use super::{
    absent, bounds, case, changed, close, created, element, elements, elements_body, ensure,
    expect_error, geometry, need, num, ops, ops_ok, ops_refused, outline, pages, short, state,
    str_of, style, style_value, Case, Check, Ctx, Fail, Scene,
};

fn scene(ctx: &Ctx, what: &str) -> Result<Scene, Fail> {
    ctx.scene(what, &fx::work())
}

fn ids_of(list: &[Value]) -> Vec<String> {
    list.iter().map(|e| str_of(e, "id").to_owned()).collect()
}

fn before(list: &[String], a: &str, b: &str) -> bool {
    let at = |x: &str| list.iter().position(|i| i == x);
    matches!((at(a), at(b)), (Some(x), Some(y)) if x < y)
}

fn create(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 create")?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_shape("p1", "n1", "1", "New <b>one</b>", "ellipse;whiteSpace=wrap;html=1;", (500.0, 40.0, 90.0, 50.0)),
            {"CreateElement": {"page": "p1", "id": "n2", "parent": "group1", "place": "Bottom", "init": {
                "kind": "Shape", "label": "inner", "style": "whiteSpace=wrap;",
                "geometry": {"x": 110.0, "y": 20.0, "width": 60.0, "height": 30.0},
                "visible": false, "connectable": false, "collapsed": true,
                "properties": [["owner", "ops"]],
            }}},
            {"CreateElement": {"page": "p1", "id": "ne", "parent": "1", "place": {"Below": "a"}, "init": {
                "kind": "Edge", "label": "link", "style": EDGE_STYLE,
                "geometry": {"relative": true, "points": [{"x": 250.0, "y": 150.0}]},
                "source": "c", "target": "n1",
            }}},
        ]),
    )?;
    for (i, id) in [(0, "n1"), (1, "n2"), (2, "ne")] {
        ensure!(
            created(&answer, i).as_deref() == Some(id),
            "created for operation {i} is {:?} (expected {id})",
            created(&answer, i)
        );
    }
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(super::find(&list, id).cloned(), &format!("element {id}"));
    let n1 = get("n1")?;
    ensure!(
        str_of(&n1, "kind") == "shape" && str_of(&n1, "parent") == "1",
        "n1 is {} under {}",
        n1["kind"],
        n1["parent"]
    );
    ensure!(
        str_of(&n1, "label") == "New <b>one</b>",
        "n1 has label {}",
        n1["label"]
    );
    ensure!(
        str_of(&n1, "text") == "New one",
        "n1 has text {}",
        n1["text"]
    );
    ensure!(
        style(&n1) == ["ellipse", "whiteSpace=wrap", "html=1"],
        "n1 has style {}",
        n1["style"]
    );
    ensure!(
        geometry(&n1)?.near(500.0, 40.0, 90.0, 50.0),
        "n1 has geometry {}",
        n1["geometry"]
    );
    let n2 = get("n2")?;
    ensure!(
        str_of(&n2, "parent") == "group1",
        "n2 has parent {}",
        n2["parent"]
    );
    ensure!(
        bounds(&n2)?.near(410.0, 220.0, 60.0, 30.0),
        "n2 has bounds {} (expected 410,220 60x30: inside the group at 300,200)",
        n2["bounds"]
    );
    ensure!(
        n2["visible"] == json!(false)
            && n2["connectable"] == json!(false)
            && n2["collapsed"] == json!(true),
        "n2 has flags {} {} {}",
        n2["visible"],
        n2["connectable"],
        n2["collapsed"]
    );
    ensure!(
        n2["properties"] == json!([["owner", "ops"]]),
        "n2 has properties {}",
        n2["properties"]
    );
    let ne = get("ne")?;
    ensure!(
        str_of(&ne, "kind") == "edge"
            && str_of(&ne, "source") == "c"
            && str_of(&ne, "target") == "n1",
        "ne is {} from {} to {}",
        ne["kind"],
        ne["source"],
        ne["target"]
    );
    ensure!(
        ne["geometry"]["points"] == json!([{"x": 250.0, "y": 150.0}]),
        "ne has points {}",
        ne["geometry"]["points"]
    );
    let order = ids_of(&list);
    ensure!(
        before(&order, "ne", "a"),
        "ne was placed Below a but is listed after it: {order:?}"
    );
    ensure!(
        before(&order, "n2", "d"),
        "n2 was placed at the Bottom of group1 but is listed after d: {order:?}"
    );
    ensure!(
        before(&order, "group1", "n1"),
        "n1 was placed at the Top but is listed before group1: {order:?}"
    );
    Ok(())
}

fn geometry_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 geometry")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 70.0, 90.0),
            {"Resize": {"page": "p1", "id": "b", "to": {"x": 310.0, "y": 50.0, "width": 150.0, "height": 70.0}}},
            {"Rotate": {"page": "p1", "id": "c", "degrees": 90.0}},
            {"SetOffset": {"page": "p1", "id": "label1", "offset": {"x": 5.0, "y": -12.0}}},
            fx::op_move("p1", "d", 30.0, 35.0),
        ]),
    )?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(super::find(&list, id).cloned(), &format!("element {id}"));
    let a = get("a")?;
    ensure!(
        geometry(&a)?.near(70.0, 90.0, 120.0, 60.0) && bounds(&a)?.near(70.0, 90.0, 120.0, 60.0),
        "after Move, a has geometry {} and bounds {}",
        a["geometry"],
        a["bounds"]
    );
    let b = get("b")?;
    ensure!(
        geometry(&b)?.near(310.0, 50.0, 150.0, 70.0),
        "after Resize, b has geometry {}",
        b["geometry"]
    );
    let c = get("c")?;
    ensure!(
        style_value(&c, "rotation").and_then(|v| v.parse::<f64>().ok()) == Some(90.0),
        "after Rotate, c has style {} (expected rotation=90)",
        c["style"]
    );
    let l = get("label1")?;
    let o = &l["geometry"]["offset"];
    ensure!(
        close(num(o, "x"), 5.0) && close(num(o, "y"), -12.0),
        "after SetOffset, label1 has offset {o}"
    );
    let d = get("d")?;
    ensure!(
        geometry(&d)?.near(30.0, 35.0, 80.0, 40.0) && bounds(&d)?.near(330.0, 235.0, 80.0, 40.0),
        "after Move inside a group, d has geometry {} and bounds {}",
        d["geometry"],
        d["bounds"]
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"SetOffset": {"page": "p1", "id": "label1", "offset": null}}]),
    )?;
    let l = element(&mut s.agent, &s.doc, "p1", "label1")?;
    ensure!(
        l["geometry"]["offset"].is_null(),
        "after SetOffset null, label1 has offset {}",
        l["geometry"]["offset"]
    );
    Ok(())
}

fn style_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 style")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"SetStyle": {"page": "p1", "id": "a", "key": "fillColor", "value": {"Value": "#ff0000"}}},
            {"SetStyle": {"page": "p1", "id": "a", "key": "rounded", "value": "Unset"}},
            {"SetStyle": {"page": "p1", "id": "b", "key": "ellipse", "value": "Token"}},
            {"ReplaceStyle": {"page": "p1", "id": "c", "style": "shape=hexagon;fillColor=#00ff00;"}},
        ]),
    )?;
    let a = element(&mut s.agent, &s.doc, "p1", "a")?;
    ensure!(
        style_value(&a, "fillColor").as_deref() == Some("#ff0000"),
        "after SetStyle, a has style {}",
        a["style"]
    );
    ensure!(
        style_value(&a, "rounded").is_none() && style_value(&a, "html").as_deref() == Some("1"),
        "after SetStyle Unset, a has style {} (expected rounded gone, the rest kept)",
        a["style"]
    );
    let b = element(&mut s.agent, &s.doc, "p1", "b")?;
    ensure!(
        style(&b).iter().any(|t| t == "ellipse"),
        "after SetStyle Token, b has style {} (expected the bare token ellipse)",
        b["style"]
    );
    let c = element(&mut s.agent, &s.doc, "p1", "c")?;
    ensure!(
        style(&c) == ["shape=hexagon", "fillColor=#00ff00"],
        "after ReplaceStyle, c has style {}",
        c["style"]
    );
    let text = outline(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        text.contains("shape c \"C\" hexagon @40,200 120x60")
            && text.contains("shape b \"B\" ellipse @300,40 120x60"),
        "the outline does not show the new kinds: {text:?}"
    );
    Ok(())
}

fn label_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 label")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_label("p1", "b", "Check <i>stock</i>"),
            {"SpliceLabel": {"page": "p1", "id": "a", "at": 0, "delete": 5, "insert": "Begin"}},
            {"SpliceLabel": {"page": "p1", "id": "c", "at": 1, "delete": 0, "insert": "\u{e9}!"}},
            fx::op_label("p1", "e1", "then"),
        ]),
    )?;
    let b = element(&mut s.agent, &s.doc, "p1", "b")?;
    ensure!(
        str_of(&b, "label") == "Check <i>stock</i>" && str_of(&b, "text") == "Check stock",
        "after SetLabel, b has label {} and text {}",
        b["label"],
        b["text"]
    );
    let a = element(&mut s.agent, &s.doc, "p1", "a")?;
    ensure!(
        str_of(&a, "label") == "Begin",
        "after SpliceLabel, a has label {}",
        a["label"]
    );
    let c = element(&mut s.agent, &s.doc, "p1", "c")?;
    ensure!(
        str_of(&c, "label") == "C\u{e9}!",
        "after SpliceLabel, c has label {}",
        c["label"]
    );
    let text = outline(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        text.contains("edge e1 a -> b \"then\""),
        "the outline does not show the edge's new label: {text:?}"
    );
    Ok(())
}

fn structure_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 structure")?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"Reparent": {"page": "p1", "id": "d", "parent": "1", "place": "Top", "keep_position": true}},
            {"Reparent": {"page": "p1", "id": "c", "parent": "group1", "place": "Top", "keep_position": false}},
            {"Reorder": {"page": "p1", "id": "b", "place": "Bottom"}},
            {"Group": {"page": "p1", "ids": ["a", "b"], "group_id": "g9", "style": "group"}},
        ]),
    )?;
    ensure!(
        created(&answer, 3).as_deref() == Some("g9"),
        "created for the Group is {:?} (expected g9)",
        created(&answer, 3)
    );
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(super::find(&list, id).cloned(), &format!("element {id}"));
    let d = get("d")?;
    ensure!(
        str_of(&d, "parent") == "1" && bounds(&d)?.near(320.0, 220.0, 80.0, 40.0) && geometry(&d)?.near(320.0, 220.0, 80.0, 40.0),
        "after Reparent with keep_position, d is under {} with geometry {} and bounds {} (expected it to stay at 320,220 on the page)",
        d["parent"],
        d["geometry"],
        d["bounds"]
    );
    let c = get("c")?;
    ensure!(
        str_of(&c, "parent") == "group1" && geometry(&c)?.near(40.0, 200.0, 120.0, 60.0) && bounds(&c)?.near(340.0, 400.0, 120.0, 60.0),
        "after Reparent without keep_position, c is under {} with geometry {} and bounds {} (expected its stored geometry kept)",
        c["parent"],
        c["geometry"],
        c["bounds"]
    );
    let g = get("g9")?;
    ensure!(
        str_of(&g, "kind") == "shape" && style(&g) == ["group"] && bounds(&g)?.near(40.0, 40.0, 380.0, 60.0),
        "the new group is {} with style {} and bounds {} (expected the box of a and b: 40,40 380x60)",
        g["kind"],
        g["style"],
        g["bounds"]
    );
    for (id, x) in [("a", 40.0), ("b", 300.0)] {
        let e = get(id)?;
        ensure!(
            str_of(&e, "parent") == "g9" && bounds(&e)?.near(x, 40.0, 120.0, 60.0),
            "after Group, {id} is under {} with bounds {} (expected under g9, where it was)",
            e["parent"],
            e["bounds"]
        );
    }
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"Ungroup": {"page": "p1", "id": "g9"}}]),
    )?;
    ensure!(
        !changed(&answer).contains(&"g9".to_owned()),
        "changed lists the removed group: {:?}",
        changed(&answer)
    );
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        super::find(&list, "g9").is_none(),
        "after Ungroup, the group is still there"
    );
    for (id, x) in [("a", 40.0), ("b", 300.0)] {
        let e = need(super::find(&list, id).cloned(), &format!("element {id}"))?;
        ensure!(
            str_of(&e, "parent") == "1" && bounds(&e)?.near(x, 40.0, 120.0, 60.0),
            "after Ungroup, {id} is under {} with bounds {}",
            e["parent"],
            e["bounds"]
        );
    }
    Ok(())
}

fn reorder(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 reorder")?;
    let order = |b: &mut Browser, doc: &str| -> Result<Vec<String>, Fail> {
        Ok(ids_of(&elements(b, doc, "p1")?)
            .into_iter()
            .filter(|i| ["a", "b", "c"].contains(&i.as_str()))
            .collect())
    };
    ensure!(
        order(&mut s.agent, &s.doc)? == ["a", "b", "c"],
        "the fixture's order is not a, b, c"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"Reorder": {"page": "p1", "id": "c", "place": "Bottom"}}]),
    )?;
    let got = order(&mut s.agent, &s.doc)?;
    ensure!(
        got == ["c", "a", "b"],
        "after Reorder Bottom of c the order is {got:?}"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"Reorder": {"page": "p1", "id": "c", "place": {"Above": "a"}}}]),
    )?;
    let got = order(&mut s.agent, &s.doc)?;
    ensure!(
        got == ["a", "c", "b"],
        "after Reorder Above a of c the order is {got:?}"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"Reorder": {"page": "p1", "id": "a", "place": "Top"}}]),
    )?;
    let all = ids_of(&elements(&mut s.agent, &s.doc, "p1")?);
    ensure!(
        before(&all, "group1", "a") && before(&all, "b", "a"),
        "after Reorder Top of a the order is {all:?}"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"Reorder": {"page": "p1", "id": "a", "place": {"Below": "c"}}}]),
    )?;
    let got = order(&mut s.agent, &s.doc)?;
    ensure!(
        got == ["a", "c", "b"],
        "after Reorder Below c of a the order is {got:?}"
    );
    Ok(())
}

fn edge_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 edges")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"SetTerminal": {"page": "p1", "edge": "e1", "end": "Target", "terminal": "c", "point": null}},
            {"SetWaypoints": {"page": "p1", "edge": "e1", "points": [{"x": 10.0, "y": 150.0}, {"x": 20.0, "y": 160.0}]}},
        ]),
    )?;
    let e = element(&mut s.agent, &s.doc, "p1", "e1")?;
    ensure!(
        str_of(&e, "source") == "a" && str_of(&e, "target") == "c",
        "after SetTerminal, e1 runs from {} to {}",
        e["source"],
        e["target"]
    );
    ensure!(
        e["geometry"]["points"] == json!([{"x": 10.0, "y": 150.0}, {"x": 20.0, "y": 160.0}]),
        "after SetWaypoints, e1 has points {}",
        e["geometry"]["points"]
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"SetTerminal": {"page": "p1", "edge": "e1", "end": "Source", "terminal": null, "point": {"x": 500.0, "y": 20.0}}},
            {"SetWaypoints": {"page": "p1", "edge": "e1", "points": []}},
        ]),
    )?;
    let e = element(&mut s.agent, &s.doc, "p1", "e1")?;
    let sp = &e["geometry"]["source_point"];
    ensure!(
        e["source"].is_null() && close(num(sp, "x"), 500.0) && close(num(sp, "y"), 20.0),
        "after disconnecting with a point, e1 has source {} and source_point {sp}",
        e["source"]
    );
    ensure!(
        e["geometry"]["points"] == json!([]),
        "e1 still has waypoints"
    );
    let text = outline(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        text.contains("edge e1 (500,20) -> c"),
        "the outline does not show the free end: {text:?}"
    );
    Ok(())
}

fn flag_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 flags")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"SetFlag": {"page": "p1", "id": "a", "flag": "Visible", "value": false}},
            {"SetFlag": {"page": "p1", "id": "b", "flag": "Connectable", "value": false}},
            {"SetFlag": {"page": "p1", "id": "group1", "flag": "Collapsed", "value": true}},
            {"SetProperty": {"page": "p1", "id": "c", "key": "owner", "value": "team-b"}},
            {"SetProperty": {"page": "p1", "id": "c", "key": "tier", "value": "2"}},
        ]),
    )?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(super::find(&list, id).cloned(), &format!("element {id}"));
    ensure!(
        get("a")?["visible"] == json!(false),
        "after SetFlag Visible false, a is visible"
    );
    ensure!(
        get("b")?["connectable"] == json!(false),
        "after SetFlag Connectable false, b is connectable"
    );
    ensure!(
        get("group1")?["collapsed"] == json!(true),
        "after SetFlag Collapsed true, group1 is not collapsed"
    );
    ensure!(
        get("c")?["properties"] == json!([["owner", "team-b"], ["tier", "2"]]),
        "after SetProperty, c has properties {}",
        get("c")?["properties"]
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"SetProperty": {"page": "p1", "id": "c", "key": "owner", "value": null}},
            {"SetFlag": {"page": "p1", "id": "a", "flag": "Visible", "value": true}},
        ]),
    )?;
    let c = element(&mut s.agent, &s.doc, "p1", "c")?;
    ensure!(
        c["properties"] == json!([["tier", "2"]]),
        "after SetProperty null, c has properties {}",
        c["properties"]
    );
    ensure!(
        element(&mut s.agent, &s.doc, "p1", "a")?["visible"] == json!(true),
        "a is still hidden"
    );
    Ok(())
}

fn delete(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 delete")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_edge("p1", Some("e2"), "1", "c", "d")]),
    )?;
    // Without include_edges the edge stays, its end a free point where the shape was.
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"DeleteElements": {"page": "p1", "ids": ["b"], "include_edges": false}}]),
    )?;
    ensure!(
        !changed(&answer).contains(&"b".to_owned()),
        "changed lists the removed element: {:?}",
        changed(&answer)
    );
    ensure!(absent(&mut s.agent, &s.doc, "p1", "b")?, "b is still there");
    let e = element(&mut s.agent, &s.doc, "p1", "e1")?;
    let tp = &e["geometry"]["target_point"];
    let (x, y) = (num(tp, "x"), num(tp, "y"));
    ensure!(
        e["target"].is_null() && (299.0..=421.0).contains(&x) && (39.0..=101.0).contains(&y),
        "after deleting b without its edges, e1 has target {} and target_point {tp} (expected a free end where b was, within 300,40 120x60)",
        e["target"]
    );
    // With include_edges the edges go too, and so does everything below.
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"DeleteElements": {"page": "p1", "ids": ["group1", "a"], "include_edges": true}}]),
    )?;
    for id in ["group1", "d", "a", "e1", "label1", "e2"] {
        ensure!(
            absent(&mut s.agent, &s.doc, "p1", id)?,
            "{id} is still there after its element was deleted with include_edges"
        );
    }
    ensure!(
        !absent(&mut s.agent, &s.doc, "p1", "c")?,
        "c was deleted too"
    );
    Ok(())
}

fn layer_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 layers")?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"AddLayer": {"page": "p1", "id": "L2", "name": "Top layer"}},
            fx::op_shape("p1", "onl2", "L2", "On it", "whiteSpace=wrap;", (40.0, 400.0, 100.0, 40.0)),
            {"AddLayer": {"page": "p1", "id": null, "name": "Generated"}},
            {"SetFlag": {"page": "p1", "id": "L2", "flag": "Visible", "value": false}},
        ]),
    )?;
    ensure!(
        created(&answer, 0).as_deref() == Some("L2"),
        "created for AddLayer is {:?} (expected L2)",
        created(&answer, 0)
    );
    let generated = need(
        created(&answer, 2),
        "created for the AddLayer with a null id",
    )?;
    ensure!(
        !generated.is_empty() && generated != "L2",
        "the generated layer id is {generated:?}"
    );
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let l2 = need(super::find(&list, "L2").cloned(), "the layer L2")?;
    ensure!(
        str_of(&l2, "kind") == "layer"
            && str_of(&l2, "label") == "Top layer"
            && str_of(&l2, "parent") == "0",
        "L2 is {} {} under {}",
        l2["kind"],
        l2["label"],
        l2["parent"]
    );
    ensure!(l2["visible"] == json!(false), "L2 is visible after SetFlag");
    let g = need(
        super::find(&list, &generated).cloned(),
        "the generated layer",
    )?;
    ensure!(
        str_of(&g, "kind") == "layer" && str_of(&g, "label") == "Generated",
        "the generated layer is {g}"
    );
    let order = ids_of(&list);
    ensure!(
        before(&order, "1", "L2") && before(&order, "L2", &generated),
        "a new layer goes in front of the others; the order is {order:?}"
    );
    let text = outline(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        text.contains(
            "\nlayer L2 \"Top layer\" hidden\n  shape onl2 \"On it\" rect @40,400 100x40"
        ),
        "the outline does not show the new layer: {text:?}"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([{"RemoveLayer": {"page": "p1", "id": "L2"}}]),
    )?;
    ensure!(
        absent(&mut s.agent, &s.doc, "p1", "L2")?,
        "L2 is still there after RemoveLayer"
    );
    ensure!(
        absent(&mut s.agent, &s.doc, "p1", "onl2")?,
        "the removed layer's shape is still there"
    );
    Ok(())
}

fn page_ops(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 pages")?;
    let keys = |b: &mut Browser, doc: &str| -> Result<Vec<String>, Fail> {
        Ok(pages(b, doc)?
            .iter()
            .map(|p| str_of(p, "key").to_owned())
            .collect())
    };
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"AddPage": {"key": "p9", "name": "Added", "index": 1}},
            {"AddPage": {"key": null, "name": "Generated", "index": 99}},
            {"RenamePage": {"page": "p2", "name": "Renamed"}},
        ]),
    )?;
    ensure!(
        created(&answer, 0).as_deref() == Some("p9"),
        "created for AddPage is {:?} (expected the page key p9)",
        created(&answer, 0)
    );
    let generated = need(
        created(&answer, 1),
        "created for the AddPage with a null key",
    )?;
    let got = keys(&mut s.agent, &s.doc)?;
    ensure!(
        got == ["p1", "p9", "p2", generated.as_str()],
        "after AddPage at 1 and at the end the pages are {got:?}"
    );
    let list = pages(&mut s.agent, &s.doc)?;
    ensure!(
        str_of(&list[1], "name") == "Added",
        "the added page is named {}",
        list[1]["name"]
    );
    ensure!(
        str_of(&list[2], "name") == "Renamed",
        "after RenamePage, p2 is named {}",
        list[2]["name"]
    );
    let layers = elements(&mut s.agent, &s.doc, "p9")?;
    let kinds: Vec<&str> = layers.iter().map(|e| str_of(e, "kind")).collect();
    ensure!(
        kinds == ["root", "layer"],
        "a new page has {kinds:?} (expected a root and one layer)"
    );
    let before_settings = elements_body(&mut s.agent, &s.doc, "p9")?["page"]["settings"].clone();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            {"MovePage": {"page": "p9", "index": 0}},
            {"RemovePage": {"page": generated}},
            {"SetPageSettings": {"page": "p9", "settings": {
                "page_width": 1234.0, "page_height": 777.0, "background": "#ffeecc",
                "grid": false, "shadow": true, "math": false,
            }}},
        ]),
    )?;
    let got = keys(&mut s.agent, &s.doc)?;
    ensure!(
        got == ["p9", "p1", "p2"],
        "after MovePage to 0 and RemovePage the pages are {got:?}"
    );
    let after = elements_body(&mut s.agent, &s.doc, "p9")?["page"]["settings"].clone();
    ensure!(
        after != before_settings && after.to_string().contains("#ffeecc") && after.to_string().contains("1234"),
        "after SetPageSettings the page's settings are {after} (expected the background #ffeecc and the width 1234 in them)"
    );
    Ok(())
}

fn page_by_number(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 at-n")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_label("@2", "z", "second page"),
            fx::op_label("@1", "a", "first page"),
        ]),
    )?;
    ensure!(
        str_of(&element(&mut s.agent, &s.doc, "p2", "z")?, "label") == "second page",
        "an operation on page @2 did not reach p2"
    );
    ensure!(
        str_of(&element(&mut s.agent, &s.doc, "p1", "a")?, "label") == "first page",
        "an operation on page @1 did not reach p1"
    );
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("@3", "a", "x")]),
        0,
        "no_page",
    )?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("@0", "a", "x")]),
        0,
        "no_page",
    )
}

fn atomic(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 atomic")?;
    let state_before = state(&mut s.agent, &s.doc)?;
    let outline_before = outline(&mut s.agent, &s.doc, "p1")?;
    let pages_before = pages(&mut s.agent, &s.doc)?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 900.0, 900.0),
            fx::op_shape("p1", "fresh", "1", "Fresh", "whiteSpace=wrap;", (0.0, 0.0, 10.0, 10.0)),
            {"AddPage": {"key": "px", "name": "X", "index": 0}},
            fx::op_label("p1", "ghost", "nobody"),
            fx::op_label("p1", "b", "never"),
        ]),
        3,
        "no_element",
    )?;
    ensure!(
        outline(&mut s.agent, &s.doc, "p1")? == outline_before,
        "the operations before a refused one stayed applied: the outline changed"
    );
    ensure!(
        pages(&mut s.agent, &s.doc)? == pages_before,
        "the operations before a refused one stayed applied: the pages changed"
    );
    ensure!(
        state(&mut s.agent, &s.doc)? == state_before,
        "the state changed though the batch was refused"
    );
    let v = ctx.sync.storage(&s.doc)?;
    ensure!(
        v.get("unsealed").and_then(Value::as_bool) == Some(false),
        "a refused batch left unsealed edits: storage says {v}"
    );
    Ok(())
}

fn ids_in_batch(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 ids")?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_shape("p1", "k1", "1", "K1", "whiteSpace=wrap;", (600.0, 40.0, 80.0, 40.0)),
            fx::op_shape("p1", "k2", "1", "K2", "whiteSpace=wrap;", (600.0, 140.0, 80.0, 40.0)),
            fx::op_edge("p1", Some("k3"), "1", "k1", "k2"),
            fx::op_move("p1", "k1", 610.0, 50.0),
            {"Group": {"page": "p1", "ids": ["k1", "k2"], "group_id": "kg", "style": "group"}},
            {"AddPage": {"key": "kp", "name": "Made here", "index": 9}},
            fx::op_shape("kp", "onkp", "1", "On the new page", "whiteSpace=wrap;", (10.0, 10.0, 80.0, 40.0)),
            {"CreateElement": {"page": "p1", "id": null, "parent": "1", "init": {"kind": "Shape", "label": "anon",
                "geometry": {"x": 700.0, "y": 300.0, "width": 50.0, "height": 50.0}}}},
        ]),
    )?;
    for (i, id) in [
        (0, "k1"),
        (1, "k2"),
        (2, "k3"),
        (4, "kg"),
        (5, "kp"),
        (6, "onkp"),
    ] {
        ensure!(
            created(&answer, i).as_deref() == Some(id),
            "created for operation {i} is {:?} (expected {id}: a free caller-chosen id is kept)",
            created(&answer, i)
        );
    }
    ensure!(
        created(&answer, 3).is_none(),
        "created has an entry for a Move: {}",
        answer["created"]
    );
    let n = answer["created"].as_array().map_or(0, Vec::len);
    ensure!(
        n == 7,
        "created has {n} entries (expected 7: one per creating operation)"
    );
    let anon = need(
        created(&answer, 7),
        "created for the CreateElement with a null id",
    )?;
    ensure!(!anon.is_empty(), "the generated id is empty");
    let e = element(&mut s.agent, &s.doc, "p1", &anon)?;
    ensure!(
        str_of(&e, "label") == "anon",
        "the generated id {anon} names {}",
        e["label"]
    );
    let k3 = element(&mut s.agent, &s.doc, "p1", "k3")?;
    ensure!(
        str_of(&k3, "source") == "k1" && str_of(&k3, "target") == "k2",
        "the edge between two shapes of the same batch runs from {} to {}",
        k3["source"],
        k3["target"]
    );
    let k1 = element(&mut s.agent, &s.doc, "p1", "k1")?;
    ensure!(
        str_of(&k1, "parent") == "kg" && bounds(&k1)?.near(610.0, 50.0, 80.0, 40.0),
        "k1 is under {} with bounds {}",
        k1["parent"],
        k1["bounds"]
    );
    ensure!(
        str_of(&element(&mut s.agent, &s.doc, "kp", "onkp")?, "label") == "On the new page",
        "the shape on the page added in the same batch is missing"
    );
    Ok(())
}

fn changed_list(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 changed")?;
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 50.0, 50.0),
            fx::op_label("p1", "a", "moved"),
            fx::op_shape("p1", "tmp", "1", "Temp", "whiteSpace=wrap;", (600.0, 40.0, 80.0, 40.0)),
            fx::op_shape("p1", "kept", "1", "Kept", "whiteSpace=wrap;", (600.0, 140.0, 80.0, 40.0)),
            {"DeleteElements": {"page": "p1", "ids": ["tmp", "c"], "include_edges": true}},
            fx::op_label("p2", "z", "other page"),
        ]),
    )?;
    let got = changed(&answer);
    for id in ["a", "kept", "z"] {
        ensure!(
            got.contains(&id.to_owned()),
            "changed is {got:?} (expected {id} in it)"
        );
    }
    for id in ["tmp", "c"] {
        ensure!(
            !got.contains(&id.to_owned()),
            "changed is {got:?} (expected without {id}, which the batch removed)"
        );
    }
    for id in ["b", "d", "group1"] {
        ensure!(
            !got.contains(&id.to_owned()),
            "changed is {got:?} ({id} was not touched)"
        );
    }
    let mut sorted = got.clone();
    sorted.sort();
    sorted.dedup();
    ensure!(sorted.len() == got.len(), "changed repeats an id: {got:?}");
    let live = state(&mut s.agent, &s.doc)?;
    ensure!(
        answer["state"] == json!(live),
        "the batch answered state {} and the document's state is {live}",
        answer["state"]
    );
    Ok(())
}

fn if_state(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 if_state")?;
    let first = state(&mut s.agent, &s.doc)?;
    let r = s.agent.post(
        &format!("/api/documents/{}/ops", s.doc),
        &json!({"ops": [fx::op_label("p1", "a", "one")], "if_state": first}),
    );
    ensure!(
        r.status == 200,
        "a batch with the current if_state answered {} {}",
        r.status,
        short(&r)
    );
    let second = need(
        r.json_body()
            .and_then(|v| v["state"].as_str().map(str::to_owned)),
        "state in the batch's answer",
    )?;
    ensure!(second != first, "the state did not change with the batch");
    let r = s.agent.post(
        &format!("/api/documents/{}/ops", s.doc),
        &json!({"ops": [fx::op_label("p1", "a", "stale")], "if_state": first}),
    );
    expect_error(&r, 409, "conflict", "a batch with a stale if_state")?;
    ensure!(
        str_of(&element(&mut s.agent, &s.doc, "p1", "a")?, "label") == "one",
        "a batch with a stale if_state was applied"
    );
    let r = s.agent.post(
        &format!("/api/documents/{}/ops", s.doc),
        &json!({"ops": [fx::op_label("p1", "a", "two")], "if_state": second}),
    );
    ensure!(
        r.status == 200,
        "a batch with the state the last batch returned answered {}",
        r.status
    );
    let r = s.agent.post(
        &format!("/api/documents/{}/ops", s.doc),
        &json!({"ops": [fx::op_label("p1", "a", "bogus")], "if_state": "not-a-state"}),
    );
    expect_error(
        &r,
        409,
        "conflict",
        "a batch with an if_state that never was",
    )
}

/// One refusal: the operations sent (after one that applies), and the code.
fn refusal(code: &'static str, bad: Value) -> impl Fn(&Ctx) -> Check {
    move |ctx: &Ctx| {
        let mut s = scene(ctx, &format!("g4 {code}"))?;
        let before = outline(&mut s.agent, &s.doc, "p1")?;
        ops_refused(&mut s.agent, &s.doc, json!([bad.clone()]), 0, code)?;
        ops_refused(
            &mut s.agent,
            &s.doc,
            json!([
                fx::op_move("p1", "a", 1.0, 2.0),
                fx::op_label("p1", "b", "x"),
                bad.clone()
            ]),
            2,
            code,
        )?;
        ensure!(
            outline(&mut s.agent, &s.doc, "p1")? == before,
            "the refused batch changed the document"
        );
        Ok(())
    }
}

fn refusals() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "no_page",
            "an operation on a page that does not exist",
            fx::op_label("nope", "a", "x"),
        ),
        (
            "page_exists",
            "AddPage with a key in use",
            json!({"AddPage": {"key": "p2", "name": "Again", "index": 0}}),
        ),
        (
            "no_element",
            "an operation on an element that does not exist",
            fx::op_move("p1", "ghost", 0.0, 0.0),
        ),
        (
            "element_exists",
            "CreateElement with an id in use",
            fx::op_shape("p1", "a", "1", "dup", "", (0.0, 0.0, 10.0, 10.0)),
        ),
        (
            "wrong_kind",
            "SetWaypoints on a shape",
            json!({"SetWaypoints": {"page": "p1", "edge": "a", "points": []}}),
        ),
        (
            "cycle",
            "Reparent of a group under its own child",
            json!({"Reparent": {"page": "p1", "id": "group1", "parent": "d", "place": "Top", "keep_position": false}}),
        ),
        (
            "bad_parent",
            "a shape directly under the root",
            fx::op_shape("p1", "orphan", "0", "x", "", (0.0, 0.0, 10.0, 10.0)),
        ),
        (
            "not_a_sibling",
            "Reorder next to an element of another parent",
            json!({"Reorder": {"page": "p1", "id": "a", "place": {"Above": "d"}}}),
        ),
        (
            "bad_terminal",
            "an edge connected to itself",
            json!({"SetTerminal": {"page": "p1", "edge": "e1", "end": "Target", "terminal": "e1", "point": null}}),
        ),
        (
            "root",
            "DeleteElements of the root",
            json!({"DeleteElements": {"page": "p1", "ids": ["0"], "include_edges": false}}),
        ),
        (
            "is_layer",
            "DeleteElements of a layer",
            json!({"DeleteElements": {"page": "p1", "ids": ["1"], "include_edges": false}}),
        ),
        (
            "not_a_layer",
            "RemoveLayer of a shape",
            json!({"RemoveLayer": {"page": "p1", "id": "a"}}),
        ),
        (
            "last_layer",
            "RemoveLayer of the only layer",
            json!({"RemoveLayer": {"page": "p1", "id": "1"}}),
        ),
        (
            "invalid_value",
            "Resize to a negative size",
            json!({"Resize": {"page": "p1", "id": "a", "to": {"x": 0.0, "y": 0.0, "width": -5.0, "height": 10.0}}}),
        ),
        (
            "mixed_parents",
            "Group of elements with different parents",
            json!({"Group": {"page": "p1", "ids": ["a", "d"], "group_id": null, "style": "group"}}),
        ),
        (
            "nothing_to_group",
            "Group of nothing",
            json!({"Group": {"page": "p1", "ids": [], "group_id": null, "style": "group"}}),
        ),
        (
            "layout",
            "a tree layout of a graph that is not a forest",
            json!({"Layout": {"page": "p1", "ids": ["a", "b", "c"], "algorithm": "tree"}}),
        ),
    ]
}

fn last_page(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 last_page")?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([{"RemovePage": {"page": "p2"}}, {"RemovePage": {"page": "p1"}}]),
        1,
        "last_page",
    )?;
    let n = pages(&mut s.agent, &s.doc)?.len();
    ensure!(n == 2, "the refused batch removed a page: {n} left");
    Ok(())
}

fn layout_refusal(ctx: &Ctx) -> Check {
    // The tree refusal needs a cycle among the set's edges.
    let mut s = scene(ctx, "g4 layout code")?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_edge("p1", Some("x1"), "1", "b", "c"),
            fx::op_edge("p1", Some("x2"), "1", "c", "a")
        ]),
    )?;
    let bad = json!({"Layout": {"page": "p1", "ids": ["a", "b", "c"], "algorithm": "tree"}});
    ops_refused(&mut s.agent, &s.doc, json!([bad.clone()]), 0, "layout")?;
    ops_refused(
        &mut s.agent,
        &s.doc,
        json!([fx::op_move("p1", "a", 1.0, 2.0), bad]),
        1,
        "layout",
    )?;
    ensure!(
        bounds(&element(&mut s.agent, &s.doc, "p1", "a")?)?.near(40.0, 40.0, 120.0, 60.0),
        "the refused batch moved a"
    );
    Ok(())
}

fn raw(b: &mut Browser, doc: &str, body: &[u8]) -> Response {
    b.send(
        "POST",
        &format!("/api/documents/{doc}/ops"),
        &[],
        Body::Raw(body, "application/json"),
    )
}

fn malformed_one(r: &Response, what: &str) -> Check {
    expect_error(r, 400, "invalid", what)?;
    let v = need(r.json_body(), "a JSON error body")?;
    ensure!(
        v.get("op").is_none(),
        "{what}: the 400 carries `op` {} (expected none)",
        v["op"]
    );
    Ok(())
}

fn malformed(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 malformed")?;
    let before = state(&mut s.agent, &s.doc)?;
    let doc = s.doc.clone();
    malformed_one(
        &raw(&mut s.agent, &doc, b"{\"ops\": [ {\"Move\": "),
        "malformed JSON",
    )?;
    malformed_one(
        &raw(&mut s.agent, &doc, b"not json at all"),
        "a body that is not JSON",
    )?;
    let bodies = [
        (
            "an unknown operation",
            json!({"ops": [{"Explode": {"page": "p1", "id": "a"}}]}),
        ),
        (
            "an unknown operation after a good one",
            json!({"ops": [fx::op_move("p1", "a", 5.0, 5.0), {"Explode": {}}]}),
        ),
        (
            "an unknown field in an operation",
            json!({"ops": [{"Move": {"page": "p1", "id": "a", "to": {"x": 1.0, "y": 2.0}, "speed": 3}}]}),
        ),
        (
            "an unknown field in a Layout",
            json!({"ops": [{"Layout": {"page": "p1", "algorithm": "grid", "tidy": true}}]}),
        ),
        ("an empty ops", json!({"ops": []})),
        ("ops that is not an array", json!({"ops": {"Move": {}}})),
        ("a body without ops", json!({"if_state": "x"})),
        ("an operation that is a string", json!({"ops": ["Move"]})),
    ];
    for (what, body) in bodies {
        let r = s.agent.post(&format!("/api/documents/{doc}/ops"), &body);
        malformed_one(&r, what)?;
    }
    ensure!(
        state(&mut s.agent, &doc)? == before,
        "a malformed batch changed the document"
    );
    Ok(())
}

fn cap(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 cap")?;
    let many = |n: usize| -> Value {
        Value::Array(
            (0..n)
                .map(|i| fx::op_move("p1", "a", i as f64, 7.0))
                .collect(),
        )
    };
    let r = ops(&mut s.agent, &s.doc, many(501));
    malformed_one(&r, "a batch of 501 operations")?;
    ensure!(
        bounds(&element(&mut s.agent, &s.doc, "p1", "a")?)?.near(40.0, 40.0, 120.0, 60.0),
        "a batch of 501 operations was applied"
    );
    let answer = ops_ok(&mut s.agent, &s.doc, many(500))?;
    ensure!(
        changed(&answer) == ["a"],
        "changed after 500 moves of a is {:?}",
        changed(&answer)
    );
    ensure!(
        bounds(&element(&mut s.agent, &s.doc, "p1", "a")?)?.near(499.0, 7.0, 120.0, 60.0),
        "after 500 moves a is not where the last one put it"
    );
    Ok(())
}

fn limits(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 limits")?;
    let big = "x".repeat(1024 * 1024 + 1);
    let r = ops(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 9.0, 9.0),
            fx::op_shape(
                "p1",
                "huge",
                "1",
                &big,
                "whiteSpace=wrap;",
                (600.0, 40.0, 80.0, 40.0)
            ),
        ]),
    );
    expect_error(
        &r,
        413,
        "too_large",
        "a batch that leaves a label over 1 MiB",
    )?;
    let a = element(&mut s.agent, &s.doc, "p1", "a")?;
    ensure!(
        bounds(&a)?.near(40.0, 40.0, 120.0, 60.0),
        "the batch refused for a limit was applied in part: a moved"
    );
    ensure!(
        absent(&mut s.agent, &s.doc, "p1", "huge")?,
        "the label over 1 MiB was stored"
    );
    // A label of exactly 1 MiB is within the limit.
    let fits = "x".repeat(1024 * 1024);
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_shape(
            "p1",
            "fits",
            "1",
            &fits,
            "whiteSpace=wrap;",
            (600.0, 40.0, 80.0, 40.0)
        )]),
    )?;
    Ok(())
}

fn sealed_size(ctx: &Ctx) -> Check {
    // 08 "Limits": sealed text over 10 MB makes a document read-only; a
    // batch that would take it there is refused whole. Labels of 1,000,000
    // characters, one a batch: nine fit under either reading of "10 MB",
    // and the twelfth cannot.
    let mut s = scene(ctx, "g4 sealed size")?;
    let big = "y".repeat(1_000_000);
    let mut refused = None;
    for i in 0..12 {
        let id = format!("big{i}");
        let at = (40.0, 400.0 + 50.0 * f64::from(i), 80.0, 40.0);
        let r = ops(
            &mut s.agent,
            &s.doc,
            json!([fx::op_shape("p1", &id, "1", &big, "whiteSpace=wrap;", at)]),
        );
        if r.status != 200 {
            refused = Some((i, r));
            break;
        }
    }
    let (i, r) = need(
        refused,
        "a refused batch before the document holds 12,000,000 characters of labels",
    )?;
    ensure!(
        i >= 9,
        "the batch that brought the document to {} MB of labels was refused with {} (the limit is 10 MB)",
        i + 1,
        r.status
    );
    expect_error(
        &r,
        413,
        "too_large",
        "a batch that takes the sealed text over 10 MB",
    )?;
    ensure!(
        absent(&mut s.agent, &s.doc, "p1", &format!("big{i}"))?,
        "the refused batch's shape is in the document"
    );
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "still writable")]),
    )?;
    Ok(())
}

fn session_batch(ctx: &Ctx) -> Check {
    let mut s = scene(ctx, "g4 session")?;
    let mut owner = s.owner.b.clone();
    let answer = ops_ok(
        &mut owner,
        &s.doc,
        json!([fx::op_label("p1", "a", "by session")]),
    )?;
    ensure!(
        changed(&answer) == ["a"],
        "changed is {:?}",
        changed(&answer)
    );
    ensure!(
        str_of(&element(&mut s.agent, &s.doc, "p1", "a")?, "label") == "by session",
        "the token does not see the session's batch"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G4", area, name, cites, run);
    const OPS: &str = "09 Batch: 1 to 500 operations in the JSON form of 03";
    let mut out = vec![
        c("operations", "CreateElement: shapes and edges with their fields and place", OPS, create),
        c("operations", "Move, Resize, Rotate and SetOffset", OPS, geometry_ops),
        c("operations", "SetStyle (value, token, unset) and ReplaceStyle", OPS, style_ops),
        c("operations", "SetLabel and SpliceLabel", OPS, label_ops),
        c("operations", "Reparent, Group and Ungroup", OPS, structure_ops),
        c("operations", "Reorder: Top, Bottom, Above and Below", OPS, reorder),
        c("operations", "SetTerminal and SetWaypoints", OPS, edge_ops),
        c("operations", "SetFlag and SetProperty", OPS, flag_ops),
        c("operations", "DeleteElements with and without the attached edges", OPS, delete),
        c("operations", "AddLayer and RemoveLayer", OPS, layer_ops),
        c("operations", "AddPage, RemovePage, RenamePage, MovePage and SetPageSettings", OPS, page_ops),
        c("operations", "the page field takes @N", "09 Batch: The `page` field takes a page key or `@N`", page_by_number),
        c("atomic", "a refused operation leaves nothing of the batch applied", "09 Batch: either every operation applies, in order, or none does", atomic),
        c("ids", "ids created earlier in the batch are usable; free caller-chosen ids are kept; null generates", "09 Batch: An operation may use ids that an earlier operation of the same batch created", ids_in_batch),
        c("answer", "changed lists what the batch added or changed, without what it removed; state is the new state", "09 Batch: `changed` every element id the batch added or changed, without those it removed", changed_list),
        c("if_state", "if_state: the current state applies, any other is 409 conflict and nothing is applied", "09 Batch: when present and not the current `<state>`, nothing is applied and the answer is 409 `conflict`", if_state),
    ];
    for (code, what, bad) in refusals() {
        if code == "layout" {
            continue;
        }
        out.push(case(
            "G4",
            "refusals",
            format!("refusal {code}: {what}, with its op index"),
            "09 Batch: A refused operation is 422 `invalid` with the body",
            refusal(code, bad),
        ));
    }
    out.extend([
        c("refusals", "refusal last_page: RemovePage of the only page left, with its op index", "09 Batch: A refused operation is 422 `invalid` with the body", last_page),
        c("refusals", "refusal layout: a tree layout of a cycle, with its op index", "09 Batch: plus a layout that cannot run", layout_refusal),
        c("malformed", "malformed JSON, an unknown operation or field, an empty ops: 400 invalid without op", "09 Batch: Malformed JSON, an unknown operation or field, an empty or over-long `ops` is 400 `invalid` without `op`", malformed),
        c("malformed", "the cap: 500 operations apply, 501 are 400 invalid", "09 Batch: `ops`: 1 to 500 operations", cap),
        c("limits", "a batch that leaves a label over 1 MiB is refused whole as 413 too_large", "09 Batch: A batch whose result breaks a limit of 08 \"Limits\"; 08 V6", limits),
        c("limits", "a batch that would take the sealed text over 10 MB is refused whole as 413 too_large", "09 Batch: or makes the document read-only there is refused whole with that section's code; 08 Limits: Sealed `.drawio` text 10 MB", sealed_size),
        c("answer", "a session applies a batch as a token does", "09: Every route here is open to a session and to a token", session_batch),
    ]);
    out
}
