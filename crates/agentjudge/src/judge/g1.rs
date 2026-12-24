//! G1: pages and elements (09 "Pages" and the `<element>` form).

use serde_json::{json, Value};

use super::fixtures::{self as fx, BOX_STYLE, EDGE_STYLE};
use super::{
    bounds, box_of, case, elements, elements_body, ensure, expect_error, find, geometry, need, num,
    ops_ok, page_path, pages, short, str_of, style, Case, Check, Ctx,
};

const HTML_LABEL: &str = "<b>Bold</b> &amp; <i>it</i><br>next";

/// The document G1 reads. In the file, `b` (a child of `g1`) comes after the
/// edge `e1`, so paint order differs from file order.
fn document() -> Vec<u8> {
    let obj = "<object label=\"Obj\" owner=\"team-a\" id=\"o1\"><mxCell style=\"whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"420\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell></object>";
    let relative = "<mxCell id=\"r\" value=\"\" style=\"ellipse;\" vertex=\"1\" parent=\"b\"><mxGeometry x=\"1\" y=\"0.5\" width=\"20\" height=\"20\" relative=\"1\" as=\"geometry\"><mxPoint x=\"-10\" y=\"-10\" as=\"offset\"/></mxGeometry></mxCell>";
    fx::file(&[
        fx::page(
            "p1",
            "Overview",
            &[
                fx::layer("1", None, true),
                fx::shape(
                    "a",
                    "Receive order",
                    BOX_STYLE,
                    "1",
                    (40.0, 40.0, 120.0, 60.0),
                ),
                fx::shape("g1", "", "group", "1", (200.0, 40.0, 300.0, 200.0)),
                fx::edge("e1", "yes", EDGE_STYLE, "1", Some("a"), Some("b"), ""),
                fx::shape(
                    "b",
                    "Valid?",
                    "rhombus;whiteSpace=wrap;html=1;",
                    "g1",
                    (20.0, 20.0, 100.0, 80.0),
                ),
                relative.to_owned(),
                fx::edge(
                    "e2",
                    "",
                    EDGE_STYLE,
                    "1",
                    Some("b"),
                    None,
                    &fx::target_point(410.0, 300.0),
                ),
                fx::shape("h", HTML_LABEL, BOX_STYLE, "1", (40.0, 300.0, 120.0, 60.0)),
                fx::shape(
                    "h2",
                    "<div>one</div><div>two</div>",
                    BOX_STYLE,
                    "1",
                    (200.0, 300.0, 120.0, 60.0),
                ),
                fx::shape(
                    "h3",
                    "a&nbsp;b &#39;q&#39; &lt;x&gt;",
                    BOX_STYLE,
                    "1",
                    (360.0, 300.0, 120.0, 60.0),
                ),
                fx::shape("h4", "x\ny", BOX_STYLE, "1", (520.0, 300.0, 120.0, 60.0)),
                fx::shape(
                    "p",
                    "<b>raw</b> &amp;",
                    "whiteSpace=wrap;",
                    "1",
                    (680.0, 300.0, 120.0, 60.0),
                ),
                obj.to_owned(),
                fx::shape_with(
                    "hid",
                    "Hidden",
                    BOX_STYLE,
                    "1",
                    (200.0, 420.0, 120.0, 60.0),
                    " visible=\"0\"",
                ),
                fx::shape_with(
                    "unc",
                    "No links",
                    BOX_STYLE,
                    "1",
                    (360.0, 420.0, 120.0, 60.0),
                    " connectable=\"0\"",
                ),
                fx::shape_with(
                    "col",
                    "Folded",
                    "swimlane;startSize=30;",
                    "1",
                    (520.0, 420.0, 120.0, 60.0),
                    " collapsed=\"1\"",
                ),
                fx::layer("notes", Some("Notes"), false),
                fx::shape(
                    "n1",
                    "Note",
                    "shape=note;whiteSpace=wrap;html=1;",
                    "notes",
                    (680.0, 40.0, 120.0, 80.0),
                ),
            ]
            .concat(),
        ),
        fx::page(
            "p2",
            "Second",
            &[
                fx::layer("1", None, true),
                fx::shape("c", "C", BOX_STYLE, "1", (40.0, 40.0, 120.0, 60.0)),
            ]
            .concat(),
        ),
        fx::page("p3", "Empty", &fx::layer("1", None, true)),
    ])
}

const PAINT_ORDER: &[&str] = &[
    "0", "1", "a", "g1", "b", "r", "e1", "e2", "h", "h2", "h3", "h4", "p", "o1", "hid", "unc",
    "col", "notes", "n1",
];

fn ids(list: &[Value]) -> Vec<String> {
    list.iter().map(|e| str_of(e, "id").to_owned()).collect()
}

fn page_list(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 pages", &document())?;
    let list = pages(&mut s.agent, &s.doc)?;
    ensure!(
        list.len() == 3,
        "pages lists {} pages (expected 3)",
        list.len()
    );
    for (i, (key, name, count)) in [
        ("p1", "Overview", 16),
        ("p2", "Second", 1),
        ("p3", "Empty", 0),
    ]
    .iter()
    .enumerate()
    {
        let p = &list[i];
        ensure!(
            str_of(p, "key") == *key,
            "page {i} has key {} (expected {key})",
            p["key"]
        );
        ensure!(
            str_of(p, "name") == *name,
            "page {key} has name {}",
            p["name"]
        );
        ensure!(
            p.get("index").and_then(Value::as_u64) == Some(i as u64),
            "page {key} has index {} (expected {i}: index counts from 0)",
            p["index"]
        );
        ensure!(
            p.get("elements").and_then(Value::as_u64) == Some(*count),
            "page {key} counts {} elements (expected {count}: shapes and edges, not layers or the root)",
            p["elements"]
        );
    }
    let b = need(list[1].get("bounds").and_then(box_of), "bounds of page p2")?;
    ensure!(
        (b.x - 40.0).abs() <= 1.0
            && (b.y - 40.0).abs() <= 1.0
            && (b.w - 120.0).abs() <= 2.0
            && (b.h - 60.0).abs() <= 2.0,
        "bounds of page p2 are {b:?} (expected the box of its one shape, 40,40 120x60)"
    );
    ensure!(
        list[2].get("bounds") == Some(&Value::Null),
        "bounds of the empty page are {} (expected null)",
        list[2]["bounds"]
    );
    Ok(())
}

fn page_numbers(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 at-n", &document())?;
    for (n, key, name) in [
        ("@1", "p1", "Overview"),
        ("@2", "p2", "Second"),
        ("@3", "p3", "Empty"),
    ] {
        let by_n = elements_body(&mut s.agent, &s.doc, n)?;
        let by_key = elements_body(&mut s.agent, &s.doc, key)?;
        ensure!(
            by_n["page"]["key"] == json!(key) && by_n["page"]["name"] == json!(name),
            "elements of {n} is page {} (expected {key}: @N counts from 1)",
            by_n["page"]
        );
        ensure!(by_n == by_key, "elements of {n} and of {key} differ");
        let a = s.agent.get(&page_path(&s.doc, n, "outline"));
        let b = s.agent.get(&page_path(&s.doc, key, "outline"));
        ensure!(
            a.status == 200 && a.body == b.body,
            "the outline of {n} ({}) and of {key} ({}) differ",
            a.status,
            b.status
        );
    }
    for bad in ["@0", "@4", "nope"] {
        for what in ["outline", "elements", "image"] {
            let r = s.agent.get(&page_path(&s.doc, bad, what));
            expect_error(&r, 404, "not_found", &format!("{what} of page {bad}"))?;
        }
    }
    Ok(())
}

fn fields(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 fields", &document())?;
    let body = elements_body(&mut s.agent, &s.doc, "p1")?;
    let page = &body["page"];
    ensure!(
        str_of(page, "key") == "p1" && str_of(page, "name") == "Overview",
        "elements names its page {page}"
    );
    ensure!(
        page.get("settings").is_some_and(Value::is_object),
        "the page has no settings object"
    );
    let list = need(body["elements"].as_array().cloned(), "elements")?;
    let a = need(find(&list, "a").cloned(), "element a")?;
    for key in [
        "id",
        "kind",
        "parent",
        "label",
        "text",
        "style",
        "geometry",
        "bounds",
        "source",
        "target",
        "visible",
        "connectable",
        "collapsed",
        "properties",
    ] {
        ensure!(a.get(key).is_some(), "element a has no `{key}`");
    }
    ensure!(str_of(&a, "kind") == "shape", "a has kind {}", a["kind"]);
    ensure!(str_of(&a, "parent") == "1", "a has parent {}", a["parent"]);
    ensure!(
        str_of(&a, "label") == "Receive order",
        "a has label {}",
        a["label"]
    );
    ensure!(
        str_of(&a, "text") == "Receive order",
        "a has text {}",
        a["text"]
    );
    ensure!(
        style(&a) == ["rounded=1", "whiteSpace=wrap", "html=1"],
        "a has style {}",
        a["style"]
    );
    let g = &a["geometry"];
    for key in [
        "x",
        "y",
        "width",
        "height",
        "relative",
        "offset",
        "points",
        "source_point",
        "target_point",
    ] {
        ensure!(g.get(key).is_some(), "the geometry of a has no `{key}`");
    }
    ensure!(
        geometry(&a)?.near(40.0, 40.0, 120.0, 60.0),
        "a has geometry {g}"
    );
    ensure!(
        g["relative"] == json!(false),
        "a is relative: {}",
        g["relative"]
    );
    ensure!(g["offset"].is_null(), "a has an offset: {}", g["offset"]);
    ensure!(g["points"] == json!([]), "a has points: {}", g["points"]);
    ensure!(
        g["source_point"].is_null() && g["target_point"].is_null(),
        "a has end points"
    );
    ensure!(
        bounds(&a)?.near(40.0, 40.0, 120.0, 60.0),
        "a has bounds {}",
        a["bounds"]
    );
    ensure!(
        a["source"].is_null() && a["target"].is_null(),
        "a shape has a source or target: {} {}",
        a["source"],
        a["target"]
    );
    ensure!(
        a["visible"] == json!(true)
            && a["connectable"] == json!(true)
            && a["collapsed"] == json!(false),
        "a has flags {} {} {}",
        a["visible"],
        a["connectable"],
        a["collapsed"]
    );
    ensure!(
        a["properties"] == json!([]),
        "a has properties {}",
        a["properties"]
    );
    Ok(())
}

fn kinds(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 kinds", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(find(&list, id).cloned(), &format!("element {id}"));
    let root = get("0")?;
    ensure!(
        str_of(&root, "kind") == "root",
        "the root has kind {}",
        root["kind"]
    );
    ensure!(
        root["parent"].is_null(),
        "the root has parent {}",
        root["parent"]
    );
    ensure!(
        root["bounds"].is_null(),
        "the root has bounds {}",
        root["bounds"]
    );
    let layer = get("1")?;
    ensure!(
        str_of(&layer, "kind") == "layer",
        "layer 1 has kind {}",
        layer["kind"]
    );
    ensure!(
        str_of(&layer, "parent") == "0",
        "layer 1 has parent {}",
        layer["parent"]
    );
    ensure!(
        layer["bounds"].is_null(),
        "a layer has bounds {}",
        layer["bounds"]
    );
    let notes = get("notes")?;
    ensure!(
        str_of(&notes, "kind") == "layer" && str_of(&notes, "label") == "Notes",
        "the layer notes is {} {}",
        notes["kind"],
        notes["label"]
    );
    ensure!(
        notes["visible"] == json!(false),
        "the hidden layer is visible"
    );
    ensure!(str_of(&get("a")?, "kind") == "shape", "a is not a shape");
    ensure!(
        str_of(&get("g1")?, "kind") == "shape",
        "a group is not a shape"
    );
    ensure!(str_of(&get("e1")?, "kind") == "edge", "e1 is not an edge");
    Ok(())
}

fn stored_and_drawn(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 geometry", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(find(&list, id).cloned(), &format!("element {id}"));
    let g1 = get("g1")?;
    ensure!(
        geometry(&g1)?.near(200.0, 40.0, 300.0, 200.0)
            && bounds(&g1)?.near(200.0, 40.0, 300.0, 200.0),
        "the group has geometry {} and bounds {}",
        g1["geometry"],
        g1["bounds"]
    );
    let b = get("b")?;
    ensure!(str_of(&b, "parent") == "g1", "b has parent {}", b["parent"]);
    ensure!(
        geometry(&b)?.near(20.0, 20.0, 100.0, 80.0),
        "the geometry of b is {} (expected 20,20 100x80: as stored, relative to its parent)",
        b["geometry"]
    );
    ensure!(
        bounds(&b)?.near(220.0, 60.0, 100.0, 80.0),
        "the bounds of b are {} (expected 220,60 100x80: page coordinates)",
        b["bounds"]
    );
    let r = get("r")?;
    let g = &r["geometry"];
    ensure!(
        geometry(&r)?.near(1.0, 0.5, 20.0, 20.0) && g["relative"] == json!(true),
        "the relative child has geometry {g} (expected x 1, y 0.5, relative, as stored)"
    );
    ensure!(
        super::close(num(&g["offset"], "x"), -10.0) && super::close(num(&g["offset"], "y"), -10.0),
        "the relative child has offset {} (expected -10,-10)",
        g["offset"]
    );
    ensure!(
        bounds(&r)?.near(310.0, 90.0, 20.0, 20.0),
        "the bounds of the relative child are {} (expected 310,90 20x20: the parent's box, its width and height times x and y, plus the offset)",
        r["bounds"]
    );
    Ok(())
}

fn edges(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 edges", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(find(&list, id).cloned(), &format!("element {id}"));
    let e1 = get("e1")?;
    ensure!(
        str_of(&e1, "source") == "a" && str_of(&e1, "target") == "b",
        "e1 runs from {} to {}",
        e1["source"],
        e1["target"]
    );
    ensure!(
        str_of(&e1, "label") == "yes",
        "e1 has label {}",
        e1["label"]
    );
    ensure!(
        e1["geometry"]["relative"] == json!(true),
        "the geometry of e1 is not relative, as it is stored"
    );
    let b = bounds(&e1)?;
    // a ends at x 160 with its centre at y 70; b starts at x 220, centre y 100.
    ensure!(
        b.x >= 145.0 && b.right() <= 235.0 && b.y >= 55.0 && b.bottom() <= 115.0 && b.w >= 30.0,
        "the bounds of e1 are {b:?} (expected its drawn box, between a and b)"
    );
    let e2 = get("e2")?;
    ensure!(
        str_of(&e2, "source") == "b" && e2["target"].is_null(),
        "e2 runs from {} to {} (expected b to null: an unconnected end)",
        e2["source"],
        e2["target"]
    );
    let tp = &e2["geometry"]["target_point"];
    ensure!(
        super::close(num(tp, "x"), 410.0) && super::close(num(tp, "y"), 300.0),
        "e2 has target_point {tp} (expected 410,300)"
    );
    Ok(())
}

fn text(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 text", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(find(&list, id).cloned(), &format!("element {id}"));
    let h = get("h")?;
    ensure!(
        str_of(&h, "label") == HTML_LABEL,
        "the label of h is {} (expected as stored)",
        h["label"]
    );
    ensure!(
        str_of(&h, "text") == "Bold & it\nnext",
        "the text of h is {} (expected \"Bold & it\\nnext\": markup removed, entities decoded, <br> as a line break)",
        h["text"]
    );
    let h2 = get("h2")?;
    let t = str_of(&h2, "text");
    ensure!(
        t == "one\ntwo" || t == "one\ntwo\n",
        "the text of h2 is {} (expected \"one\\ntwo\": block ends as line breaks)",
        h2["text"]
    );
    let h3 = get("h3")?;
    ensure!(
        str_of(&h3, "text") == "a\u{a0}b 'q' <x>",
        "the text of h3 is {} (expected entities decoded)",
        h3["text"]
    );
    let h4 = get("h4")?;
    ensure!(
        str_of(&h4, "text") == "x\ny",
        "the text of h4 is {} (expected the line break kept)",
        h4["text"]
    );
    let p = get("p")?;
    ensure!(
        str_of(&p, "text") == "<b>raw</b> &amp;" && str_of(&p, "label") == "<b>raw</b> &amp;",
        "the text of p is {} (expected the label itself: its style has no html=1)",
        p["text"]
    );
    Ok(())
}

fn flags(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 flags", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let get = |id: &str| need(find(&list, id).cloned(), &format!("element {id}"));
    ensure!(get("hid")?["visible"] == json!(false), "hid is visible");
    ensure!(
        get("unc")?["connectable"] == json!(false),
        "unc is connectable"
    );
    ensure!(
        get("col")?["collapsed"] == json!(true),
        "col is not collapsed"
    );
    let o = get("o1")?;
    ensure!(str_of(&o, "label") == "Obj", "o1 has label {}", o["label"]);
    let props = need(o["properties"].as_array().cloned(), "properties of o1")?;
    ensure!(
        props.contains(&json!(["owner", "team-a"])),
        "the properties of o1 are {} (expected the pair [\"owner\",\"team-a\"])",
        o["properties"]
    );
    Ok(())
}

fn order(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 order", &document())?;
    let list = elements(&mut s.agent, &s.doc, "p1")?;
    let got = ids(&list);
    ensure!(
        got == PAINT_ORDER,
        "elements are listed {got:?} (expected {PAINT_ORDER:?}: back to front, parents before children)"
    );
    Ok(())
}

fn filter(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 ids", &document())?;
    let r = s
        .agent
        .get(&format!("{}?ids=b,a", page_path(&s.doc, "p1", "elements")));
    ensure!(
        r.status == 200,
        "elements?ids=b,a answered {} {}",
        r.status,
        short(&r)
    );
    let list = need(
        r.json_body()
            .and_then(|v| v["elements"].as_array().cloned()),
        "elements",
    )?;
    ensure!(
        ids(&list) == ["a", "b"],
        "elements?ids=b,a lists {:?} (expected a and b only, in paint order)",
        ids(&list)
    );
    ensure!(
        r.header("x-diagrove-state").is_some(),
        "no X-Diagrove-State with ids"
    );
    for bad in ["ghost", "a,ghost"] {
        let r = s.agent.get(&format!(
            "{}?ids={bad}",
            page_path(&s.doc, "p1", "elements")
        ));
        expect_error(&r, 404, "not_found", &format!("elements?ids={bad}"))?;
    }
    Ok(())
}

fn state_header(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g1 state", &document())?;
    let read =
        |b: &mut diagrove_authjudge::judge::Browser, what: &str| -> Result<String, super::Fail> {
            let r = b.get(&page_path(&s.doc, "p1", what));
            ensure!(r.status == 200, "GET {what} answered {}", r.status);
            need(
                r.header("x-diagrove-state").map(str::to_owned),
                &format!("X-Diagrove-State on {what}"),
            )
        };
    let e = read(&mut s.agent, "elements")?;
    let o = read(&mut s.agent, "outline")?;
    ensure!(!e.is_empty(), "X-Diagrove-State is empty");
    ensure!(
        e == o,
        "elements and outline give different states for one live state: {e} and {o}"
    );
    ensure!(
        read(&mut s.agent, "elements")? == e,
        "the state changed between two reads"
    );
    let mut owner = s.owner.b.clone();
    ensure!(
        read(&mut owner, "elements")? == e,
        "the owner's session and the token see different states"
    );
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_move("p1", "a", 60.0, 60.0)]),
    )?;
    let after = read(&mut s.agent, "elements")?;
    ensure!(
        after != e,
        "the state did not change when the document changed"
    );
    ensure!(
        answer["state"] == json!(after),
        "the batch answered state {} and the next read {after}",
        answer["state"]
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G1", area, name, cites, run);
    vec![
        c("pages", "pages lists key, name, index from 0, element count and bounds, in page order", "09 Pages: GET .../pages", page_list),
        c("pages", "@N names the Nth page counting from 1; an unknown page is 404", "09 Pages: `{page}` is a page key, or `@N`", page_numbers),
        c("elements", "an element has every field of the contract's form", "09 Pages: An `<element>` is", fields),
        c("elements", "kinds are root, layer, shape and edge; bounds are null for layers and the root", "09 Pages: `bounds` ... null for layers and the root", kinds),
        c("elements", "geometry is as stored, bounds are the box on the page (nested and relative children)", "09 Pages: `geometry` is as stored ...; `bounds` is the element's box in page coordinates", stored_and_drawn),
        c("elements", "edges carry source, target and free end points", "09 Pages: `source` and `target` are null ... for an unconnected end", edges),
        c("elements", "text is the label as plain text when the style has html=1", "09 Pages: `text` is `label` with markup removed and entities decoded", text),
        c("elements", "flags and properties are reported", "09 Pages: An `<element>` is", flags),
        c("elements", "elements are in paint order, parents before children", "09 Pages: in paint order (back to front, parents before children)", order),
        c("elements", "ids limits the list; an unknown id is 404", "09 Pages: with `ids`, only those (an unknown id is 404 `not_found`)", filter),
        c("state", "X-Diagrove-State is equal for an equal live state and changes with it", "09 Pages: `<state>` is an opaque string", state_header),
    ]
}
