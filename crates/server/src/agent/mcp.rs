//! The MCP endpoint (09 "MCP"): `POST /mcp`, streamable HTTP, protocol revision
//! 2025-06-18, stateless (no session id is issued or required), authenticated by a
//! bearer token only. It offers tools and nothing else; each tool is one route of
//! the agent API with the same permissions, limits and errors, and a refusal is a
//! tool result with `isError: true` whose text is the route's JSON error body.
//!
//! The JSON-RPC handling is written here: the transport is one request and one JSON
//! response, which needs no MCP library.

use super::{batch, image};
use crate::auth::{self, Ctx, Principal};
use crate::documents;
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Map, Value};

/// The protocol revision this server speaks.
pub const PROTOCOL: &str = "2025-06-18";
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
/// Cap on a request body: a batch plus its envelope.
const BODY_MAX: usize = 5 * 1024 * 1024;
/// A new document made without content: one page with one layer.
const BLANK: &str = "<mxfile><diagram id=\"page-1\" name=\"Page-1\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>";

const INSTRUCTIONS: &str = "Diagrove holds diagrams (.drawio compatible). A document has pages; a page has layers holding shapes and edges, each with an id. Read a page with read_outline (compact) or read_elements (full geometry and style), look at it with view_page, and change it with apply_operations, which applies a list of operations atomically. Edits appear live to people who have the document open.";

const OUTLINE_HELP: &str = "The outline is text, one line per element. First line: `outline 1 page <key> \"<name>\" <width>x<height>`. Then each layer (`layer <id> [\"<name>\"] [hidden]`) followed by its descendants, indented two spaces per level: `shape <id> \"<text>\" <kind> @<x>,<y> <w>x<h> [collapsed] [hidden]` (position and size in page coordinates, whole numbers; kind is the style's shape, such as rect, ellipse, rhombus, swimlane, group, text) and `edge <id> <source> -> <target> [\"<text>\"]` where an end is an element id, `(<x>,<y>)` for a free end or `(?)`. Strings escape \\\\, \\\" and \\n and are cut at 200 characters with an ellipsis. The answer starts with a line `state <state>`: pass it as if_state to apply_operations to refuse the batch if the document changed meanwhile.";

const OPS_HELP: &str = "Each operation is an object with one key, the operation's name, whose value holds its fields, for example {\"CreateElement\":{\"page\":\"@1\",\"id\":\"a\",\"parent\":\"1\",\"init\":{\"kind\":\"Shape\",\"label\":\"Start\",\"style\":\"rounded=1;whiteSpace=wrap;html=1;\",\"geometry\":{\"x\":40,\"y\":40,\"width\":120,\"height\":60}}}}, {\"CreateElement\":{\"page\":\"@1\",\"id\":null,\"parent\":\"1\",\"init\":{\"kind\":\"Edge\",\"style\":\"endArrow=classic;html=1;\",\"geometry\":{\"relative\":true},\"source\":\"a\",\"target\":\"b\"}}}, {\"Move\":{\"page\":\"@1\",\"id\":\"a\",\"to\":{\"x\":200,\"y\":80}}}, {\"SetLabel\":{\"page\":\"@1\",\"id\":\"a\",\"text\":\"Begin\"}}, {\"SetStyle\":{\"page\":\"@1\",\"id\":\"a\",\"key\":\"fillColor\",\"value\":{\"Value\":\"#dae8fc\"}}}, {\"DeleteElements\":{\"page\":\"@1\",\"ids\":[\"a\"],\"include_edges\":true}}, {\"Layout\":{\"page\":\"@1\",\"ids\":null,\"algorithm\":\"layered\",\"direction\":\"down\"}}. Operations: CreateElement, DeleteElements, Move, Resize, Rotate, SetOffset, SetStyle, ReplaceStyle, SetLabel, SpliceLabel, Reparent, Reorder, SetTerminal, SetWaypoints, Group, Ungroup, Detach (a live Mermaid block to ordinary shapes), SetFlag, SetProperty, AddLayer, RemoveLayer, AddPage, RemovePage, RenamePage, MovePage, SetPageSettings, Layout (algorithm layered, tree or grid). `page` is a page key or @N for the Nth page from 1. `parent` is a layer id (usually \"1\") or a container shape; geometry is relative to the parent. A style is a draw.io style string. An id of null asks for a generated id; an operation may use ids that an earlier operation of the same batch created. The batch is atomic: if one operation is refused nothing is applied and the error names its index (`op`) and a `code`. The answer is {\"state\",\"created\":[{\"op\",\"id\"}],\"changed\":[ids]}.";

fn string() -> Value {
    json!({"type": "string"})
}

fn document_arg() -> Value {
    json!({"type": "string", "description": "The document's id, as list_documents gives it."})
}

fn page_arg() -> Value {
    json!({
        "type": "string",
        "description": "A page key, or @N for the Nth page counting from 1. Defaults to @1.",
    })
}

fn ids_arg(what: &str) -> Value {
    json!({"type": "array", "items": string(), "minItems": 1, "description": what})
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The tools, as `tools/list` answers them.
pub fn tools() -> Value {
    let mut apply = object(
        json!({
            "document": document_arg(),
            "ops": {
                "type": "array",
                "items": {"$ref": "#/$defs/Op"},
                "minItems": 1,
                "maxItems": batch::MAX_OPS,
                "description": "The operations, applied in order.",
            },
            "if_state": {
                "type": "string",
                "description": "A state from read_outline or an earlier apply_operations: the batch is refused with `conflict` if the document changed since.",
            },
        }),
        &["document", "ops"],
    );
    apply["$defs"] = super::schema::ops_schema()["$defs"].clone();
    json!([
        {
            "name": "list_documents",
            "title": "List documents",
            "description": "Lists the documents this token's user owns and the token may reach: id, title, owner, role, version, updated_at, size, newest first, as JSON.",
            "inputSchema": object(json!({}), &[]),
        },
        {
            "name": "create_document",
            "title": "Create a document",
            "description": "Creates a document and answers {\"id\",\"version\"} as JSON. Without content the document has one empty page.",
            "inputSchema": object(
                json!({
                    "title": {"type": "string", "description": "The title, at most 500 characters."},
                    "content": {"type": "string", "description": "The document as .drawio text (an mxfile). Optional."},
                }),
                &["title"],
            ),
        },
        {
            "name": "list_pages",
            "title": "List pages",
            "description": "Lists a document's pages in order as JSON: key, name, index (from 0), elements (shapes and edges) and bounds (the box of everything drawn, null for an empty page).",
            "inputSchema": object(json!({"document": document_arg()}), &["document"]),
        },
        {
            "name": "read_outline",
            "title": "Read a page's outline",
            "description": format!("Reads a page as a compact outline: every element with its id, text, kind, position and connections. {OUTLINE_HELP}"),
            "inputSchema": object(
                json!({"document": document_arg(), "page": page_arg()}),
                &["document"],
            ),
        },
        {
            "name": "read_elements",
            "title": "Read elements in full",
            "description": "Reads elements of a page in full as JSON: {\"page\":{\"key\",\"name\",\"settings\"},\"elements\":[...]} in paint order, each element with id, kind (shape, edge, layer, root), parent, label (as stored), text (plain), style, geometry (as stored, relative to the parent), bounds (page coordinates), source, target, visible, connectable, collapsed and properties. With ids, only those elements.",
            "inputSchema": object(
                json!({
                    "document": document_arg(),
                    "page": page_arg(),
                    "ids": ids_arg("Only these element ids; all elements when left out."),
                }),
                &["document"],
            ),
        },
        {
            "name": "view_page",
            "title": "View a page as an image",
            "description": "Renders a page as a PNG image, as the viewer draws it, so you can check your work. ids limits the picture to the box of those elements, region to a box in page coordinates (give at most one of the two). scale is 0.1 to 4, default 1. A picture over 16,000,000 pixels is refused.",
            "inputSchema": object(
                json!({
                    "document": document_arg(),
                    "page": page_arg(),
                    "ids": ids_arg("Show the box of these elements."),
                    "region": {
                        "type": "object",
                        "properties": {
                            "x": {"type": "number"},
                            "y": {"type": "number"},
                            "width": {"type": "number", "minimum": 0},
                            "height": {"type": "number", "minimum": 0},
                        },
                        "required": ["x", "y", "width", "height"],
                        "additionalProperties": false,
                        "description": "Show this box, in page coordinates.",
                    },
                    "scale": {"type": "number", "minimum": image::SCALE_MIN, "maximum": image::SCALE_MAX},
                }),
                &["document"],
            ),
        },
        {
            "name": "apply_operations",
            "title": "Edit a document",
            "description": format!("Applies a list of operations to a document atomically, as one undo step. {OPS_HELP}"),
            "inputSchema": apply,
        },
        {
            "name": "export_document",
            "title": "Export a document",
            "description": "Exports the document: format drawio gives the whole document as .drawio text (page is not allowed), svg one page as SVG text, png one page as an image. page defaults to @1.",
            "inputSchema": object(
                json!({
                    "document": document_arg(),
                    "format": {"type": "string", "enum": ["drawio", "svg", "png"]},
                    "page": page_arg(),
                }),
                &["document", "format"],
            ),
        },
    ])
}

/// The arguments of a tool call, read with the errors of a route (400 `invalid`).
struct Args(Map<String, Value>);

impl Args {
    fn new(v: Option<&Value>, allowed: &[&str]) -> ApiResult<Args> {
        let map = match v {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return Err(ApiError::bad_request("arguments must be an object")),
        };
        if let Some(k) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(ApiError::bad_request(format!("unknown argument {k:?}")));
        }
        Ok(Args(map))
    }

    fn optional(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    fn opt_str(&self, key: &str) -> ApiResult<Option<&str>> {
        match self.optional(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(ApiError::bad_request(format!("{key} must be a string"))),
        }
    }

    fn str(&self, key: &str) -> ApiResult<&str> {
        self.opt_str(key)?
            .ok_or_else(|| ApiError::bad_request(format!("{key} is required")))
    }

    fn page(&self) -> ApiResult<&str> {
        Ok(self.opt_str("page")?.unwrap_or("@1"))
    }

    /// `ids`: an array of strings (a comma-separated string is accepted too).
    fn ids(&self) -> ApiResult<Option<Vec<String>>> {
        let bad = || ApiError::bad_request("ids must be an array of element ids");
        match self.optional("ids") {
            None => Ok(None),
            Some(Value::String(s)) => image::parse_ids(s).map(Some),
            Some(Value::Array(a)) if !a.is_empty() => a
                .iter()
                .map(|v| v.as_str().map(str::to_owned).ok_or_else(bad))
                .collect::<ApiResult<Vec<_>>>()
                .map(Some),
            Some(_) => Err(bad()),
        }
    }
}

/// The result of a tool call: content blocks.
enum Output {
    Text(String),
    Json(Value),
    Png(Vec<u8>),
}

async fn response_text(r: Response) -> ApiResult<String> {
    let bytes = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .map_err(|_| ApiError::internal())?;
    String::from_utf8(bytes.to_vec()).map_err(|_| ApiError::internal())
}

async fn call(
    state: &AppState,
    p: &Principal,
    ctx: &Ctx,
    name: &str,
    arguments: Option<&Value>,
) -> ApiResult<Output> {
    match name {
        "list_documents" => {
            Args::new(arguments, &[])?;
            let Json(list) = documents::list(
                State(state.clone()),
                Query(documents::ListQuery::default()),
                auth::Auth(p.clone(), ctx.clone()),
            )
            .await?;
            Ok(Output::Json(Value::Array(list)))
        }
        "create_document" => {
            let a = Args::new(arguments, &["title", "content"])?;
            let title = a.str("title")?;
            let content = a.opt_str("content")?.unwrap_or(BLANK).to_owned();
            let mut headers = HeaderMap::new();
            headers.insert(
                documents::TITLE_HEADER,
                HeaderValue::from_str(&documents::encode_title(title))
                    .map_err(|_| ApiError::invalid("title contains control characters"))?,
            );
            let r = documents::create(
                State(state.clone()),
                auth::Auth(p.clone(), ctx.clone()),
                headers,
                Body::from(content),
            )
            .await?;
            Ok(Output::Text(response_text(r).await?))
        }
        "list_pages" => {
            let a = Args::new(arguments, &["document"])?;
            Ok(Output::Json(
                super::pages(state, p, a.str("document")?).await?,
            ))
        }
        "read_outline" => {
            let a = Args::new(arguments, &["document", "page"])?;
            let (text, tag) = super::read_outline(state, p, a.str("document")?, a.page()?).await?;
            Ok(Output::Text(format!("state {tag}\n{text}")))
        }
        "read_elements" => {
            let a = Args::new(arguments, &["document", "page", "ids"])?;
            let ids = a.ids()?;
            let (body, _) =
                super::read_elements(state, p, a.str("document")?, a.page()?, ids.as_deref())
                    .await?;
            Ok(Output::Json(body))
        }
        "view_page" => {
            let a = Args::new(arguments, &["document", "page", "ids", "region", "scale"])?;
            let document = a.str("document")?;
            let crop = match (a.ids()?, a.optional("region")) {
                (Some(_), Some(_)) => {
                    return Err(ApiError::bad_request("give ids or region, not both"))
                }
                (Some(ids), None) => image::Crop::Ids(ids),
                (None, Some(r)) => image::Crop::Region(region(r)?),
                (None, None) => image::Crop::Page,
            };
            let scale = match a.optional("scale") {
                None => 1.0,
                Some(v) => image::parse_scale(Some(&match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                }))?,
            };
            let req = super::ImageRequest {
                format: image::Format::Png,
                scale,
                crop,
            };
            let (png, _) = super::page_image(state, p, document, a.page()?, req).await?;
            Ok(Output::Png(png))
        }
        "apply_operations" => {
            let a = Args::new(arguments, &["document", "ops", "if_state"])?;
            let mut body = Map::new();
            if let Some(ops) = a.0.get("ops") {
                body.insert("ops".into(), ops.clone());
            }
            if let Some(s) = a.optional("if_state") {
                body.insert("if_state".into(), s.clone());
            }
            let v = super::apply(state, p, ctx, a.str("document")?, Value::Object(body)).await?;
            Ok(Output::Json(v))
        }
        "export_document" => {
            let a = Args::new(arguments, &["document", "format", "page"])?;
            let format = a.str("format")?;
            let e = super::export(
                state,
                p,
                a.str("document")?,
                Some(format),
                a.opt_str("page")?,
                None,
            )
            .await?;
            if format == "png" {
                Ok(Output::Png(e.bytes))
            } else {
                String::from_utf8(e.bytes)
                    .map(Output::Text)
                    .map_err(|_| ApiError::internal())
            }
        }
        _ => unreachable!("the caller checked the tool's name"),
    }
}

/// `region`: `{"x","y","width","height"}`; `"x,y,w,h"` and `[x,y,w,h]` are accepted too.
fn region(v: &Value) -> ApiResult<diagrove_geom::Rect> {
    let text = match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(Value::to_string).collect::<Vec<_>>().join(","),
        Value::Object(o) => ["x", "y", "width", "height"]
            .iter()
            .map(|k| {
                o.get(*k)
                    .map_or_else(|| "missing".to_owned(), Value::to_string)
            })
            .collect::<Vec<_>>()
            .join(","),
        _ => String::new(),
    };
    image::parse_region(&text)
}

const TOOL_NAMES: [&str; 8] = [
    "list_documents",
    "create_document",
    "list_pages",
    "read_outline",
    "read_elements",
    "view_page",
    "apply_operations",
    "export_document",
];

fn rpc_result(id: &Value, result: Value) -> Response {
    Json(json!({"jsonrpc": "2.0", "id": id, "result": result})).into_response()
}

fn rpc_error(status: StatusCode, id: &Value, code: i64, message: &str) -> Response {
    (
        status,
        Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})),
    )
        .into_response()
}

/// 401 with `WWW-Authenticate: Bearer` for a request without a valid token.
fn unauthenticated(e: ApiError) -> Response {
    let challenge = e.status == StatusCode::UNAUTHORIZED;
    let mut r = e.into_response();
    if challenge {
        r.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"diagrove\""),
        );
    }
    r
}

/// The caller of `/mcp`: a bearer token and nothing else (a session cookie is not
/// accepted).
async fn caller(
    parts: &axum::http::request::Parts,
    state: &AppState,
) -> Result<Principal, Response> {
    match auth::resolve_bearer(parts, state).await {
        Ok(Some(p)) => Ok(p),
        Ok(None) => Err(unauthenticated(ApiError::unauthenticated())),
        Err(e) => Err(unauthenticated(e)),
    }
}

/// `POST /mcp`: one JSON-RPC message, one JSON answer.
pub async fn post(State(state): State<AppState>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let p = match caller(&parts, &state).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let ctx = auth::ctx(&parts, &state);
    if let Some(v) = parts.headers.get(PROTOCOL_HEADER) {
        if v.as_bytes() != PROTOCOL.as_bytes() {
            return ApiError::bad_request(format!(
                "unsupported MCP-Protocol-Version; this server speaks {PROTOCOL}"
            ))
            .into_response();
        }
    }
    let bytes = match crate::body::read(body, BODY_MAX).await {
        Ok(b) => b,
        Err(e) => return e.into_response(),
    };
    let message: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => return rpc_error(StatusCode::BAD_REQUEST, &Value::Null, -32700, "parse error"),
    };
    let Value::Object(message) = message else {
        // Revision 2025-06-18 has no batches.
        return rpc_error(
            StatusCode::BAD_REQUEST,
            &Value::Null,
            -32600,
            "one JSON-RPC message per request",
        );
    };
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        if message.contains_key("result") || message.contains_key("error") {
            // A response from the client: nothing to answer.
            return StatusCode::ACCEPTED.into_response();
        }
        return rpc_error(StatusCode::BAD_REQUEST, &id, -32600, "method is required");
    };
    if !message.contains_key("id") {
        // A notification.
        return StatusCode::ACCEPTED.into_response();
    }
    let params = message.get("params");
    match method {
        "initialize" => rpc_result(
            &id,
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {
                    "name": "diagrove",
                    "title": "Diagrove",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": INSTRUCTIONS,
            }),
        ),
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, json!({"tools": tools()})),
        "tools/call" => {
            let name = params
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !TOOL_NAMES.contains(&name) {
                return rpc_error(
                    StatusCode::OK,
                    &id,
                    -32602,
                    &format!("unknown tool {name:?}"),
                );
            }
            let arguments = params.and_then(|p| p.get("arguments"));
            let result = match call(&state, &p, &ctx, name, arguments).await {
                Ok(Output::Text(text)) => json!({
                    "content": [{"type": "text", "text": text}],
                    "isError": false,
                }),
                Ok(Output::Json(v)) => json!({
                    "content": [{"type": "text", "text": v.to_string()}],
                    "isError": false,
                }),
                Ok(Output::Png(png)) => json!({
                    "content": [{
                        "type": "image",
                        "data": STANDARD.encode(png),
                        "mimeType": "image/png",
                    }],
                    "isError": false,
                }),
                Err(e) => json!({
                    "content": [{"type": "text", "text": e.body().to_string()}],
                    "isError": true,
                }),
            };
            rpc_result(&id, result)
        }
        _ => rpc_error(
            StatusCode::OK,
            &id,
            -32601,
            &format!("method {method:?} not found"),
        ),
    }
}

/// `GET /mcp` and `DELETE /mcp`: the transport lets a server refuse both. This one
/// opens no stream of its own and has no session to end.
pub async fn other(State(state): State<AppState>, req: Request) -> Response {
    let (parts, _) = req.into_parts();
    if let Err(r) = caller(&parts, &state).await {
        return r;
    }
    let mut r = ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "invalid",
        "this MCP server is stateless: POST one JSON-RPC message per request",
    )
    .into_response();
    r.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    r
}
