//! A small MCP client over streamable HTTP (revision 2025-06-18): one POST
//! per JSON-RPC message, the answer read as JSON or as an event stream.

use base64::Engine as _;
use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::{Body, Browser};
use serde_json::{json, Value};

use super::{ensure, need, short, Check, Fail};

pub const REVISION: &str = "2025-06-18";

pub const TOOLS: &[&str] = &[
    "list_documents",
    "create_document",
    "list_pages",
    "read_outline",
    "read_elements",
    "view_page",
    "apply_operations",
    "export_document",
];

/// Posts one JSON-RPC message to `/mcp`.
pub fn post(b: &mut Browser, msg: &Value) -> Response {
    b.send(
        "POST",
        "/mcp",
        &[
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", REVISION),
        ],
        Body::Json(msg),
    )
}

/// The JSON-RPC answer with this id in a response (JSON, or an event stream).
pub fn answer(r: &Response, id: u64) -> Option<Value> {
    let kind = r.header("content-type").unwrap_or("").to_ascii_lowercase();
    let pick = |v: Value| -> Option<Value> {
        match v {
            Value::Array(a) => a.into_iter().find(|m| m["id"] == json!(id)),
            m if m["id"] == json!(id) => Some(m),
            _ => None,
        }
    };
    if kind.starts_with("text/event-stream") {
        let text = r.text_body();
        let mut data = String::new();
        let mut found = None;
        for line in text.split('\n').chain(std::iter::once("")) {
            let line = line.trim_end_matches('\r');
            if let Some(d) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(d.strip_prefix(' ').unwrap_or(d));
            } else if line.is_empty() && !data.is_empty() {
                if let Some(m) = serde_json::from_str::<Value>(&data).ok().and_then(pick) {
                    found = Some(m);
                }
                data.clear();
            }
        }
        found
    } else {
        r.json_body().and_then(pick)
    }
}

/// One request; the JSON-RPC message that answers it.
pub fn request(b: &mut Browser, method: &str, params: Value) -> Result<(Response, Value), Fail> {
    let id = 7;
    let mut msg = json!({"jsonrpc": "2.0", "id": id, "method": method});
    if !params.is_null() {
        msg["params"] = params;
    }
    let r = post(b, &msg);
    ensure!(
        r.status == 200,
        "POST /mcp {method} answered {} {}",
        r.status,
        short(&r)
    );
    let m = need(
        answer(&r, id),
        &format!("a JSON-RPC answer to {method} (the body was {})", short(&r)),
    )?;
    ensure!(
        m["jsonrpc"] == json!("2.0"),
        "the answer to {method} is not JSON-RPC 2.0: {m}"
    );
    Ok((r, m))
}

/// A request that must succeed; its `result`.
pub fn result(b: &mut Browser, method: &str, params: Value) -> Result<Value, Fail> {
    let (_, m) = request(b, method, params)?;
    ensure!(
        m.get("error").is_none(),
        "{method} answered the JSON-RPC error {}",
        m["error"]
    );
    need(m.get("result").cloned(), &format!("a result from {method}"))
}

pub fn initialize(b: &mut Browser) -> Result<(Response, Value), Fail> {
    let (r, m) = request(
        b,
        "initialize",
        json!({
            "protocolVersion": REVISION,
            "capabilities": {},
            "clientInfo": {"name": "diagrove-agentjudge", "version": "0.1.0"},
        }),
    )?;
    ensure!(
        m.get("error").is_none(),
        "initialize answered the JSON-RPC error {}",
        m["error"]
    );
    Ok((r, m["result"].clone()))
}

pub fn tools(b: &mut Browser) -> Result<Vec<Value>, Fail> {
    let v = result(b, "tools/list", Value::Null)?;
    need(v["tools"].as_array().cloned(), "tools in tools/list")
}

/// The argument schemas of the tools, by name.
pub struct Schemas(Vec<Value>);

impl Schemas {
    pub fn read(b: &mut Browser) -> Result<Schemas, Fail> {
        Ok(Schemas(tools(b)?))
    }

    fn kind(&self, tool: &str, arg: &str) -> String {
        let t = self.0.iter().find(|t| t["name"] == json!(tool));
        let p = t.map(|t| &t["inputSchema"]["properties"][arg]);
        match p.map(|p| &p["type"]) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .find(|s| *s != "null")
                .unwrap_or("")
                .to_owned(),
            _ => String::new(),
        }
    }

    /// `ids` as the tool's schema wants it: an array, or a comma-separated
    /// string (the contract names the argument, not its type).
    pub fn ids(&self, tool: &str, ids: &[&str]) -> Value {
        if self.kind(tool, "ids") == "string" {
            json!(ids.join(","))
        } else {
            json!(ids)
        }
    }

    /// `region` as the tool's schema wants it: `x,y,w,h` as a string, an
    /// array of four numbers, or an object.
    pub fn region(&self, tool: &str, r: (f64, f64, f64, f64)) -> Value {
        match self.kind(tool, "region").as_str() {
            "array" => json!([r.0, r.1, r.2, r.3]),
            "object" => json!({"x": r.0, "y": r.1, "width": r.2, "height": r.3}),
            _ => json!(format!("{},{},{},{}", r.0, r.1, r.2, r.3)),
        }
    }
}

/// Calls a tool; the tool result (`content`, `isError`).
pub fn call(b: &mut Browser, name: &str, args: Value) -> Result<Value, Fail> {
    result(b, "tools/call", json!({"name": name, "arguments": args}))
}

pub fn is_error(result: &Value) -> bool {
    result["isError"] == json!(true)
}

/// The text of the first text block.
pub fn text(result: &Value) -> Option<String> {
    result["content"]
        .as_array()?
        .iter()
        .find(|c| c["type"] == json!("text"))?["text"]
        .as_str()
        .map(str::to_owned)
}

/// The bytes and MIME type of the first image block.
pub fn image(result: &Value) -> Option<(Vec<u8>, String)> {
    let c = result["content"]
        .as_array()?
        .iter()
        .find(|c| c["type"] == json!("image"))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(c["data"].as_str()?)
        .ok()?;
    Some((data, c["mimeType"].as_str().unwrap_or("").to_owned()))
}

/// A tool call that must succeed with a text block.
pub fn call_text(b: &mut Browser, name: &str, args: Value) -> Result<String, Fail> {
    let r = call(b, name, args)?;
    ensure!(
        !is_error(&r),
        "the tool {name} answered an error: {}",
        text(&r).unwrap_or_default()
    );
    need(text(&r), &format!("a text block from the tool {name}"))
}

/// A tool call that must succeed with JSON text.
pub fn call_json(b: &mut Browser, name: &str, args: Value) -> Result<Value, Fail> {
    let t = call_text(b, name, args)?;
    serde_json::from_str(&t).map_err(|_| {
        Fail::Mismatch(format!(
            "the tool {name} did not answer JSON text: {t:.300}"
        ))
    })
}

/// A tool call that must be refused: `isError: true` and the route's JSON
/// error body, with this `error` code, as text.
pub fn call_refused(b: &mut Browser, name: &str, args: Value, code: &str) -> Result<Value, Fail> {
    let r = call(b, name, args)?;
    ensure!(
        is_error(&r),
        "the tool {name} should be refused with {code} and answered isError {} with {:.200}",
        r["isError"],
        text(&r).unwrap_or_default()
    );
    let t = need(text(&r), &format!("a text block in the refusal of {name}"))?;
    let v: Value = serde_json::from_str(&t).map_err(|_| {
        Fail::Mismatch(format!(
            "the refusal of {name} is not the route's JSON error body: {t:.300}"
        ))
    })?;
    ensure!(
        v["error"] == json!(code),
        "the refusal of {name} has error {} (expected {code:?})",
        v["error"]
    );
    Ok(v)
}

/// Whether a call was refused in either way MCP allows for a call that
/// names no tool of the server.
pub fn refused_somehow(b: &mut Browser, name: &str, args: Value) -> Result<bool, Fail> {
    let (_, m) = request(b, "tools/call", json!({"name": name, "arguments": args}))?;
    Ok(m.get("error").is_some() || is_error(&m["result"]))
}

/// The 401 of `/mcp`: with the `Bearer` challenge.
pub fn expect_challenge(r: &Response, what: &str) -> Check {
    ensure!(
        r.status == 401,
        "{what}: /mcp answered {} {} (expected 401)",
        r.status,
        short(r)
    );
    let h = r.header("www-authenticate").unwrap_or("");
    ensure!(
        h.to_ascii_lowercase().starts_with("bearer"),
        "{what}: the 401 has WWW-Authenticate {h:?} (expected Bearer)"
    );
    Ok(())
}
