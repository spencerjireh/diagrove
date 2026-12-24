//! The MCP surface of 09 ("MCP"): streamable HTTP, stateless, tools only.
//! Each tool calls the stub's own route with the caller's token and wraps
//! the answer.

use base64::Engine as _;
use diagrove_authjudge::http::{self, Request, Response};
use serde_json::{json, Value};

use super::{err, Caller, Fault, State, Stub};

const REVISION: &str = "2025-06-18";

const OPS: &[&str] = &[
    "CreateElement",
    "DeleteElements",
    "Move",
    "Resize",
    "Rotate",
    "SetOffset",
    "SetStyle",
    "ReplaceStyle",
    "SetLabel",
    "SpliceLabel",
    "Reparent",
    "Reorder",
    "SetTerminal",
    "SetWaypoints",
    "Group",
    "Ungroup",
    "SetFlag",
    "SetProperty",
    "AddLayer",
    "RemoveLayer",
    "AddPage",
    "RemovePage",
    "RenamePage",
    "MovePage",
    "SetPageSettings",
    "Layout",
];

fn rpc(id: &Value, result: Value) -> Response {
    Response::json(200, &json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Response {
    Response::json(
        200,
        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    )
}

fn text(s: String) -> Value {
    json!({"type": "text", "text": s})
}

impl Stub {
    fn tools(&self) -> Vec<Value> {
        let s = |props: Value, required: &[&str]| {
            if self.has(Fault::McpNoSchema) {
                json!({"type": "object"})
            } else {
                json!({"type": "object", "properties": props, "required": required,
                       "additionalProperties": false})
            }
        };
        let doc = json!({"type": "string", "description": "A document id"});
        let page =
            json!({"type": "string", "description": "A page key, or @N for the Nth page from 1"});
        let ids = json!({"type": "array", "items": {"type": "string"}});
        let ops_schema = json!({
            "type": "array", "minItems": 1, "maxItems": 500,
            "items": {"oneOf": OPS.iter().map(|n| json!({
                "type": "object", "required": [n], "properties": {*n: {"type": "object"}},
                "additionalProperties": false,
            })).collect::<Vec<_>>()},
        });
        let form = "Operations are objects with one key, the operation's name, as in \
            {\"Move\":{\"page\":\"@1\",\"id\":\"a\",\"to\":{\"x\":0,\"y\":0}}}.";
        let outline = "The outline is `outline 1`: a first line `outline 1 page <key> \"<name>\" \
            <w>x<h>`, then one line per layer, shape (`shape <id> \"<text>\" <kind> @x,y wxh`) \
            and edge (`edge <id> <source> -> <target>`), indented two spaces per level.";
        let mut tools = vec![
            json!({"name": "list_documents", "description": "Lists the documents the token reaches.",
                   "inputSchema": s(json!({}), &[])}),
            json!({"name": "create_document", "description": "Creates a document, optionally from .drawio text.",
                   "inputSchema": s(json!({"title": {"type": "string"}, "content": {"type": "string"}}), &["title"])}),
            json!({"name": "list_pages", "description": "Lists the pages of a document.",
                   "inputSchema": s(json!({"document": doc}), &["document"])}),
            json!({"name": "read_outline", "description": format!("Reads a page as an outline, after a line `state <state>`. {outline}"),
                   "inputSchema": s(json!({"document": doc, "page": page}), &["document"])}),
            json!({"name": "read_elements", "description": "Reads the elements of a page with geometry and style.",
                   "inputSchema": s(json!({"document": doc, "page": page, "ids": ids}), &["document"])}),
            json!({"name": "view_page", "description": "Renders a page, some elements or a region as a PNG.",
                   "inputSchema": s(json!({"document": doc, "page": page, "ids": ids,
                        "region": {"type": "string", "description": "x,y,w,h in page coordinates"},
                        "scale": {"type": "number", "minimum": 0.1, "maximum": 4}}), &["document"])}),
            json!({"name": "apply_operations", "description": format!("Applies a batch of operations atomically. {form}"),
                   "inputSchema": s(json!({"document": doc, "ops": ops_schema, "if_state": {"type": "string"}}), &["document", "ops"])}),
            json!({"name": "export_document", "description": "Exports the document as .drawio text, or one page as SVG or PNG.",
                   "inputSchema": s(json!({"document": doc, "format": {"type": "string", "enum": ["drawio", "svg", "png"]}, "page": page}), &["document", "format"])}),
        ];
        if self.has(Fault::McpMissingTool) {
            tools.pop();
        }
        tools
    }

    pub(crate) fn mcp(&self, st: &mut State, r: &Request) -> Response {
        let challenge = |resp: Response| {
            if self.has(Fault::McpNoChallenge) {
                resp
            } else {
                resp.with("WWW-Authenticate", "Bearer")
            }
        };
        let bearer = r
            .header("authorization")
            .is_some_and(|a| a.starts_with("Bearer "));
        let cookie_ok = self.has(Fault::McpAcceptsCookie)
            && matches!(self.caller(st, r), Ok(Caller::Session { .. }));
        if !bearer && !cookie_ok {
            return challenge(err(401, "unauthenticated", "a bearer token"));
        }
        if bearer {
            match self.caller(st, r) {
                Ok(Caller::Token(_)) => {}
                Err(resp) if resp.status == 403 => return resp,
                _ => return challenge(err(401, "unauthenticated", "a valid bearer token")),
            }
        }
        if r.method != "POST" {
            return Response::new(405).with("Allow", "POST");
        }
        let Some(msg) = r.json() else {
            return rpc_error(&Value::Null, -32700, "parse error");
        };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        if msg.get("id").is_none() {
            // A notification.
            return Response::new(202);
        }
        if self.has(Fault::McpIssuesSession)
            && method != "initialize"
            && r.header("mcp-session-id").is_none()
        {
            return err(400, "invalid", "Mcp-Session-Id is required");
        }
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => {
                let mut caps = json!({"tools": {}});
                if self.has(Fault::McpOffersResources) {
                    caps["resources"] = json!({});
                }
                let resp = rpc(
                    &id,
                    json!({
                        "protocolVersion": if self.has(Fault::McpOldProtocol) { "2024-11-05" } else { REVISION },
                        "capabilities": caps,
                        "serverInfo": {"name": "diagrove-agentjudge-stub", "version": "0.1.0"},
                    }),
                );
                if self.has(Fault::McpIssuesSession) {
                    resp.with("Mcp-Session-Id", "stub-session")
                } else {
                    resp
                }
            }
            "ping" => rpc(&id, json!({})),
            "tools/list" => rpc(&id, json!({"tools": self.tools()})),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match self.tool(st, r, name, &args) {
                    Some(result) => rpc(&id, result),
                    None => rpc_error(&id, -32602, "unknown tool"),
                }
            }
            _ => rpc_error(&id, -32601, "method not found"),
        }
    }

    /// One tool: the route it stands for, called with the caller's token.
    fn tool(&self, st: &mut State, r: &Request, name: &str, args: &Value) -> Option<Value> {
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        let doc = s("document").unwrap_or_default();
        let default_page = if self.has(Fault::McpStaleElements) {
            "@2"
        } else {
            "@1"
        };
        let page = http::encode(&s("page").unwrap_or_else(|| default_page.into()));
        let mut query: Vec<String> = Vec::new();
        if let Some(ids) = args.get("ids").and_then(Value::as_array) {
            let ids: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
            query.push(format!("ids={}", http::encode(&ids.join(","))));
        }
        if let Some(region) = s("region") {
            query.push(format!("region={}", http::encode(&region)));
        }
        if let Some(scale) = args.get("scale").and_then(Value::as_f64) {
            query.push(format!("scale={scale}"));
        }
        let with = |path: String, query: &[String]| {
            if query.is_empty() {
                path
            } else {
                format!("{path}?{}", query.join("&"))
            }
        };
        let mut headers: Vec<(String, String)> = r
            .headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
            .cloned()
            .collect();
        let (method, target, body): (&str, String, Vec<u8>) = match name {
            "list_documents" => ("GET", "/api/documents".into(), Vec::new()),
            "create_document" => {
                headers.push((
                    "X-Diagrove-Title".into(),
                    http::encode(&s("title").unwrap_or_default()),
                ));
                (
                    "POST",
                    "/api/documents".into(),
                    s("content").unwrap_or_default().into_bytes(),
                )
            }
            "list_pages" => ("GET", format!("/api/documents/{doc}/pages"), Vec::new()),
            "read_outline" => (
                "GET",
                format!("/api/documents/{doc}/pages/{page}/outline"),
                Vec::new(),
            ),
            "read_elements" => (
                "GET",
                with(
                    format!("/api/documents/{doc}/pages/{page}/elements"),
                    &query,
                ),
                Vec::new(),
            ),
            "view_page" => {
                query.push("format=png".into());
                (
                    "GET",
                    with(format!("/api/documents/{doc}/pages/{page}/image"), &query),
                    Vec::new(),
                )
            }
            "apply_operations" => {
                let mut b = json!({"ops": args.get("ops").cloned().unwrap_or(Value::Null)});
                if let Some(s) = args.get("if_state").filter(|v| !v.is_null()) {
                    b["if_state"] = s.clone();
                }
                (
                    "POST",
                    format!("/api/documents/{doc}/ops"),
                    b.to_string().into_bytes(),
                )
            }
            "export_document" if !self.has(Fault::McpMissingTool) => {
                let format = s("format").unwrap_or_default();
                let mut q = vec![format!("format={}", http::encode(&format))];
                if let Some(p) = s("page") {
                    q.push(format!("page={}", http::encode(&p)));
                }
                (
                    "GET",
                    with(format!("/api/documents/{doc}/export"), &q),
                    Vec::new(),
                )
            }
            _ => return None,
        };
        let inner = Request {
            method: method.to_owned(),
            target,
            headers,
            body,
            peer: r.peer,
        };
        // The fault: the batch is applied as if the token had scope `edit`.
        let resp = if name == "apply_operations" && self.has(Fault::McpSkipsPermission) {
            let before = self.faults.contains(&Fault::ReadTokenMayWrite);
            let _ = before;
            self.route_lenient(st, &inner)
        } else {
            self.route(st, &inner)
        };
        if !(200..300).contains(&resp.status) {
            let mut out = json!({"content": [text(resp.text_body())], "isError": true});
            if self.has(Fault::McpErrorsNotFlagged) {
                if let Some(o) = out.as_object_mut() {
                    o.remove("isError");
                }
            }
            return Some(out);
        }
        let kind = resp.header("content-type").unwrap_or("").to_owned();
        let content = if kind.starts_with("image/png") {
            let data = base64::engine::general_purpose::STANDARD.encode(&resp.body);
            if self.has(Fault::McpImageAsText) {
                text(data)
            } else {
                json!({"type": "image", "data": data, "mimeType": "image/png"})
            }
        } else if name == "read_outline" && !self.has(Fault::McpOutlineNoState) {
            text(format!(
                "state {}\n{}",
                resp.header("x-diagrove-state").unwrap_or(""),
                resp.text_body()
            ))
        } else {
            text(resp.text_body())
        };
        Some(json!({"content": [content], "isError": false}))
    }

    /// The batch route with a `read` token's scope ignored (a seeded fault).
    fn route_lenient(&self, st: &mut State, r: &Request) -> Response {
        let Ok(Caller::Token(i)) = self.caller(st, r) else {
            return self.route(st, r);
        };
        let was = st.tokens[i].edit;
        st.tokens[i].edit = true;
        let resp = self.route(st, r);
        st.tokens[i].edit = was;
        resp
    }
}
