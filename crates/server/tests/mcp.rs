//! The MCP endpoint (09 "MCP"): streamable HTTP, revision 2025-06-18, stateless,
//! bearer token only, eight tools over the routes of the agent API.

mod common;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};

const SAMPLE: &str = concat!(
    "<mxfile><diagram id=\"p1\" name=\"Overview\"><mxGraphModel><root>",
    "<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>",
    "<mxCell id=\"a\" value=\"Start\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>",
    "</root></mxGraphModel></diagram></mxfile>"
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

async fn rpc_raw(s: &TestServer, token: &str, body: Value) -> reqwest::Response {
    s.as_token(token, Method::POST, "/mcp")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18")
        .json(&body)
        .send()
        .await
        .unwrap()
}

/// A request's `result`.
async fn rpc(s: &TestServer, token: &str, method: &str, params: Value) -> Value {
    let r = rpc_raw(
        s,
        token,
        json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}),
    )
    .await;
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("application/json"));
    assert!(
        r.headers().get("mcp-session-id").is_none(),
        "stateless: no session id"
    );
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["jsonrpc"], "2.0");
    assert_eq!(v["id"], 7);
    assert!(v.get("error").is_none(), "{v}");
    v["result"].clone()
}

async fn tool(s: &TestServer, token: &str, name: &str, arguments: Value) -> Value {
    rpc(
        s,
        token,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
    .await
}

/// The text of a successful tool call.
async fn tool_text(s: &TestServer, token: &str, name: &str, arguments: Value) -> String {
    let r = tool(s, token, name, arguments).await;
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["content"].as_array().unwrap().len(), 1);
    assert_eq!(r["content"][0]["type"], "text");
    r["content"][0]["text"].as_str().unwrap().to_owned()
}

async fn tool_json(s: &TestServer, token: &str, name: &str, arguments: Value) -> Value {
    serde_json::from_str(&tool_text(s, token, name, arguments).await).unwrap()
}

/// The error body of a refused tool call.
async fn tool_error(s: &TestServer, token: &str, name: &str, arguments: Value) -> Value {
    let r = tool(s, token, name, arguments).await;
    assert_eq!(r["isError"], true, "{r}");
    serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn png_size(b: &[u8]) -> (u32, u32) {
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "a PNG");
    (
        u32::from_be_bytes(b[16..20].try_into().unwrap()),
        u32::from_be_bytes(b[20..24].try_into().unwrap()),
    )
}

async fn tool_png(s: &TestServer, token: &str, name: &str, arguments: Value) -> (u32, u32) {
    let r = tool(s, token, name, arguments).await;
    assert_eq!(r["isError"], false, "{r}");
    let c = &r["content"][0];
    assert_eq!(
        (c["type"].as_str(), c["mimeType"].as_str()),
        (Some("image"), Some("image/png"))
    );
    png_size(&STANDARD.decode(c["data"].as_str().unwrap()).unwrap())
}

#[tokio::test]
async fn transport_and_authentication() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let (id, t) = make_token(&s, &u, json!({"name": "agent", "scope": "edit"})).await;
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}});

    // Without a valid token: 401 with a Bearer challenge. A session cookie is not
    // accepted.
    let r = s
        .anon(Method::POST, "/mcp")
        .json(&init)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    assert!(r.headers()["www-authenticate"]
        .to_str()
        .unwrap()
        .starts_with("Bearer"));
    let r = s
        .as_browser(&u, Method::POST, "/mcp")
        .json(&init)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    assert!(r.headers().contains_key("www-authenticate"));
    let r = rpc_raw(&s, "dgv_not_a_token", init.clone()).await;
    assert_eq!(r.status(), 401);
    assert!(r.headers().contains_key("www-authenticate"));
    for m in [Method::GET, Method::DELETE] {
        assert_eq!(s.anon(m, "/mcp").send().await.unwrap().status(), 401);
    }

    // Initialize: the revision, tools and nothing else.
    let r = rpc_raw(&s, &t, init.clone()).await;
    assert_eq!(r.status(), 200);
    assert!(r.headers().get("mcp-session-id").is_none());
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["id"], 1);
    let result = &v["result"];
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "diagrove");
    let caps = result["capabilities"].as_object().unwrap();
    assert_eq!(caps.keys().collect::<Vec<_>>(), ["tools"]);
    // A client asking for another revision is offered this one.
    let mut other = init.clone();
    other["params"]["protocolVersion"] = json!("2024-11-05");
    let r = s
        .as_token(&t, Method::POST, "/mcp")
        .json(&other)
        .send()
        .await
        .unwrap();
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["result"]["protocolVersion"], "2025-06-18");

    // Notifications and responses are accepted with no body.
    let r = rpc_raw(
        &s,
        &t,
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    )
    .await;
    assert_eq!(r.status(), 202);
    assert_eq!(r.text().await.unwrap(), "");
    let r = rpc_raw(&s, &t, json!({"jsonrpc": "2.0", "id": 3, "result": {}})).await;
    assert_eq!(r.status(), 202);

    assert_eq!(rpc(&s, &t, "ping", json!({})).await, json!({}));

    // No session: any request works without an initialize before it, and the other
    // methods of the transport are refused.
    for m in [Method::GET, Method::DELETE] {
        let r = s.as_token(&t, m, "/mcp").send().await.unwrap();
        assert_eq!(r.status(), 405);
        assert_eq!(r.headers()["allow"], "POST");
    }

    // Protocol errors.
    let r = rpc_raw(
        &s,
        &t,
        json!({"jsonrpc": "2.0", "id": 4, "method": "resources/list"}),
    )
    .await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        (v["id"].as_i64(), v["error"]["code"].as_i64()),
        (Some(4), Some(-32601))
    );
    let r = rpc_raw(
        &s,
        &t,
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "fly"}}),
    )
    .await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["code"], -32602);
    let r = s
        .as_token(&t, Method::POST, "/mcp")
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["code"], -32700);
    let r = s
        .as_token(&t, Method::POST, "/mcp")
        .header("mcp-protocol-version", "1999-01-01")
        .json(&init)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);

    // A revoked token stops working.
    let r = s
        .as_browser(&u, Method::DELETE, &format!("/api/tokens/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    assert_eq!(rpc_raw(&s, &t, init).await.status(), 401);
}

#[tokio::test]
async fn tools_are_listed_with_schemas() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let (_, t) = make_token(&s, &u, json!({"name": "agent", "scope": "read"})).await;
    let list = rpc(&s, &t, "tools/list", json!({})).await;
    let tools = list["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_documents",
            "create_document",
            "list_pages",
            "read_outline",
            "read_elements",
            "view_page",
            "apply_operations",
            "export_document"
        ]
    );
    for tool in tools {
        assert!(tool["description"].as_str().unwrap().len() > 20);
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["inputSchema"]["properties"].is_object());
    }
    let by = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();
    assert_eq!(by("list_documents")["inputSchema"]["properties"], json!({}));
    assert_eq!(
        by("create_document")["inputSchema"]["required"],
        json!(["title"])
    );
    assert_eq!(
        by("read_outline")["inputSchema"]["required"],
        json!(["document"])
    );
    assert_eq!(
        by("export_document")["inputSchema"]["required"],
        json!(["document", "format"])
    );
    assert!(by("read_outline")["description"]
        .as_str()
        .unwrap()
        .contains("outline 1 page"));
    // The operations schema, with Layout.
    let apply = by("apply_operations");
    assert!(apply["description"]
        .as_str()
        .unwrap()
        .contains("CreateElement"));
    let schema = &apply["inputSchema"];
    assert_eq!(schema["required"], json!(["document", "ops"]));
    assert_eq!(schema["properties"]["ops"]["items"]["$ref"], "#/$defs/Op");
    let ops: Vec<&str> = schema["$defs"]["Op"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["required"][0].as_str())
        .collect();
    assert_eq!(ops.len(), 27);
    assert!(ops.contains(&"Layout") && ops.contains(&"CreateElement"));
    assert_eq!(
        schema["$defs"]["Layout"]["properties"]["algorithm"]["$ref"],
        "#/$defs/Algorithm"
    );
    assert!(schema["$defs"]["Algorithm"].is_object());
}

#[tokio::test]
async fn tools_do_what_their_routes_do() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("owner").await;
    let (token_id, t) = make_token(&s, &u, json!({"name": "agent", "scope": "edit"})).await;
    let (_, read) = make_token(&s, &u, json!({"name": "reader", "scope": "read"})).await;

    assert_eq!(
        tool_json(&s, &t, "list_documents", json!({})).await,
        json!([])
    );
    let made = tool_json(&s, &t, "create_document", json!({"title": "From an agent"})).await;
    assert_eq!(made["version"], 1);
    let blank = made["id"].as_str().unwrap().to_owned();
    let made = tool_json(
        &s,
        &t,
        "create_document",
        json!({"title": "With content", "content": SAMPLE}),
    )
    .await;
    let doc = made["id"].as_str().unwrap().to_owned();
    let list = tool_json(&s, &t, "list_documents", json!({})).await;
    let titles: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"From an agent") && titles.contains(&"With content"));
    assert_eq!(list[0]["role"], "owner");

    let pages = tool_json(&s, &t, "list_pages", json!({"document": doc})).await;
    assert_eq!(pages.as_array().unwrap().len(), 1);
    assert_eq!(
        (&pages[0]["key"], &pages[0]["elements"]),
        (&json!("p1"), &json!(1))
    );
    let pages = tool_json(&s, &t, "list_pages", json!({"document": blank})).await;
    assert_eq!(pages[0]["bounds"], Value::Null);

    // The outline, preceded by its state; the same text the route gives.
    let text = tool_text(&s, &t, "read_outline", json!({"document": doc})).await;
    let r = s
        .as_token(
            &t,
            Method::GET,
            &format!("/api/documents/{doc}/pages/@1/outline"),
        )
        .send()
        .await
        .unwrap();
    let state = r.headers()["x-diagrove-state"].to_str().unwrap().to_owned();
    let route = r.text().await.unwrap();
    assert_eq!(text, format!("state {state}\n{route}"));
    assert!(
        text.contains("\n  shape a \"Start\" rect @40,40 120x60\n"),
        "{text}"
    );
    assert_eq!(
        tool_text(
            &s,
            &t,
            "read_outline",
            json!({"document": doc, "page": "p1"})
        )
        .await,
        text
    );

    let els = tool_json(
        &s,
        &t,
        "read_elements",
        json!({"document": doc, "ids": ["a"]}),
    )
    .await;
    assert_eq!(els["page"]["key"], "p1");
    assert_eq!(els["elements"].as_array().unwrap().len(), 1);
    assert_eq!(
        els["elements"][0]["bounds"],
        json!({"x": 40.0, "y": 40.0, "width": 120.0, "height": 60.0})
    );
    let all = tool_json(
        &s,
        &t,
        "read_elements",
        json!({"document": doc, "page": "@1"}),
    )
    .await;
    assert_eq!(all["elements"].as_array().unwrap().len(), 3);

    assert_eq!(
        tool_png(&s, &t, "view_page", json!({"document": doc, "ids": ["a"]})).await,
        (120, 60)
    );
    assert_eq!(
        tool_png(&s, &t, "view_page", json!({"document": doc, "region": {"x": 0, "y": 0, "width": 50, "height": 20}, "scale": 2})).await,
        (100, 40)
    );
    assert_eq!(
        tool_png(&s, &t, "view_page", json!({"document": blank})).await,
        (1, 1)
    );

    // apply_operations: the batch route.
    let v = tool_json(
        &s,
        &t,
        "apply_operations",
        json!({"document": doc, "if_state": state, "ops": [
            {"CreateElement": {"page": "@1", "id": "b", "parent": "1", "init": {"kind": "Shape", "label": "End", "style": "ellipse;html=1;", "geometry": {"x": 300, "y": 40, "width": 80, "height": 80}}}},
            {"CreateElement": {"page": "@1", "id": null, "parent": "1", "init": {"kind": "Edge", "style": "endArrow=classic;html=1;", "geometry": {"relative": true}, "source": "a", "target": "b"}}},
        ]}),
    )
    .await;
    assert_ne!(v["state"], state);
    assert_eq!(v["created"][0], json!({"op": 0, "id": "b"}));
    let edge = v["created"][1]["id"].as_str().unwrap().to_owned();
    let text = tool_text(&s, &t, "read_outline", json!({"document": doc})).await;
    assert!(text.starts_with(&format!("state {}\n", v["state"].as_str().unwrap())));
    assert!(
        text.contains("  shape b \"End\" ellipse @300,40 80x80\n"),
        "{text}"
    );
    assert!(text.contains(&format!("  edge {edge} a -> b\n")), "{text}");

    // Refusals are tool results carrying the route's error body.
    let e = tool_error(&s, &t, "apply_operations", json!({"document": doc, "if_state": state, "ops": [{"RemoveLayer": {"page": "p1", "id": "1"}}]})).await;
    assert_eq!(e["error"], "conflict");
    let e = tool_error(
        &s,
        &t,
        "apply_operations",
        json!({"document": doc, "ops": [
            {"SetLabel": {"page": "p1", "id": "a", "text": "kept?"}},
            {"RemoveLayer": {"page": "p1", "id": "1"}},
        ]}),
    )
    .await;
    assert_eq!(
        (e["error"].as_str(), e["op"].as_u64(), e["code"].as_str()),
        (Some("invalid"), Some(1), Some("last_layer"))
    );
    assert!(e["message"].is_string());
    assert_eq!(
        tool_text(&s, &t, "read_outline", json!({"document": doc})).await,
        text,
        "atomic"
    );
    let e = tool_error(
        &s,
        &t,
        "apply_operations",
        json!({"document": doc, "ops": []}),
    )
    .await;
    assert_eq!(e["error"], "invalid");
    assert!(e.get("op").is_none());
    let e = tool_error(
        &s,
        &read,
        "apply_operations",
        json!({"document": doc, "ops": [{"RemoveLayer": {"page": "p1", "id": "1"}}]}),
    )
    .await;
    assert_eq!(e["error"], "forbidden");
    let e = tool_error(&s, &read, "create_document", json!({"title": "no"})).await;
    assert_eq!(e["error"], "forbidden");
    let e = tool_error(&s, &t, "read_outline", json!({"document": "missing"})).await;
    assert_eq!(e["error"], "not_found");
    let e = tool_error(
        &s,
        &t,
        "read_outline",
        json!({"document": doc, "page": "@4"}),
    )
    .await;
    assert_eq!(e["error"], "not_found");
    let e = tool_error(&s, &t, "read_outline", json!({})).await;
    assert_eq!(e["error"], "invalid");
    let e = tool_error(
        &s,
        &t,
        "view_page",
        json!({"document": doc, "ids": ["a"], "region": {"x": 0, "y": 0, "width": 5, "height": 5}}),
    )
    .await;
    assert_eq!(e["error"], "invalid");
    let e = tool_error(
        &s,
        &t,
        "view_page",
        json!({"document": doc, "region": {"x": 0, "y": 0, "width": 9000, "height": 9000}}),
    )
    .await;
    assert_eq!(e["error"], "too_large");
    let e = tool_error(
        &s,
        &t,
        "read_elements",
        json!({"document": doc, "ids": ["zz"]}),
    )
    .await;
    assert_eq!(e["error"], "not_found");
    // A read token reads.
    assert!(
        tool_text(&s, &read, "read_outline", json!({"document": doc}))
            .await
            .contains("shape a")
    );

    // Export.
    let text = tool_text(
        &s,
        &t,
        "export_document",
        json!({"document": doc, "format": "drawio"}),
    )
    .await;
    let back = diagrove_compat_drawio::import(text.as_bytes())
        .unwrap()
        .document;
    assert!(back.pages[0].get("b").is_some());
    let svg = tool_text(
        &s,
        &t,
        "export_document",
        json!({"document": doc, "format": "svg", "page": "p1"}),
    )
    .await;
    assert!(svg.starts_with("<svg"));
    let (w, h) = tool_png(
        &s,
        &t,
        "export_document",
        json!({"document": doc, "format": "png"}),
    )
    .await;
    assert!(w >= 340 && h >= 80, "{w}x{h}");
    let e = tool_error(
        &s,
        &t,
        "export_document",
        json!({"document": doc, "format": "drawio", "page": "@1"}),
    )
    .await;
    assert_eq!(e["error"], "invalid");
    let e = tool_error(
        &s,
        &t,
        "export_document",
        json!({"document": doc, "format": "pdf"}),
    )
    .await;
    assert_eq!(e["error"], "invalid");

    // The batch made through MCP is audited and attributed like the route's.
    let rows: Vec<Value> = s
        .audit_actions()
        .await
        .into_iter()
        .filter(|r| r["action"] == "ops_applied")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (&rows[0]["actor_kind"], &rows[0]["actor_id"]),
        (&json!("token"), &json!(token_id))
    );
    assert_eq!(rows[0]["detail"]["ops"], 2);
}
