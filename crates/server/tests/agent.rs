//! The agent API over HTTP (09 "Agent API contract (M4)"): pages, outline, elements,
//! image, export and the atomic batch on the live document, with its permissions,
//! refusals, limits, presence and attribution.

mod common;

use common::*;
use diagrove_replica::Replica;
use futures_util::{SinkExt, StreamExt};
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// The example of the contract's outline: a shape, a group with a child, two edges
/// and a hidden layer with a note.
const SAMPLE: &str = concat!(
    "<mxfile><diagram id=\"p1\" name=\"Overview\"><mxGraphModel><root>",
    "<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>",
    "<mxCell id=\"a\" value=\"&lt;b&gt;Receive&lt;/b&gt; order\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>",
    "<mxCell id=\"g1\" value=\"\" style=\"group\" vertex=\"1\" connectable=\"0\" parent=\"1\"><mxGeometry x=\"200\" y=\"40\" width=\"300\" height=\"200\" as=\"geometry\"/></mxCell>",
    "<mxCell id=\"b\" value=\"Valid?\" style=\"rhombus;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"g1\"><mxGeometry x=\"20\" y=\"20\" width=\"100\" height=\"80\" as=\"geometry\"/></mxCell>",
    "<mxCell id=\"e1\" value=\"yes\" style=\"endArrow=classic;html=1;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>",
    "<mxCell id=\"e2\" style=\"endArrow=classic;html=1;\" edge=\"1\" parent=\"1\" source=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"410\" y=\"300\" as=\"targetPoint\"/></mxGeometry></mxCell>",
    "<mxCell id=\"notes\" value=\"Notes\" parent=\"0\" visible=\"0\"/>",
    "<mxCell id=\"n1\" value=\"Check with&lt;br&gt;finance\" style=\"shape=note;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"notes\"><mxGeometry x=\"600\" y=\"40\" width=\"120\" height=\"80\" as=\"geometry\"/></mxCell>",
    "</root></mxGraphModel></diagram>",
    "<diagram id=\"p2\" name=\"Empty\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram>",
    "</mxfile>"
);

async fn make_token(s: &TestServer, b: &Browser, body: Value) -> (String, String) {
    let r = s
        .as_browser(b, Method::POST, "/api/tokens")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let v: Value = r.json().await.unwrap();
    (
        v["id"].as_str().unwrap().to_string(),
        v["token"].as_str().unwrap().to_string(),
    )
}

async fn edit_token(s: &TestServer, b: &Browser) -> (String, String) {
    make_token(s, b, json!({"name": "agent", "scope": "edit"})).await
}

fn shape(id: &str, label: &str, x: f64, y: f64) -> Value {
    json!({"CreateElement": {"page": "@1", "id": id, "parent": "1", "init": {
        "kind": "Shape", "label": label, "style": "rounded=1;whiteSpace=wrap;html=1;",
        "geometry": {"x": x, "y": y, "width": 120, "height": 60}}}})
}

fn edge(id: Option<&str>, source: &str, target: &str) -> Value {
    json!({"CreateElement": {"page": "@1", "id": id, "parent": "1", "init": {
        "kind": "Edge", "style": "endArrow=classic;html=1;",
        "geometry": {"relative": true}, "source": source, "target": target}}})
}

async fn ops(s: &TestServer, token: &str, doc: &str, body: Value) -> reqwest::Response {
    s.as_token(token, Method::POST, &format!("/api/documents/{doc}/ops"))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn ops_ok(s: &TestServer, token: &str, doc: &str, list: Value) -> Value {
    let r = ops(s, token, doc, json!({"ops": list})).await;
    let status = r.status();
    let v: Value = r.json().await.unwrap();
    assert_eq!(status, 200, "{v}");
    v
}

async fn refused(r: reqwest::Response, status: u16) -> Value {
    assert_eq!(r.status(), status);
    r.json().await.unwrap()
}

async fn get(s: &TestServer, token: &str, path: &str) -> reqwest::Response {
    s.as_token(token, Method::GET, path).send().await.unwrap()
}

fn state_of(r: &reqwest::Response) -> String {
    r.headers()["x-diagrove-state"].to_str().unwrap().to_owned()
}

async fn outline(s: &TestServer, token: &str, doc: &str, page: &str) -> (String, String) {
    let r = get(
        s,
        token,
        &format!("/api/documents/{doc}/pages/{page}/outline"),
    )
    .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "text/plain; charset=utf-8");
    let state = state_of(&r);
    (r.text().await.unwrap(), state)
}

async fn storage(s: &TestServer, doc: &str) -> Value {
    s.anon(Method::GET, &format!("/api/test/documents/{doc}/storage"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// Width and height of a PNG, from its header.
fn png_size(b: &[u8]) -> (u32, u32) {
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "a PNG");
    (
        u32::from_be_bytes(b[16..20].try_into().unwrap()),
        u32::from_be_bytes(b[20..24].try_into().unwrap()),
    )
}

#[tokio::test]
async fn pages_outline_and_elements() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", SAMPLE).await;
    let (_, read) = make_token(&s, &u, json!({"name": "r", "scope": "read"})).await;

    let r = get(&s, &read, &format!("/api/documents/{doc}/pages")).await;
    assert_eq!(r.status(), 200);
    let pages: Value = r.json().await.unwrap();
    assert_eq!(pages.as_array().unwrap().len(), 2);
    assert_eq!(pages[0]["key"], "p1");
    assert_eq!(pages[0]["name"], "Overview");
    assert_eq!(pages[0]["index"], 0);
    // The hidden note counts as an element but is not drawn.
    assert_eq!(pages[0]["elements"], 6);
    let b = &pages[0]["bounds"];
    // The box of everything drawn, strokes included.
    let near = |v: &Value, to: f64| (v.as_f64().unwrap() - to).abs() <= 1.0;
    assert!(near(&b["x"], 40.0) && near(&b["y"], 40.0), "{b}");
    assert!(b["width"].as_f64().unwrap() >= 460.0 && b["width"].as_f64().unwrap() < 500.0);
    assert_eq!(
        pages[1],
        json!({"key": "p2", "name": "Empty", "index": 1, "elements": 0, "bounds": null})
    );

    let (text, state) = outline(&s, &read, &doc, "p1").await;
    let (w, h) = (
        b["width"].as_f64().unwrap().round() as i64,
        b["height"].as_f64().unwrap().round() as i64,
    );
    let expected = format!(
        concat!(
            "outline 1 page p1 \"Overview\" {}x{}\n",
            "layer 1\n",
            "  shape a \"Receive order\" rect @40,40 120x60\n",
            "  shape g1 \"\" group @200,40 300x200\n",
            "    shape b \"Valid?\" rhombus @220,60 100x80\n",
            "  edge e1 a -> b \"yes\"\n",
            "  edge e2 b -> (410,300)\n",
            "layer notes \"Notes\" hidden\n",
            "  shape n1 \"Check with\\nfinance\" note @600,40 120x80\n",
        ),
        w, h
    );
    assert_eq!(text, expected);
    // `@N` names the same page; reading changes nothing.
    assert_eq!(outline(&s, &read, &doc, "@1").await, (text, state.clone()));
    assert_eq!(
        outline(&s, &read, &doc, "@2").await.0,
        "outline 1 page p2 \"Empty\" 0x0\nlayer 1\n"
    );
    for page in ["nope", "@0", "@3"] {
        let r = get(
            &s,
            &read,
            &format!("/api/documents/{doc}/pages/{page}/outline"),
        )
        .await;
        assert_eq!(refused(r, 404).await["error"], "not_found");
    }

    let r = get(
        &s,
        &read,
        &format!("/api/documents/{doc}/pages/p1/elements"),
    )
    .await;
    assert_eq!(r.status(), 200);
    assert_eq!(state_of(&r), state);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["page"]["key"], "p1");
    assert_eq!(v["page"]["name"], "Overview");
    assert!(v["page"]["settings"].is_object());
    let ids: Vec<&str> = v["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["0", "1", "a", "g1", "b", "e1", "e2", "notes", "n1"]);
    let by = |id: &str| {
        v["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(by("0")["kind"], "root");
    assert_eq!(by("0")["parent"], Value::Null);
    assert_eq!(by("0")["bounds"], Value::Null);
    assert_eq!(by("1")["kind"], "layer");
    assert_eq!(by("notes")["visible"], false);
    let a = by("a");
    assert_eq!(a["kind"], "shape");
    assert_eq!(a["parent"], "1");
    assert_eq!(a["label"], "<b>Receive</b> order");
    assert_eq!(a["text"], "Receive order");
    assert_eq!(a["style"], "rounded=1;whiteSpace=wrap;html=1;");
    assert_eq!(
        a["geometry"],
        json!({"x": 40.0, "y": 40.0, "width": 120.0, "height": 60.0, "relative": false,
               "offset": null, "points": [], "source_point": null, "target_point": null})
    );
    assert_eq!(
        a["bounds"],
        json!({"x": 40.0, "y": 40.0, "width": 120.0, "height": 60.0})
    );
    assert_eq!(a["source"], Value::Null);
    assert_eq!(
        (
            &a["visible"],
            &a["connectable"],
            &a["collapsed"],
            &a["properties"]
        ),
        (&json!(true), &json!(true), &json!(false), &json!([]))
    );
    // Geometry is as stored; bounds are in page coordinates.
    let b = by("b");
    assert_eq!(b["geometry"]["x"], 20.0);
    assert_eq!(
        b["bounds"],
        json!({"x": 220.0, "y": 60.0, "width": 100.0, "height": 80.0})
    );
    let e2 = by("e2");
    assert_eq!(e2["kind"], "edge");
    assert_eq!((&e2["source"], &e2["target"]), (&json!("b"), &Value::Null));
    assert_eq!(
        e2["geometry"]["target_point"],
        json!({"x": 410.0, "y": 300.0})
    );
    assert!(e2["bounds"].is_object());
    assert_eq!(by("n1")["text"], "Check with\nfinance");

    let r = get(
        &s,
        &read,
        &format!("/api/documents/{doc}/pages/p1/elements?ids=b,a"),
    )
    .await;
    let v: Value = r.json().await.unwrap();
    let ids: Vec<&str> = v["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a", "b"], "paint order, whatever the order asked");
    let r = get(
        &s,
        &read,
        &format!("/api/documents/{doc}/pages/p1/elements?ids=a,zz"),
    )
    .await;
    assert_eq!(refused(r, 404).await["error"], "not_found");

    // Nothing was sealed by reading.
    let st = storage(&s, &doc).await;
    assert_eq!(
        (st["version"].as_i64(), st["unsealed"].as_bool()),
        (Some(1), Some(false))
    );
}

#[tokio::test]
async fn image_and_export() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    // The title "Plan: Q1/Q2 é", percent-encoded in the header.
    let doc = s.create_doc(&u, "Plan: Q1/Q2 %C3%A9", SAMPLE).await;
    let (_, t) = make_token(&s, &u, json!({"name": "r", "scope": "read"})).await;
    let base = format!("/api/documents/{doc}/pages/p1/image");
    let pages: Value = get(&s, &t, &format!("/api/documents/{doc}/pages"))
        .await
        .json()
        .await
        .unwrap();
    let (bw, bh) = (
        pages[0]["bounds"]["width"].as_f64().unwrap(),
        pages[0]["bounds"]["height"].as_f64().unwrap(),
    );

    let r = get(&s, &t, &base).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "image/png");
    assert!(r.headers().contains_key("x-diagrove-state"));
    let whole = png_size(&r.bytes().await.unwrap());
    // The whole picture covers what is painted: at least the page's `bounds`, more
    // by strokes and labels outside the element boxes (09, "Settled at integration").
    assert!(
        whole.0 >= bw.ceil() as u32 && whole.1 >= bh.ceil() as u32,
        "{whole:?}"
    );
    let r = get(&s, &t, &format!("{base}?scale=2")).await;
    let double = png_size(&r.bytes().await.unwrap());
    assert!(
        double.0.abs_diff(whole.0 * 2) <= 1 && double.1.abs_diff(whole.1 * 2) <= 1,
        "{double:?} against {whole:?}"
    );
    let r = get(&s, &t, &format!("{base}?region=0,0,200,100&scale=0.5")).await;
    assert_eq!(png_size(&r.bytes().await.unwrap()), (100, 50));
    // The box of `a` and `b`: from 40,40 to 320,140.
    let r = get(&s, &t, &format!("{base}?ids=a,b")).await;
    assert_eq!(png_size(&r.bytes().await.unwrap()), (280, 100));
    let r = get(&s, &t, &format!("{base}?format=svg&ids=a")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "image/svg+xml");
    let svg = r.text().await.unwrap();
    assert!(
        svg.starts_with("<svg") && svg.contains("viewBox=\"40 40 120 60\""),
        "{svg:.200}"
    );

    // An empty page, an empty box and a hidden element: 1 by 1.
    for path in [
        format!("/api/documents/{doc}/pages/@2/image"),
        format!("{base}?region=10,10,0,50"),
    ] {
        let r = get(&s, &t, &path).await;
        assert_eq!(r.status(), 200);
        assert_eq!(png_size(&r.bytes().await.unwrap()), (1, 1), "{path}");
    }
    let r = get(
        &s,
        &t,
        &format!("/api/documents/{doc}/pages/@2/image?format=svg"),
    )
    .await;
    assert!(r.text().await.unwrap().contains("width=\"1\" height=\"1\""));

    for bad in [
        "ids=a&region=0,0,10,10",
        "scale=0.05",
        "scale=5",
        "scale=big",
        "format=jpeg",
        "region=0,0,10",
        "region=0,0,-1,5",
    ] {
        let r = get(&s, &t, &format!("{base}?{bad}")).await;
        assert_eq!(refused(r, 400).await["error"], "invalid", "{bad}");
    }
    let r = get(&s, &t, &format!("{base}?ids=zz")).await;
    assert_eq!(refused(r, 404).await["error"], "not_found");
    // 4001 by 4000 pixels is over 16,000,000.
    let r = get(&s, &t, &format!("{base}?region=0,0,4001,4000")).await;
    assert_eq!(refused(r, 413).await["error"], "too_large");
    let r = get(&s, &t, &format!("{base}?region=0,0,1000,1000&scale=4")).await;
    assert_eq!(r.status(), 200);

    // Export.
    let ex = format!("/api/documents/{doc}/export");
    let r = get(&s, &t, &format!("{ex}?format=drawio")).await;
    assert_eq!(r.status(), 200);
    let cd = r.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        cd.starts_with("attachment; filename=\"Plan_ Q1_Q2 _.drawio\""),
        "{cd}"
    );
    assert!(
        cd.contains("filename*=UTF-8''Plan%3A%20Q1%2FQ2%20%C3%A9%2Edrawio"),
        "{cd}"
    );
    let text = r.text().await.unwrap();
    let back = diagrove_compat_drawio::import(text.as_bytes())
        .unwrap()
        .document;
    assert_eq!(back.pages.len(), 2);
    assert!(back.pages[0].get("n1").is_some());
    let r = get(&s, &t, &format!("{ex}?format=drawio&page=@1")).await;
    assert_eq!(refused(r, 400).await["error"], "invalid");
    let r = get(&s, &t, &format!("{ex}?format=png")).await;
    assert_eq!(r.headers()["content-type"], "image/png");
    assert!(r.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .contains(".png"));
    assert_eq!(png_size(&r.bytes().await.unwrap()), whole);
    let r = get(&s, &t, &format!("{ex}?format=png&page=p2&scale=2")).await;
    assert_eq!(png_size(&r.bytes().await.unwrap()), (1, 1));
    let r = get(&s, &t, &format!("{ex}?format=svg&page=@1")).await;
    assert_eq!(r.headers()["content-type"], "image/svg+xml");
    assert!(r.text().await.unwrap().starts_with("<svg"));
    for bad in ["", "?format=pdf", "?format=png&scale=9"] {
        let r = get(&s, &t, &format!("{ex}{bad}")).await;
        assert_eq!(refused(r, 400).await["error"], "invalid", "{bad}");
    }
    let r = get(&s, &t, &format!("{ex}?format=svg&page=@9")).await;
    assert_eq!(refused(r, 404).await["error"], "not_found");
    assert_eq!(
        storage(&s, &doc).await["version"],
        1,
        "export does not seal"
    );
}

#[tokio::test]
async fn batch_applies_atomically() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", DOC).await;
    let (token_id, t) = edit_token(&s, &u).await;
    let (_, s0) = outline(&s, &t, &doc, "@1").await;

    let v = ops_ok(
        &s,
        &t,
        &doc,
        json!([
            shape("a", "A", 40.0, 40.0),
            shape("b", "B", 240.0, 40.0),
            edge(None, "a", "b"),
            {"Group": {"page": "p1", "ids": ["a", "b"], "group_id": null, "style": "group"}},
            {"AddLayer": {"page": "p1", "id": "top", "name": "Top"}},
            {"AddPage": {"key": null, "name": "Second", "index": 1}},
            {"AddPage": {"key": "p3", "name": "Third", "index": 2}},
            shape("gone", "x", 0.0, 0.0),
            {"DeleteElements": {"page": "p1", "ids": ["gone"], "include_edges": true}},
        ]),
    )
    .await;
    let s1 = v["state"].as_str().unwrap().to_owned();
    assert_ne!(s1, s0);
    let created = v["created"].as_array().unwrap();
    let made = |op: u64| {
        created
            .iter()
            .find(|c| c["op"] == op)
            .unwrap_or_else(|| panic!("operation {op} in {created:?}"))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(
        created
            .iter()
            .map(|c| c["op"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(
        (made(0), made(1), made(4), made(6)),
        ("a".into(), "b".into(), "top".into(), "p3".into())
    );
    let (edge_id, group_id, page2) = (made(2), made(3), made(5));
    let changed: Vec<&str> = v["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    for id in ["a", "b", edge_id.as_str(), group_id.as_str(), "top"] {
        assert!(changed.contains(&id), "{id} in {changed:?}");
    }
    assert!(
        !changed.contains(&"gone"),
        "a removed element is not listed"
    );

    let (text, state) = outline(&s, &t, &doc, "p1").await;
    assert_eq!(state, s1);
    assert!(
        text.contains(&format!("  shape {group_id} \"\" group @40,40 320x60\n")),
        "{text}"
    );
    assert!(
        text.contains("    shape a \"A\" rect @40,40 120x60\n"),
        "{text}"
    );
    assert!(text.contains(&format!("edge {edge_id} a -> b\n")), "{text}");
    assert!(text.contains("layer top \"Top\"\n"), "{text}");
    let pages: Value = get(&s, &t, &format!("/api/documents/{doc}/pages"))
        .await
        .json()
        .await
        .unwrap();
    let keys: Vec<&str> = pages
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["p1", page2.as_str(), "p3"]);

    // The batch is one accepted update, stored before the answer, and nothing sealed.
    let st = storage(&s, &doc).await;
    assert_eq!(
        (
            st["log_seq"].as_i64(),
            st["version"].as_i64(),
            st["unsealed"].as_bool()
        ),
        (Some(1), Some(1), Some(true))
    );

    // A refusal applies nothing: the first operations are not kept.
    let r = ops(
        &s,
        &t,
        &doc,
        json!({"ops": [
            shape("c", "C", 0.0, 200.0),
            {"Move": {"page": "p1", "id": "a", "to": {"x": 500, "y": 500}}},
            {"SetLabel": {"page": "p1", "id": "missing", "text": "x"}},
        ]}),
    )
    .await;
    let e = refused(r, 422).await;
    assert_eq!(
        (e["error"].as_str(), e["op"].as_u64(), e["code"].as_str()),
        (Some("invalid"), Some(2), Some("no_element"))
    );
    assert!(e["message"].is_string());
    assert_eq!(
        outline(&s, &t, &doc, "p1").await,
        (text.clone(), s1.clone())
    );
    assert_eq!(storage(&s, &doc).await["log_seq"], 1);

    // if_state.
    let r = ops(
        &s,
        &t,
        &doc,
        json!({"ops": [shape("c", "C", 0.0, 200.0)], "if_state": s0}),
    )
    .await;
    assert_eq!(refused(r, 409).await["error"], "conflict");
    assert_eq!(outline(&s, &t, &doc, "p1").await.1, s1);
    let r = ops(
        &s,
        &t,
        &doc,
        json!({"ops": [shape("c", "C", 0.0, 200.0)], "if_state": s1}),
    )
    .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["created"], json!([{"op": 0, "id": "c"}]));
    assert_eq!(v["changed"], json!(["c"]));
    assert_ne!(v["state"], s1);

    // The audit log has each applied batch, by the token, without its content.
    let rows: Vec<Value> = s
        .audit_actions()
        .await
        .into_iter()
        .filter(|r| r["action"] == "ops_applied")
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["actor_kind"], "token");
    assert_eq!(rows[0]["actor_id"], token_id);
    assert_eq!(rows[0]["target"], doc);
    let counts: Vec<u64> = rows
        .iter()
        .map(|r| r["detail"]["ops"].as_u64().unwrap())
        .collect();
    assert!(counts.contains(&9) && counts.contains(&1), "{counts:?}");

    // Sealing (an HTTP read) attributes the version to the token's user with the token.
    let r = s
        .as_browser(
            &u,
            Method::GET,
            &format!("/api/documents/{doc}/versions?limit=1"),
        )
        .send()
        .await
        .unwrap();
    let list: Value = r.json().await.unwrap();
    assert_eq!(list[0]["kind"], "auto");
    assert_eq!(
        list[0]["authors"],
        json!([{"user": {"id": u.id, "name": list[0]["authors"][0]["user"]["name"]}, "token": {"id": token_id, "name": "agent"}, "agent": true}])
    );
    // The sealed text is the live document.
    let text = s
        .as_browser(&u, Method::GET, &format!("/api/documents/{doc}"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let back = diagrove_compat_drawio::import(text.as_bytes())
        .unwrap()
        .document;
    assert_eq!(back.pages.len(), 3);
    assert!(back.pages[0].get("c").is_some() && back.pages[0].get("gone").is_none());
}

#[tokio::test]
async fn refusal_codes_and_malformed_batches() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SAVE".into(), "1000/60".into());
        e.insert("DIAGROVE_RATE_TOKEN".into(), "10000/60".into());
    })
    .await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", SAMPLE).await;
    let (_, t) = edit_token(&s, &u).await;
    let (_, before) = outline(&s, &t, &doc, "p1").await;
    let one = |op: Value| json!({"ops": [op]});
    let cases: Vec<(Value, &str)> = vec![
        (
            json!({"Move": {"page": "zz", "id": "a", "to": {"x": 0, "y": 0}}}),
            "no_page",
        ),
        (
            json!({"Move": {"page": "@7", "id": "a", "to": {"x": 0, "y": 0}}}),
            "no_page",
        ),
        (
            json!({"AddPage": {"key": "p2", "name": "x", "index": 0}}),
            "page_exists",
        ),
        (
            json!({"Move": {"page": "p1", "id": "zz", "to": {"x": 0, "y": 0}}}),
            "no_element",
        ),
        (shape("a", "dup", 0.0, 0.0), "element_exists"),
        (
            json!({"SetWaypoints": {"page": "p1", "edge": "a", "points": []}}),
            "wrong_kind",
        ),
        (
            json!({"Reparent": {"page": "p1", "id": "g1", "parent": "b", "keep_position": true}}),
            "cycle",
        ),
        (
            json!({"Reparent": {"page": "p1", "id": "a", "parent": "0", "keep_position": true}}),
            "bad_parent",
        ),
        (
            json!({"Reorder": {"page": "p1", "id": "a", "place": {"Above": "b"}}}),
            "not_a_sibling",
        ),
        (
            json!({"SetTerminal": {"page": "p1", "edge": "e1", "end": "Source", "terminal": "1", "point": null}}),
            "bad_terminal",
        ),
        (
            json!({"Reorder": {"page": "p1", "id": "0", "place": "Top"}}),
            "root",
        ),
        (
            json!({"DeleteElements": {"page": "p1", "ids": ["notes"], "include_edges": false}}),
            "is_layer",
        ),
        (
            json!({"RemoveLayer": {"page": "p1", "id": "a"}}),
            "not_a_layer",
        ),
        (
            json!({"RemoveLayer": {"page": "p2", "id": "1"}}),
            "last_layer",
        ),
        (
            json!({"Resize": {"page": "p1", "id": "a", "to": {"x": 0, "y": 0, "width": -5, "height": 5}}}),
            "invalid_value",
        ),
        (
            json!({"Group": {"page": "p1", "ids": ["a", "b"], "group_id": null, "style": "group"}}),
            "mixed_parents",
        ),
        (
            json!({"Group": {"page": "p1", "ids": [], "group_id": null, "style": "group"}}),
            "nothing_to_group",
        ),
        // A layout that cannot run as asked: the spacing is out of range.
        (
            json!({"Layout": {"page": "p1", "ids": null, "algorithm": "grid", "spacing": {"node": 2000, "rank": 60}}}),
            "invalid_value",
        ),
        (
            json!({"Layout": {"page": "@9", "ids": null, "algorithm": "grid"}}),
            "no_page",
        ),
    ];
    for (op, code) in cases {
        let r = ops(
            &s,
            &t,
            &doc,
            json!({"ops": [shape("fresh", "f", 0.0, 0.0), op.clone()]}),
        )
        .await;
        let status = r.status();
        let e: Value = r.json().await.unwrap();
        assert_eq!(status, 422, "{op}: {e}");
        assert_eq!(
            (e["error"].as_str(), e["op"].as_u64(), e["code"].as_str()),
            (Some("invalid"), Some(1), Some(code)),
            "{op}: {e}"
        );
    }
    // The last page: remove one of two, then the other.
    let r = ops(
        &s,
        &t,
        &doc,
        json!({"ops": [{"RemovePage": {"page": "p2"}}, {"RemovePage": {"page": "@1"}}]}),
    )
    .await;
    let e = refused(r, 422).await;
    assert_eq!(
        (e["op"].as_u64(), e["code"].as_str()),
        (Some(1), Some("last_page"))
    );

    // Malformed: 400 `invalid` without `op`.
    let many: Vec<Value> = (0..501)
        .map(|i| shape(&format!("s{i}"), "x", 0.0, 0.0))
        .collect();
    let bodies = vec![
        json!({"ops": []}),
        json!({"ops": many}),
        json!({}),
        json!({"ops": "x"}),
        json!([]),
        one(json!({"Fly": {"page": "p1"}})),
        one(json!({"Move": {"page": "p1", "id": "a", "to": {"x": 0, "y": 0}, "extra": 1}})),
        one(json!({"Move": {"page": "p1", "id": "a"}})),
        one(json!({"Layout": {"page": "p1", "algorithm": "spiral"}})),
        one(json!({"Layout": {"page": "p1", "algorithm": "grid", "depth": 2}})),
        json!({"ops": [shape("z", "z", 0.0, 0.0)], "if_state": 5}),
        json!({"ops": [shape("z", "z", 0.0, 0.0)], "dry_run": true}),
    ];
    for body in bodies {
        let r = ops(&s, &t, &doc, body.clone()).await;
        let status = r.status();
        let e: Value = r.json().await.unwrap();
        assert_eq!(status, 400, "{body:.80}: {e}");
        assert_eq!(e["error"], "invalid");
        assert!(e.get("op").is_none(), "{e}");
    }
    let r = s
        .as_token(&t, Method::POST, &format!("/api/documents/{doc}/ops"))
        .header("content-type", "application/json")
        .body("{\"ops\": [")
        .send()
        .await
        .unwrap();
    assert_eq!(refused(r, 400).await["error"], "invalid");

    // A label over 1 MiB, or a style over 64 KiB, breaks a limit of 08 "Limits".
    let r = ops(
        &s,
        &t,
        &doc,
        one(json!({"SetLabel": {"page": "p1", "id": "a", "text": "x".repeat((1 << 20) + 1)}})),
    )
    .await;
    assert_eq!(refused(r, 413).await["error"], "too_large");
    let r = ops(&s, &t, &doc, one(json!({"ReplaceStyle": {"page": "p1", "id": "a", "style": format!("fillColor={};", "f".repeat(70_000))}}))).await;
    assert_eq!(refused(r, 413).await["error"], "too_large");

    assert_eq!(
        outline(&s, &t, &doc, "p1").await.1,
        before,
        "nothing was applied"
    );
    assert_eq!(storage(&s, &doc).await["log_seq"], 0);

    // A long label replaces a long label without a long wait, and reads back whole.
    let long = format!("start {} end", "y".repeat(600_000));
    ops_ok(
        &s,
        &t,
        &doc,
        json!([{"SetLabel": {"page": "p1", "id": "a", "text": long}}]),
    )
    .await;
    let other = format!("start {} end", "z".repeat(500_000));
    ops_ok(
        &s,
        &t,
        &doc,
        json!([{"SetLabel": {"page": "p1", "id": "a", "text": other}}]),
    )
    .await;
    let r = get(
        &s,
        &t,
        &format!("/api/documents/{doc}/pages/p1/elements?ids=a"),
    )
    .await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["elements"][0]["label"].as_str().unwrap(), other);

    // 500 operations is the most a batch may hold.
    let most: Vec<Value> = (0..500)
        .map(|i| shape(&format!("s{i}"), "x", 0.0, 0.0))
        .collect();
    let v = ops_ok(&s, &t, &doc, json!(most)).await;
    assert_eq!(v["created"].as_array().unwrap().len(), 500);
}

/// A real layout through the batch.
#[tokio::test]
async fn layout_arranges_shapes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", DOC).await;
    let (_, t) = edit_token(&s, &u).await;
    let v = ops_ok(
        &s,
        &t,
        &doc,
        json!([
            shape("a", "A", 0.0, 0.0),
            shape("b", "B", 0.0, 0.0),
            shape("c", "C", 0.0, 0.0),
            edge(Some("ab"), "a", "b"),
            edge(Some("ac"), "a", "c"),
            {"Layout": {"page": "@1", "ids": null, "algorithm": "layered", "direction": "down"}},
        ]),
    )
    .await;
    assert_eq!(
        v["created"].as_array().unwrap().len(),
        5,
        "a layout creates nothing"
    );
    let r = get(
        &s,
        &t,
        &format!("/api/documents/{doc}/pages/@1/elements?ids=a,b,c"),
    )
    .await;
    let e: Value = r.json().await.unwrap();
    let y = |i: usize| e["elements"][i]["bounds"]["y"].as_f64().unwrap();
    let x = |i: usize| e["elements"][i]["bounds"]["x"].as_f64().unwrap();
    assert!(
        y(1) >= y(0) + 60.0 + 60.0 && y(2) >= y(0) + 60.0 + 60.0,
        "ranks are 60 apart"
    );
    assert!(
        (x(1) - x(2)).abs() >= 120.0 + 40.0,
        "shapes in a rank are 40 apart"
    );
}

#[tokio::test]
async fn permissions() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let viewer = s.user("viewer").await;
    let commenter = s.user("commenter").await;
    let editor = s.user("editor").await;
    let stranger = s.user("stranger").await;
    let doc = s.create_doc(&owner, "D", SAMPLE).await;
    let other = s.create_doc(&owner, "Other", DOC).await;
    s.grant(&owner, &doc, &viewer.email, "viewer").await;
    s.grant(&owner, &doc, &commenter.email, "commenter").await;
    s.grant(&owner, &doc, &editor.email, "editor").await;
    let (_, read) = make_token(&s, &owner, json!({"name": "r", "scope": "read"})).await;
    let (_, narrow) = make_token(
        &s,
        &owner,
        json!({"name": "n", "scope": "edit", "documents": [other]}),
    )
    .await;
    let (_, viewer_edit) = edit_token(&s, &viewer).await;
    let (_, editor_edit) = edit_token(&s, &editor).await;
    let body = json!({"ops": [shape("x", "X", 0.0, 0.0)]});
    let ops_path = format!("/api/documents/{doc}/ops");
    let reads = [
        format!("/api/documents/{doc}/pages"),
        format!("/api/documents/{doc}/pages/@1/outline"),
        format!("/api/documents/{doc}/pages/@1/elements"),
        format!("/api/documents/{doc}/pages/@1/image"),
        format!("/api/documents/{doc}/export?format=drawio"),
    ];

    // Reads: viewer and up, by session or any token covering the document.
    for path in &reads {
        for b in [&owner, &viewer, &commenter, &editor] {
            let r = s.as_browser(b, Method::GET, path).send().await.unwrap();
            assert_eq!(r.status(), 200, "{path}");
        }
        for t in [&read, &viewer_edit, &editor_edit] {
            assert_eq!(get(&s, t, path).await.status(), 200, "{path}");
        }
        // Not found and not allowed answer the same.
        let r = s
            .as_browser(&stranger, Method::GET, path)
            .send()
            .await
            .unwrap();
        assert_eq!(refused(r, 404).await["error"], "not_found", "{path}");
        assert_eq!(get(&s, &narrow, path).await.status(), 404, "{path}");
        assert_eq!(
            s.anon(Method::GET, path).send().await.unwrap().status(),
            401,
            "{path}"
        );
        assert_eq!(get(&s, "dgv_unknown", path).await.status(), 401, "{path}");
    }

    // Writes: editor and up, by session or an edit token.
    for b in [&viewer, &commenter] {
        let r = s
            .as_browser(b, Method::POST, &ops_path)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(refused(r, 403).await["error"], "forbidden");
    }
    for t in [&read, &viewer_edit] {
        assert_eq!(
            refused(ops(&s, t, &doc, body.clone()).await, 403).await["error"],
            "forbidden"
        );
    }
    assert_eq!(ops(&s, &narrow, &doc, body.clone()).await.status(), 404);
    let r = s
        .as_browser(&stranger, Method::POST, &ops_path)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
    assert_eq!(
        s.anon(Method::POST, &ops_path)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    // A session needs the CSRF header.
    let r = s
        .http
        .post(s.url(&ops_path))
        .header("cookie", &editor.cookie)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(refused(r, 403).await["error"], "csrf");
    assert_eq!(
        storage(&s, &doc).await["log_seq"],
        0,
        "no refused batch wrote"
    );

    let r = s
        .as_browser(&editor, Method::POST, &ops_path)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v = ops_ok(&s, &editor_edit, &doc, json!([shape("y", "Y", 0.0, 100.0)])).await;
    assert_eq!(v["changed"], json!(["y"]));
    // A session's batch is audited as the user's.
    let rows: Vec<Value> = s
        .audit_actions()
        .await
        .into_iter()
        .filter(|r| r["action"] == "ops_applied")
        .collect();
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|r| r["actor_kind"] == "user" && r["actor_id"] == editor.id));
}

#[tokio::test]
async fn limits() {
    let db = require_db!();
    // Each batch counts as one save.
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SAVE".into(), "2/60".into());
    })
    .await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", DOC).await;
    let (_, t) = edit_token(&s, &u).await;
    for i in 0..2 {
        ops_ok(
            &s,
            &t,
            &doc,
            json!([shape(&format!("s{i}"), "x", 0.0, 0.0)]),
        )
        .await;
    }
    let r = ops(&s, &t, &doc, json!({"ops": [shape("s9", "x", 0.0, 0.0)]})).await;
    assert_eq!(r.status(), 429);
    assert!(r.headers().contains_key("retry-after"));
    // A second token of the same user shares the user's bucket.
    let (_, t2) = edit_token(&s, &u).await;
    assert_eq!(
        ops(&s, &t2, &doc, json!({"ops": [shape("s8", "x", 0.0, 0.0)]}))
            .await
            .status(),
        429
    );

    // A document that is read-only for its owner's quota refuses every batch; a batch
    // whose result would make it so is refused with the quota's code.
    let big = SAMPLE.len() * 3 / 2;
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_BYTES".into(), big.to_string());
    })
    .await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", SAMPLE).await;
    let (_, t) = edit_token(&s, &u).await;
    let r = ops(&s, &t, &doc, json!({"ops": [shape("x", "X", 0.0, 0.0)]})).await;
    assert_eq!(refused(r, 413).await["error"], "quota_exceeded");
    assert_eq!(storage(&s, &doc).await["log_seq"], 0);
}

/// A document that is read-only for everyone (08 "Limits": its owner over the byte
/// quota) refuses every batch with 403 `forbidden`.
#[tokio::test]
async fn read_only_document_refuses_batches() {
    let db = require_db!();
    let quota = SAMPLE.len() * 3 / 2;
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_BYTES".into(), quota.to_string());
    })
    .await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", SAMPLE).await;
    let (_, t) = edit_token(&s, &u).await;
    // A live edit over a socket, then a seal: the second stored version puts the
    // owner over the quota.
    let mut live = Live::join(&s, &doc, &u).await;
    live.replica
        .apply(diagrove_replica::Op::SetLabel {
            page: "p1".into(),
            id: "a".into(),
            text: "Mine".into(),
        })
        .unwrap();
    for u in live.replica.take_updates() {
        let mut f = vec![0x01, 0, 0, 0, 1];
        f.extend_from_slice(&u);
        live.ws.send(Message::Binary(f.into())).await.unwrap();
    }
    let (json, _) = live.drain(Duration::from_millis(400)).await;
    assert_eq!(json[0]["type"], "ack", "{json:?}");
    assert_eq!(
        get(&s, &t, &format!("/api/documents/{doc}")).await.status(),
        200
    );
    let (json, _) = live.drain(Duration::from_millis(400)).await;
    assert_eq!(json[0]["readonly_reason"], "quota_exceeded", "{json:?}");

    let (_, before) = outline(&s, &t, &doc, "p1").await;
    let r = ops(
        &s,
        &t,
        &doc,
        json!({"ops": [{"SetLabel": {"page": "p1", "id": "a", "text": "B"}}]}),
    )
    .await;
    assert_eq!(refused(r, 403).await["error"], "forbidden");
    let r = s
        .as_browser(&u, Method::POST, &format!("/api/documents/{doc}/ops"))
        .json(&json!({"ops": [{"DeleteElements": {"page": "p1", "ids": ["a"], "include_edges": true}}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused(r, 403).await["error"], "forbidden");
    // Reading still works, and nothing changed.
    assert_eq!(outline(&s, &t, &doc, "p1").await.1, before);
}

/// A document with no socket open is loaded, changed and left to seal as any live
/// edit does: 10 minutes after the first unsealed update.
#[tokio::test]
async fn a_batch_without_sockets_seals_at_the_checkpoint() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", DOC).await;
    let (token_id, t) = edit_token(&s, &u).await;
    ops_ok(&s, &t, &doc, json!([shape("a", "A", 0.0, 0.0)])).await;
    s.advance(300).await;
    ops_ok(&s, &t, &doc, json!([shape("b", "B", 0.0, 100.0)])).await;
    let st = storage(&s, &doc).await;
    assert_eq!(
        (st["version"].as_i64(), st["unsealed"].as_bool()),
        (Some(1), Some(true))
    );
    s.advance(301).await;
    let st = storage(&s, &doc).await;
    assert_eq!(
        (st["version"].as_i64(), st["unsealed"].as_bool()),
        (Some(2), Some(false))
    );
    let kind: (String, Value) = sqlx::query_as(
        "SELECT kind, authors FROM document_versions WHERE document_id = $1 AND version = 2",
    )
    .bind(&doc)
    .fetch_one(s.state.store.pool())
    .await
    .unwrap();
    assert_eq!(kind.0, "auto");
    assert_eq!(kind.1[0]["token"], token_id);
    // The state survives the task stopping: it is read back from storage.
    let (_, before) = outline(&s, &t, &doc, "@1").await;
    s.advance(700).await;
    let (text, after) = outline(&s, &t, &doc, "@1").await;
    assert_eq!(after, before);
    assert!(
        text.contains("shape a \"A\"") && text.contains("shape b \"B\""),
        "{text}"
    );
}

// A socket on the document.

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Live {
    ws: Ws,
    replica: Replica,
    welcome: Value,
}

impl Live {
    async fn join(s: &TestServer, doc: &str, b: &Browser) -> Live {
        let url = format!(
            "{}/api/documents/{doc}/sync",
            s.base.replacen("http", "ws", 1)
        );
        let mut req = url.into_client_request().unwrap();
        let h = req.headers_mut();
        h.insert(
            "sec-websocket-protocol",
            HeaderValue::from_static("diagrove-sync.1"),
        );
        h.insert("cookie", HeaderValue::from_str(&b.cookie).unwrap());
        h.insert("origin", HeaderValue::from_str(&s.public).unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let hello =
            json!({"type": "hello", "protocol": 1, "vv": null, "peer": null, "client": "test"});
        ws.send(Message::Text(hello.to_string().into()))
            .await
            .unwrap();
        let welcome = match ws.next().await.unwrap().unwrap() {
            Message::Text(t) => serde_json::from_str::<Value>(&t).unwrap(),
            m => panic!("expected welcome, got {m:?}"),
        };
        assert_eq!(welcome["type"], "welcome");
        let sync = match ws.next().await.unwrap().unwrap() {
            Message::Binary(b) => b.to_vec(),
            m => panic!("expected the sync frame, got {m:?}"),
        };
        let peer: u64 = welcome["peer"].as_str().unwrap().parse().unwrap();
        let replica = Replica::load(&sync[1..], peer).unwrap();
        Live {
            ws,
            replica,
            welcome,
        }
    }

    /// The next frame within `wait`: JSON or an update's (log_seq, bytes).
    async fn next(&mut self, wait: Duration) -> Option<Result<Value, (u64, Vec<u8>)>> {
        loop {
            match tokio::time::timeout(wait, self.ws.next()).await.ok()?? {
                Ok(Message::Text(t)) => return Some(Ok(serde_json::from_str(&t).unwrap())),
                Ok(Message::Binary(b)) => {
                    assert_eq!(b[0], 0x01);
                    let seq = u64::from_be_bytes(b[1..9].try_into().unwrap());
                    return Some(Err((seq, b[9..].to_vec())));
                }
                Ok(_) => continue,
                Err(e) => panic!("socket error: {e}"),
            }
        }
    }

    /// Everything that arrives within `wait` of the last frame.
    async fn drain(&mut self, wait: Duration) -> (Vec<Value>, Vec<(u64, Vec<u8>)>) {
        let (mut json, mut updates) = (Vec::new(), Vec::new());
        while let Some(f) = self.next(wait).await {
            match f {
                Ok(v) => json.push(v),
                Err(u) => updates.push(u),
            }
        }
        (json, updates)
    }
}

#[tokio::test]
async fn sockets_see_a_batch_as_one_update_and_the_agent_in_presence() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let doc = s.create_doc(&u, "D", DOC).await;
    let (token_id, t) = edit_token(&s, &u).await;
    let mut live = Live::join(&s, &doc, &u).await;
    assert_eq!(live.welcome["participants"], json!([]));

    let v = ops_ok(
        &s,
        &t,
        &doc,
        json!([
            shape("a", "A", 40.0, 40.0),
            shape("b", "B", 240.0, 40.0),
            edge(Some("e"), "a", "b")
        ]),
    )
    .await;
    let (json, updates) = live.drain(Duration::from_millis(400)).await;
    // One update frame for the whole batch, at the next place in the log.
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].0, 1);
    live.replica.import(&updates[0].1).unwrap();
    let page = live.replica.page("p1").unwrap();
    assert!(page.get("a").is_some() && page.get("b").is_some());
    assert_eq!(page.get("e").unwrap().source.as_deref(), Some("a"));
    // The agent joined with its selection.
    assert_eq!(json.len(), 1, "{json:?}");
    assert_eq!(json[0]["type"], "join");
    let p = &json[0]["participant"];
    assert_eq!(p["kind"], "agent");
    assert_eq!(p["user"]["id"], u.id);
    assert_eq!(p["token"], json!({"id": token_id, "name": "agent"}));
    assert_eq!(p["role"], "owner");
    assert!(p["colour"].as_str().unwrap().starts_with('#'));
    let session = p["session"].as_str().unwrap().to_owned();
    assert_eq!(
        p["presence"],
        json!({"selection": {"page": "p1", "ids": v["changed"]}})
    );

    // A second batch: presence only, with the new selection; no second join.
    s.advance(20).await;
    ops_ok(
        &s,
        &t,
        &doc,
        json!([{"Move": {"page": "p1", "id": "b", "to": {"x": 300, "y": 90}}}]),
    )
    .await;
    let (json, updates) = live.drain(Duration::from_millis(400)).await;
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].0, 2);
    assert_eq!(
        json,
        [
            json!({"type": "presence", "session": session, "presence": {"selection": {"page": "p1", "ids": ["b"]}}})
        ]
    );
    // A socket that joins now sees the agent listed.
    let other = Live::join(&s, &doc, &u).await;
    let listed = other.welcome["participants"].as_array().unwrap();
    assert!(listed
        .iter()
        .any(|p| p["session"] == session && p["kind"] == "agent"));
    let _ = live.drain(Duration::from_millis(200)).await;

    // 30 s after the last batch, not the first, the agent leaves.
    s.advance(20).await;
    let (json, _) = live.drain(Duration::from_millis(300)).await;
    assert_eq!(
        json,
        Vec::<Value>::new(),
        "40 s after the first batch, 20 s after the last"
    );
    s.advance(11).await;
    let (json, _) = live.drain(Duration::from_millis(300)).await;
    assert_eq!(json, [json!({"type": "leave", "session": session})]);

    // A session that uses the route is not listed.
    let r = s
        .as_browser(&u, Method::POST, &format!("/api/documents/{doc}/ops"))
        .json(&json!({"ops": [shape("c", "C", 0.0, 200.0)]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let (json, updates) = live.drain(Duration::from_millis(400)).await;
    assert_eq!(updates.len(), 1);
    assert_eq!(json, Vec::<Value>::new());

    // A socket's own edit changes the state the agent reads.
    let (_, before) = outline(&s, &t, &doc, "@1").await;
    live.replica.import(&updates[0].1).unwrap();
    live.replica
        .apply(diagrove_replica::Op::SetLabel {
            page: "p1".into(),
            id: "a".into(),
            text: "Mine".into(),
        })
        .unwrap();
    for u in live.replica.take_updates() {
        let mut f = vec![0x01, 0, 0, 0, 1];
        f.extend_from_slice(&u);
        live.ws.send(Message::Binary(f.into())).await.unwrap();
    }
    let (json, _) = live.drain(Duration::from_millis(400)).await;
    assert_eq!(json[0]["type"], "ack", "{json:?}");
    let (text, after) = outline(&s, &t, &doc, "@1").await;
    assert_ne!(after, before);
    assert!(text.contains("shape a \"Mine\""), "{text}");
    // A stale if_state is refused: the person's edit is not written over blindly.
    let r = ops(&s, &t, &doc, json!({"ops": [{"SetLabel": {"page": "p1", "id": "a", "text": "Agent"}}], "if_state": before})).await;
    assert_eq!(r.status(), 409);
}
