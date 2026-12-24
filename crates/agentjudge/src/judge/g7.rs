//! G7: the MCP server at `/mcp` (09 "MCP"): the handshake, the tool list and
//! its schemas, each tool compared with the route it stands for, refusals as
//! `isError`, and bearer-only authentication.

use serde_json::{json, Value};

use super::fixtures as fx;
use super::mcp::{self, Schemas, REVISION, TOOLS};
use super::{
    case, element, ensure, need, ops, page_path, png_size, short, str_of, Case, Check, Ctx, Fail,
};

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

fn handshake(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 initialize", &fx::basic())?;
    let (r, init) = mcp::initialize(&mut s.agent)?;
    ensure!(
        init["protocolVersion"] == json!(REVISION),
        "initialize answered protocol revision {} (expected {REVISION})",
        init["protocolVersion"]
    );
    let caps = &init["capabilities"];
    ensure!(
        caps.get("tools").is_some(),
        "the server does not announce tools: {caps}"
    );
    for other in ["resources", "prompts", "sampling", "completions"] {
        ensure!(
            caps.get(other).is_none(),
            "the server announces {other}: {caps} (expected tools and nothing else)"
        );
    }
    ensure!(
        init["serverInfo"]["name"].is_string(),
        "initialize has no serverInfo.name: {init}"
    );
    ensure!(
        r.header("mcp-session-id").is_none(),
        "the server issued the session id {:?} (expected none: it is stateless)",
        r.header("mcp-session-id")
    );
    let kind = r.header("content-type").unwrap_or("").to_ascii_lowercase();
    ensure!(
        kind.starts_with("application/json") || kind.starts_with("text/event-stream"),
        "the answer's Content-Type is {kind:?}"
    );
    let note = mcp::post(
        &mut s.agent,
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    ensure!(
        note.status == 202 || note.status == 200 || note.status == 204,
        "a notification answered {} (expected 202)",
        note.status
    );
    Ok(())
}

fn stateless(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 stateless", &fx::basic())?;
    // No initialize, no session id: every request stands alone.
    let list = mcp::tools(&mut s.agent)?;
    ensure!(
        !list.is_empty(),
        "tools/list without a session answered no tools"
    );
    let pages = mcp::call_json(&mut s.agent, "list_pages", json!({"document": s.doc}))?;
    ensure!(
        pages.as_array().is_some_and(|a| a.len() == 3),
        "list_pages without a session answered {pages}"
    );
    let (_, m) = mcp::request(&mut s.agent, "ping", Value::Null)?;
    ensure!(
        m.get("error").is_none(),
        "ping answered the error {}",
        m["error"]
    );
    // A second agent, at the same time, with another token.
    let mut other = ctx.sync.user("g7 stateless other")?;
    let (_, token) = ctx.sync.token(&mut other, "read", None, None)?;
    let mut b = ctx.agent(&token);
    let docs = mcp::call_json(&mut b, "list_documents", json!({}))?;
    ensure!(
        !docs.to_string().contains(&s.doc),
        "one token's list_documents shows another user's document"
    );
    Ok(())
}

fn tool_list(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 tools", &fx::basic())?;
    let list = mcp::tools(&mut s.agent)?;
    let wanted: &[(&str, &[&str], &[&str])] = &[
        ("list_documents", &[], &[]),
        ("create_document", &["title"], &["content"]),
        ("list_pages", &["document"], &[]),
        ("read_outline", &["document"], &["page"]),
        ("read_elements", &["document"], &["page", "ids"]),
        (
            "view_page",
            &["document"],
            &["page", "ids", "region", "scale"],
        ),
        ("apply_operations", &["document", "ops"], &["if_state"]),
        ("export_document", &["document", "format"], &["page"]),
    ];
    for (name, required, optional) in wanted {
        let t = need(
            list.iter().find(|t| t["name"] == json!(name)),
            &format!("the tool {name} in tools/list"),
        )?;
        ensure!(
            t["description"]
                .as_str()
                .is_some_and(|d| !d.trim().is_empty()),
            "the tool {name} has no description"
        );
        let schema = &t["inputSchema"];
        ensure!(
            schema["type"] == json!("object"),
            "the schema of {name} is not an object schema: {schema}"
        );
        let props = &schema["properties"];
        for arg in required.iter().chain(optional.iter()) {
            ensure!(
                props.get(arg).is_some_and(Value::is_object),
                "the schema of {name} has no property `{arg}`: {schema}"
            );
        }
        let req: Vec<&str> = schema["required"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for arg in *required {
            ensure!(
                req.contains(arg),
                "the schema of {name} does not require `{arg}`: {schema}"
            );
        }
        for arg in *optional {
            ensure!(
                !req.contains(arg),
                "the schema of {name} requires the optional `{arg}`"
            );
        }
    }
    ensure!(TOOLS.len() == wanted.len(), "the judge's tool lists differ");
    let all: String = list
        .iter()
        .map(|t| str_of(t, "description").to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    ensure!(
        all.contains("outline 1"),
        "no tool description states the outline format (`outline 1`)"
    );
    let apply = need(
        list.iter().find(|t| t["name"] == json!("apply_operations")),
        "apply_operations",
    )?;
    let schema = apply["inputSchema"].to_string();
    for op in OPS {
        ensure!(
            schema.contains(&format!("\"{op}\"")),
            "the schema of apply_operations does not name the operation {op}"
        );
    }
    for method in ["resources/list", "prompts/list"] {
        let (_, m) = mcp::request(&mut s.agent, method, Value::Null)?;
        ensure!(
            m.get("error").is_some(),
            "{method} answered {} (expected a JSON-RPC error: tools and nothing else)",
            m["result"]
        );
    }
    Ok(())
}

fn documents(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 documents", &fx::basic())?;
    let via_tool = mcp::call_json(&mut s.agent, "list_documents", json!({}))?;
    let r = s.agent.get("/api/documents");
    ensure!(
        r.status == 200,
        "GET /api/documents with the token answered {}",
        r.status
    );
    let via_route = need(r.json_body(), "the document list")?;
    ensure!(
        via_tool == via_route,
        "list_documents answered {via_tool} and the route {via_route}"
    );
    ensure!(
        via_tool.to_string().contains(&s.doc),
        "list_documents lacks the scene's document"
    );
    let text = String::from_utf8(fx::work()).unwrap_or_default();
    let made = mcp::call_json(
        &mut s.agent,
        "create_document",
        json!({"title": "made over mcp", "content": text}),
    )?;
    let id = need(
        made.get("id").map(|i| {
            i.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| i.to_string())
        }),
        "an id from create_document",
    )?;
    let e = element(&mut s.agent, &id, "p1", "group1")?;
    ensure!(
        str_of(&e, "kind") == "shape",
        "the created document lacks the content given"
    );
    let r = s.agent.get(&format!("/api/documents/{id}/meta"));
    let title = r.json_body().map(|v| str_of(&v, "title").to_owned());
    ensure!(
        title.as_deref() == Some("made over mcp"),
        "the created document's title is {title:?} (meta answered {})",
        r.status
    );
    let blank = mcp::call_json(
        &mut s.agent,
        "create_document",
        json!({"title": "blank over mcp"}),
    )?;
    let id = need(
        blank.get("id").map(|i| {
            i.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| i.to_string())
        }),
        "an id from create_document without content",
    )?;
    let pages = mcp::call_json(&mut s.agent, "list_pages", json!({"document": id}))?;
    ensure!(
        pages.as_array().is_some_and(|a| !a.is_empty()),
        "a document created without content has pages {pages}"
    );
    Ok(())
}

fn reads(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 reads", &fx::basic())?;
    let schemas = Schemas::read(&mut s.agent)?;
    let doc = s.doc.clone();
    // list_pages
    let via_tool = mcp::call_json(&mut s.agent, "list_pages", json!({"document": doc}))?;
    let via_route = need(
        s.agent
            .get(&format!("/api/documents/{doc}/pages"))
            .json_body(),
        "pages",
    )?;
    ensure!(
        via_tool == via_route,
        "list_pages answered {via_tool} and the route {via_route}"
    );
    // read_outline: page defaults to @1.
    for (args, page) in [
        (json!({"document": doc}), "@1"),
        (json!({"document": doc, "page": "p2"}), "p2"),
        (json!({"document": doc, "page": "@3"}), "p3"),
    ] {
        let t = mcp::call_text(&mut s.agent, "read_outline", args)?;
        let r = s.agent.get(&page_path(&doc, page, "outline"));
        let st = need(
            r.header("x-diagrove-state").map(str::to_owned),
            "the outline's state",
        )?;
        let body = r.text_body();
        let want = format!("state {st}\n{body}");
        ensure!(
            t.trim_end_matches('\n') == want.trim_end_matches('\n'),
            "read_outline of {page} answered {t:?} (expected a line `state <state>` and then the outline: {want:?})"
        );
    }
    // read_elements
    let via_tool = mcp::call_json(&mut s.agent, "read_elements", json!({"document": doc}))?;
    let via_route = need(
        s.agent.get(&page_path(&doc, "@1", "elements")).json_body(),
        "elements",
    )?;
    ensure!(
        via_tool == via_route,
        "read_elements answered {via_tool} and the route {via_route}"
    );
    let via_tool = mcp::call_json(
        &mut s.agent,
        "read_elements",
        json!({"document": doc, "page": "p1", "ids": schemas.ids("read_elements", &["b", "a"])}),
    )?;
    let via_route = need(
        s.agent
            .get(&format!("{}?ids=b,a", page_path(&doc, "p1", "elements")))
            .json_body(),
        "elements with ids",
    )?;
    ensure!(
        via_tool == via_route,
        "read_elements with ids answered {via_tool} and the route {via_route}"
    );
    let via_tool = mcp::call_json(
        &mut s.agent,
        "read_elements",
        json!({"document": doc, "page": "@2"}),
    )?;
    ensure!(
        via_tool["page"]["key"] == json!("p2"),
        "read_elements of @2 answered page {}",
        via_tool["page"]
    );
    Ok(())
}

fn picture(
    b: &mut diagrove_authjudge::judge::Browser,
    name: &str,
    args: Value,
) -> Result<(u32, u32), Fail> {
    let r = mcp::call(b, name, args)?;
    ensure!(
        !mcp::is_error(&r),
        "the tool {name} answered an error: {}",
        mcp::text(&r).unwrap_or_default()
    );
    let (bytes, mime) = need(
        mcp::image(&r),
        &format!("an image content block from {name}: {:.300}", r.to_string()),
    )?;
    ensure!(
        mime == "image/png",
        "the image block of {name} has mimeType {mime:?}"
    );
    need(
        png_size(&bytes),
        &format!("a PNG in the image block of {name}"),
    )
}

fn route_png(b: &mut diagrove_authjudge::judge::Browser, path: &str) -> Result<(u32, u32), Fail> {
    let r = b.get(path);
    ensure!(
        r.status == 200,
        "GET {path} answered {} {}",
        r.status,
        short(&r)
    );
    need(png_size(&r.body), "a PNG from the route")
}

fn view(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 view", &fx::basic())?;
    let schemas = Schemas::read(&mut s.agent)?;
    let doc = s.doc.clone();
    let image = |page: &str, q: &str| format!("{}?format=png{q}", page_path(&doc, page, "image"));
    let got = picture(&mut s.agent, "view_page", json!({"document": doc}))?;
    let want = route_png(&mut s.agent, &image("@1", ""))?;
    ensure!(
        got == want,
        "view_page answered a picture of {got:?} and the route of {want:?}"
    );
    let got = picture(
        &mut s.agent,
        "view_page",
        json!({"document": doc, "page": "p2", "scale": 2}),
    )?;
    let want = route_png(&mut s.agent, &image("p2", "&scale=2"))?;
    ensure!(
        got == want,
        "view_page at scale 2 answered {got:?} and the route {want:?}"
    );
    let got = picture(
        &mut s.agent,
        "view_page",
        json!({"document": doc, "page": "p1", "ids": schemas.ids("view_page", &["a"])}),
    )?;
    let want = route_png(&mut s.agent, &image("p1", "&ids=a"))?;
    ensure!(
        got == want,
        "view_page with ids answered {got:?} and the route {want:?}"
    );
    let got = picture(
        &mut s.agent,
        "view_page",
        json!({"document": doc, "page": "p1", "region": schemas.region("view_page", (0.0, 0.0, 210.0, 90.0))}),
    )?;
    let want = route_png(&mut s.agent, &image("p1", "&region=0,0,210,90"))?;
    ensure!(
        got == want,
        "view_page with a region answered {got:?} and the route {want:?}"
    );
    Ok(())
}

fn apply(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 apply", &fx::work())?;
    let doc = s.doc.clone();
    let st = super::state(&mut s.agent, &doc)?;
    let answer = mcp::call_json(
        &mut s.agent,
        "apply_operations",
        json!({"document": doc, "if_state": st, "ops": [
            fx::op_shape("p1", "viamcp", "1", "Over MCP", "whiteSpace=wrap;html=1;", (600.0, 40.0, 100.0, 50.0)),
            fx::op_label("p1", "a", "renamed over mcp"),
            {"Layout": {"page": "p1", "ids": ["a", "b", "c"], "algorithm": "grid"}},
        ]}),
    )?;
    ensure!(
        super::created(&answer, 0).as_deref() == Some("viamcp"),
        "apply_operations answered created {}",
        answer["created"]
    );
    let got = super::changed(&answer);
    ensure!(
        got.contains(&"viamcp".to_owned()) && got.contains(&"a".to_owned()),
        "apply_operations answered changed {got:?}"
    );
    let live = super::state(&mut s.agent, &doc)?;
    ensure!(
        answer["state"] == json!(live),
        "apply_operations answered state {} and the route {live}",
        answer["state"]
    );
    ensure!(
        str_of(&element(&mut s.agent, &doc, "p1", "a")?, "label") == "renamed over mcp",
        "the route does not show the batch applied over MCP"
    );
    let v = mcp::call_refused(
        &mut s.agent,
        "apply_operations",
        json!({"document": doc, "if_state": st, "ops": [fx::op_label("p1", "a", "stale")]}),
        "conflict",
    )?;
    ensure!(
        v.get("message").is_some(),
        "the refusal has no message: {v}"
    );
    Ok(())
}

fn export(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 export", &fx::basic())?;
    let doc = s.doc.clone();
    let t = mcp::call_text(
        &mut s.agent,
        "export_document",
        json!({"document": doc, "format": "drawio"}),
    )?;
    let d = diagrove_compat_drawio::import(t.as_bytes())
        .map_err(|e| Fail::Mismatch(format!("export_document as drawio does not import: {e:?}")))?
        .document;
    ensure!(
        d.pages.len() == 3 && d.pages[0].get("a").is_some(),
        "export_document as drawio is not the document"
    );
    let t = mcp::call_text(
        &mut s.agent,
        "export_document",
        json!({"document": doc, "format": "svg", "page": "p2"}),
    )?;
    let parsed = roxmltree::Document::parse(&t)
        .map_err(|e| Fail::Mismatch(format!("export_document as svg is not XML: {e}")))?;
    ensure!(
        parsed.root_element().tag_name().name() == "svg",
        "export_document as svg has the root {:?}",
        parsed.root_element().tag_name().name()
    );
    let got = picture(
        &mut s.agent,
        "export_document",
        json!({"document": doc, "format": "png", "page": "@2"}),
    )?;
    let want = route_png(
        &mut s.agent,
        &format!("/api/documents/{doc}/export?format=png&page=@2"),
    )?;
    ensure!(
        got == want,
        "export_document as png answered {got:?} and the route {want:?}"
    );
    let got = picture(
        &mut s.agent,
        "export_document",
        json!({"document": doc, "format": "png"}),
    )?;
    let want = route_png(
        &mut s.agent,
        &format!("/api/documents/{doc}/export?format=png"),
    )?;
    ensure!(
        got == want,
        "export_document as png without a page answered {got:?} and the route {want:?}"
    );
    Ok(())
}

fn errors(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 errors", &fx::work())?;
    let doc = s.doc.clone();
    // A refused operation: the route's body, with `op` and `code`.
    let list = json!([
        fx::op_label("p1", "a", "fine"),
        fx::op_label("p1", "ghost", "x")
    ]);
    let v = mcp::call_refused(
        &mut s.agent,
        "apply_operations",
        json!({"document": doc, "ops": list}),
        "invalid",
    )?;
    let r = ops(&mut s.agent, &doc, list);
    let route = need(r.json_body(), "the route's refusal")?;
    ensure!(
        v["op"] == route["op"]
            && v["code"] == route["code"]
            && v["op"] == json!(1)
            && v["code"] == json!("no_element"),
        "the tool's refusal is {v} and the route's {route}"
    );
    ensure!(
        str_of(&element(&mut s.agent, &doc, "p1", "a")?, "label") == "Start",
        "a batch refused over MCP was applied in part"
    );
    mcp::call_refused(
        &mut s.agent,
        "apply_operations",
        json!({"document": doc, "ops": []}),
        "invalid",
    )?;
    mcp::call_refused(
        &mut s.agent,
        "list_pages",
        json!({"document": "no-such-document"}),
        "not_found",
    )?;
    mcp::call_refused(
        &mut s.agent,
        "read_outline",
        json!({"document": doc, "page": "@9"}),
        "not_found",
    )?;
    mcp::call_refused(
        &mut s.agent,
        "read_elements",
        json!({"document": doc, "page": "nope"}),
        "not_found",
    )?;
    mcp::call_refused(
        &mut s.agent,
        "view_page",
        json!({"document": doc, "scale": 9}),
        "invalid",
    )?;
    mcp::call_refused(
        &mut s.agent,
        "export_document",
        json!({"document": doc, "format": "pdf"}),
        "invalid",
    )?;
    ensure!(
        mcp::refused_somehow(&mut s.agent, "no_such_tool", json!({}))?,
        "a call of a tool the server does not have was answered as a success"
    );
    Ok(())
}

fn auth(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g7 auth", &fx::basic())?;
    let init = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"});
    // No credentials at all.
    let mut nobody = ctx.sync.auth.browser();
    mcp::expect_challenge(&mcp::post(&mut nobody, &init), "no credentials")?;
    let r = nobody.get("/mcp");
    mcp::expect_challenge(&r, "GET without credentials")?;
    // A session cookie is not accepted, though the same session reads the API.
    let mut owner = s.owner.b.clone();
    ensure!(
        owner.get(&format!("/api/documents/{}/pages", s.doc)).status == 200,
        "setup: the owner's session does not read its document"
    );
    mcp::expect_challenge(&mcp::post(&mut owner, &init), "a session cookie")?;
    // A token that never was, and one that was revoked.
    let mut forged = ctx.agent("dgv_not-a-token-the-server-ever-issued");
    mcp::expect_challenge(&mcp::post(&mut forged, &init), "a token never issued")?;
    let (id, token) = ctx.sync.token(&mut s.owner, "edit", None, None)?;
    let mut b = ctx.agent(&token);
    ensure!(
        !mcp::tools(&mut b)?.is_empty(),
        "setup: a fresh token does not list tools"
    );
    let r = s.owner.b.delete(&format!("/api/tokens/{id}"));
    ensure!(
        r.status == 204 || r.status == 200,
        "setup: revoking a token answered {}",
        r.status
    );
    mcp::expect_challenge(&mcp::post(&mut b, &init), "a revoked token")?;
    // The scene's own token still works.
    ensure!(
        !mcp::tools(&mut s.agent)?.is_empty(),
        "the valid token lists no tools"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G7", area, name, cites, run);
    const EACH: &str =
        "09 MCP: Each tool is one route above with the same permissions, limits and errors";
    vec![
        c("protocol", "initialize: revision 2025-06-18, tools and nothing else, no session id", "09 MCP: protocol revision `2025-06-18`, stateless ... It offers tools and nothing else", handshake),
        c("protocol", "stateless: a request needs no initialize and no session id", "09 MCP: stateless (no session id is required and none is issued)", stateless),
        c("tools", "the tool list: the eight tools, each with a description and an argument schema", "09 MCP: Every tool has a JSON Schema for its arguments", tool_list),
        c("tools", "list_documents and create_document against the routes of 08", EACH, documents),
        c("tools", "list_pages, read_outline (with its state line) and read_elements against their routes", "09 MCP: the outline as text, preceded by a line `state <state>`", reads),
        c("tools", "view_page answers an image block, the size the image route gives", "09 MCP: `view_page` ... an image content block", view),
        c("tools", "apply_operations applies a batch as the route does, if_state included", EACH, apply),
        c("tools", "export_document: text for drawio and svg, an image block for png", "09 MCP: text for `drawio` and `svg`, an image block for `png`", export),
        c("errors", "a refusal is a tool result with isError true and the route's JSON error body", "09 MCP: a refusal is a tool result with `isError: true` whose text is the route's JSON error body", errors),
        c("auth", "bearer only: no token, a session cookie or a dead token is 401 with WWW-Authenticate: Bearer", "09 MCP: a session cookie is not accepted; without a valid token 401 with `WWW-Authenticate: Bearer`", auth),
    ]
}
