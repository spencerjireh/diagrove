//! G8: permissions (12-evals row A3). Every agent route and MCP tool, as
//! owner, editor, viewer, commenter and stranger, with `read` and `edit`
//! tokens for all documents and for listed ones, with dead tokens and a
//! disabled user, and "Not found and not allowed" as 08 says.

use std::time::Duration;

use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::{Browser, User};
use diagrove_replica::{ElementInit, Op, Place};
use serde_json::{json, Value};

use super::fixtures as fx;
use super::mcp;
use super::{
    case, element, ensure, expect_error, need, ops, page_path, short, str_of, Case, Check, Ctx,
    Fail, PATIENCE,
};

/// The read routes of the contract, for a document.
fn reads(doc: &str) -> Vec<(&'static str, String)> {
    vec![
        ("pages", format!("/api/documents/{doc}/pages")),
        ("outline", page_path(doc, "@1", "outline")),
        ("elements", page_path(doc, "@1", "elements")),
        ("image", page_path(doc, "@1", "image")),
        (
            "image as svg",
            format!("{}?format=svg", page_path(doc, "@1", "image")),
        ),
        (
            "export",
            format!("/api/documents/{doc}/export?format=drawio"),
        ),
        (
            "export as png",
            format!("/api/documents/{doc}/export?format=png"),
        ),
    ]
}

fn write(b: &mut Browser, doc: &str, label: &str) -> Response {
    ops(b, doc, json!([fx::op_label("@1", "a", label)]))
}

fn may_read(b: &mut Browser, doc: &str, who: &str) -> Check {
    for (what, path) in reads(doc) {
        let r = b.get(&path);
        ensure!(
            r.status == 200,
            "{who}: GET {what} answered {} {} (expected 200)",
            r.status,
            short(&r)
        );
    }
    Ok(())
}

fn may_write(b: &mut Browser, doc: &str, who: &str) -> Check {
    let r = write(b, doc, who);
    ensure!(
        r.status == 200,
        "{who}: a batch answered {} {} (expected 200)",
        r.status,
        short(&r)
    );
    Ok(())
}

/// Every read route and the batch answer this error.
fn all_refused(b: &mut Browser, doc: &str, who: &str, status: u16, code: &str) -> Check {
    for (what, path) in reads(doc) {
        expect_error(&b.get(&path), status, code, &format!("{who}: GET {what}"))?;
    }
    expect_error(
        &write(b, doc, "refused"),
        status,
        code,
        &format!("{who}: a batch"),
    )
}

/// The batch is 403 `forbidden`, and nothing is applied.
fn may_not_write(ctx: &Ctx, b: &mut Browser, owner: &mut User, doc: &str, who: &str) -> Check {
    let before = label(owner, doc)?;
    expect_error(
        &write(b, doc, "should not land"),
        403,
        "forbidden",
        &format!("{who}: a batch"),
    )?;
    let after = label(owner, doc)?;
    ensure!(
        after == before,
        "{who}: the refused batch was applied (the label is {after:?})"
    );
    let _ = ctx;
    Ok(())
}

fn label(owner: &mut User, doc: &str) -> Result<String, Fail> {
    Ok(str_of(&element(&mut owner.b, doc, "@1", "a")?, "label").to_owned())
}

struct Cast {
    owner: User,
    doc: String,
}

fn cast(ctx: &Ctx, what: &str) -> Result<Cast, Fail> {
    let mut owner = ctx.sync.user(what)?;
    let doc = ctx.create(&mut owner, what, &fx::basic())?;
    Ok(Cast { owner, doc })
}

fn granted(ctx: &Ctx, c: &mut Cast, what: &str, role: &str) -> Result<User, Fail> {
    let u = ctx.sync.user(what)?;
    ctx.sync.grant(&mut c.owner, &c.doc, &u, role)?;
    Ok(u)
}

fn writers(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 writers")?;
    let mut editor = granted(ctx, &mut c, "g8 editor", "editor")?;
    may_read(&mut c.owner.b, &c.doc, "the owner")?;
    may_write(&mut c.owner.b, &c.doc, "the owner")?;
    may_read(&mut editor.b, &c.doc, "an editor")?;
    may_write(&mut editor.b, &c.doc, "an editor")?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "an editor",
        "the editor's batch did not land"
    );
    Ok(())
}

fn readers(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 readers")?;
    for role in ["viewer", "commenter"] {
        let mut u = granted(ctx, &mut c, &format!("g8 {role}"), role)?;
        may_read(&mut u.b, &c.doc, &format!("a {role}"))?;
        may_not_write(ctx, &mut u.b, &mut c.owner, &c.doc, &format!("a {role}"))?;
    }
    Ok(())
}

fn stranger(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 stranger")?;
    let mut other = ctx.sync.user("g8 the stranger")?;
    all_refused(&mut other.b, &c.doc, "a stranger", 404, "not_found")?;
    // The same answer as for a document that does not exist.
    let there = other.b.get(&format!("/api/documents/{}/pages", c.doc));
    let nowhere = other.b.get("/api/documents/no-such-document-0000/pages");
    expect_error(&nowhere, 404, "not_found", "a document that does not exist")?;
    ensure!(
        there.json_body().map(|v| v["error"].clone())
            == nowhere.json_body().map(|v| v["error"].clone()),
        "a document without access and one that does not exist answer differently"
    );
    all_refused(
        &mut c.owner.b,
        "no-such-document-0000",
        "the owner, on a document that does not exist",
        404,
        "not_found",
    )?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "A",
        "a stranger's batch was applied"
    );
    // Access removed: the editor is a stranger again.
    let mut editor = ctx.sync.user("g8 former editor")?;
    let grant = ctx.sync.grant(&mut c.owner, &c.doc, &editor, "editor")?;
    may_write(&mut editor.b, &c.doc, "an editor")?;
    let (_, token) = ctx.sync.token(&mut editor, "edit", None, None)?;
    let r = c
        .owner
        .b
        .delete(&format!("/api/documents/{}/grants/{grant}", c.doc));
    ensure!(
        r.status == 204 || r.status == 200,
        "setup: removing a grant answered {}",
        r.status
    );
    all_refused(
        &mut editor.b,
        &c.doc,
        "an editor whose grant was removed",
        404,
        "not_found",
    )?;
    all_refused(
        &mut ctx.agent(&token),
        &c.doc,
        "the token of an editor whose grant was removed",
        404,
        "not_found",
    )
}

fn signed_out(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 signed out")?;
    let mut nobody = ctx.sync.auth.browser();
    all_refused(
        &mut nobody,
        &c.doc,
        "a caller without session or token",
        401,
        "unauthenticated",
    )?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "A",
        "a signed-out batch was applied"
    );
    Ok(())
}

fn csrf(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 csrf")?;
    let mut bare = c.owner.b.clone();
    bare.send_csrf = false;
    expect_error(
        &write(&mut bare, &c.doc, "no csrf"),
        403,
        "csrf",
        "a session's batch without the CSRF header",
    )?;
    let mut wrong = c.owner.b.clone();
    wrong.csrf = Some("not-the-csrf-value".into());
    expect_error(
        &write(&mut wrong, &c.doc, "wrong csrf"),
        403,
        "csrf",
        "a session's batch with a wrong CSRF value",
    )?;
    let mut elsewhere = c.owner.b.clone();
    elsewhere.origin = Some("https://elsewhere.example".into());
    expect_error(
        &write(&mut elsewhere, &c.doc, "wrong origin"),
        403,
        "csrf",
        "a session's batch from another origin",
    )?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "A",
        "a batch without CSRF was applied"
    );
    // CSRF comes before the route's own checks (08 "Conventions").
    let viewer = granted(ctx, &mut c, "g8 csrf viewer", "viewer")?;
    let mut bare = viewer.b.clone();
    bare.send_csrf = false;
    expect_error(
        &write(&mut bare, &c.doc, "no csrf"),
        403,
        "csrf",
        "a viewer's batch without the CSRF header",
    )?;
    // A token needs none.
    let (_, token) = ctx.sync.token(&mut c.owner, "edit", None, None)?;
    may_write(
        &mut ctx.agent(&token),
        &c.doc,
        "an edit token, which sends no CSRF header",
    )
}

fn edit_token(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 edit token")?;
    let (_, token) = ctx.sync.token(&mut c.owner, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "the owner's edit token")?;
    may_write(&mut agent, &c.doc, "the owner's edit token")?;
    // The token reaches what its user reaches, with its user's role.
    let mut editor = granted(ctx, &mut c, "g8 token editor", "editor")?;
    let (_, token) = ctx.sync.token(&mut editor, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "an editor's edit token")?;
    may_write(&mut agent, &c.doc, "an editor's edit token")?;
    let mut viewer = granted(ctx, &mut c, "g8 token viewer", "viewer")?;
    let (_, token) = ctx.sync.token(&mut viewer, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "a viewer's edit token")?;
    may_not_write(
        ctx,
        &mut agent,
        &mut c.owner,
        &c.doc,
        "a viewer's edit token",
    )?;
    let mut other = ctx.sync.user("g8 token stranger")?;
    let (_, token) = ctx.sync.token(&mut other, "edit", None, None)?;
    all_refused(
        &mut ctx.agent(&token),
        &c.doc,
        "a stranger's edit token",
        404,
        "not_found",
    )
}

fn read_token(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 read token")?;
    let (_, token) = ctx.sync.token(&mut c.owner, "read", None, None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "the owner's read token")?;
    may_not_write(
        ctx,
        &mut agent,
        &mut c.owner,
        &c.doc,
        "the owner's read token",
    )?;
    let mut editor = granted(ctx, &mut c, "g8 read token editor", "editor")?;
    let (_, token) = ctx.sync.token(&mut editor, "read", None, None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "an editor's read token")?;
    may_not_write(
        ctx,
        &mut agent,
        &mut c.owner,
        &c.doc,
        "an editor's read token",
    )
}

fn listed_tokens(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 listed")?;
    let other = ctx.create(&mut c.owner, "g8 not listed", &fx::basic())?;
    let (_, token) = ctx
        .sync
        .token(&mut c.owner, "edit", Some(vec![c.doc.clone()]), None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "an edit token that lists the document")?;
    may_write(&mut agent, &c.doc, "an edit token that lists the document")?;
    all_refused(
        &mut agent,
        &other,
        "an edit token, on a document it does not list",
        404,
        "not_found",
    )?;
    ensure!(
        label(&mut c.owner, &other)? == "A",
        "a token wrote a document that is not in its `documents`"
    );
    let (_, token) = ctx
        .sync
        .token(&mut c.owner, "read", Some(vec![c.doc.clone()]), None)?;
    let mut agent = ctx.agent(&token);
    may_read(&mut agent, &c.doc, "a read token that lists the document")?;
    may_not_write(
        ctx,
        &mut agent,
        &mut c.owner,
        &c.doc,
        "a read token that lists the document",
    )?;
    all_refused(
        &mut agent,
        &other,
        "a read token, on a document it does not list",
        404,
        "not_found",
    )
}

fn dead_tokens(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 dead tokens")?;
    let (id, token) = ctx.sync.token(&mut c.owner, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    may_write(&mut agent, &c.doc, "a fresh token")?;
    let r = c.owner.b.delete(&format!("/api/tokens/{id}"));
    ensure!(
        r.status == 204 || r.status == 200,
        "setup: revoking a token answered {}",
        r.status
    );
    all_refused(
        &mut agent,
        &c.doc,
        "a revoked token",
        401,
        "unauthenticated",
    )?;
    let (_, token) = ctx.sync.token(&mut c.owner, "edit", None, Some(600))?;
    let mut agent = ctx.agent(&token);
    may_write(&mut agent, &c.doc, "a token before its expiry")?;
    ctx.sync.advance(601)?;
    all_refused(
        &mut agent,
        &c.doc,
        "an expired token",
        401,
        "unauthenticated",
    )?;
    all_refused(
        &mut ctx.agent("dgv_never-issued-by-this-server"),
        &c.doc,
        "an unknown token",
        401,
        "unauthenticated",
    )?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "a token before its expiry",
        "a dead token's batch was applied"
    );
    Ok(())
}

fn disabled(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 disabled")?;
    let mut editor = granted(ctx, &mut c, "g8 disabled editor", "editor")?;
    let own = ctx.create(&mut editor, "g8 disabled own", &fx::basic())?;
    let (_, token) = ctx.sync.token(&mut editor, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    may_write(&mut agent, &c.doc, "an editor's token")?;
    ctx.sync.auth.disable(&editor.id)?;
    all_refused(
        &mut agent,
        &c.doc,
        "the token of a disabled user",
        403,
        "disabled",
    )?;
    all_refused(
        &mut agent,
        &own,
        "the token of a disabled user, on its own document",
        403,
        "disabled",
    )?;
    ensure!(
        label(&mut c.owner, &c.doc)? == "an editor's token",
        "the batch of a disabled user's token was applied"
    );
    Ok(())
}

fn over_mcp(ctx: &Ctx) -> Check {
    let mut c = cast(ctx, "g8 mcp")?;
    let doc = c.doc.clone();
    let apply = |label: &str| json!({"document": doc, "ops": [fx::op_label("@1", "a", label)]});
    let read_tools: [(&str, Value); 5] = [
        ("list_pages", json!({"document": doc})),
        ("read_outline", json!({"document": doc})),
        ("read_elements", json!({"document": doc})),
        ("view_page", json!({"document": doc})),
        (
            "export_document",
            json!({"document": doc, "format": "drawio"}),
        ),
    ];
    // A read token: every read tool, no batch.
    let (_, token) = ctx.sync.token(&mut c.owner, "read", None, None)?;
    let mut b = ctx.agent(&token);
    for (name, args) in &read_tools {
        let r = mcp::call(&mut b, name, args.clone())?;
        ensure!(
            !mcp::is_error(&r),
            "a read token: the tool {name} answered an error: {:?}",
            mcp::text(&r)
        );
    }
    mcp::call_refused(
        &mut b,
        "apply_operations",
        apply("by a read token"),
        "forbidden",
    )?;
    // A viewer's edit token: reads, no batch.
    let mut viewer = granted(ctx, &mut c, "g8 mcp viewer", "viewer")?;
    let (_, token) = ctx.sync.token(&mut viewer, "edit", None, None)?;
    let mut b = ctx.agent(&token);
    let r = mcp::call(&mut b, "read_outline", json!({"document": doc}))?;
    ensure!(
        !mcp::is_error(&r),
        "a viewer's token: read_outline answered an error"
    );
    mcp::call_refused(
        &mut b,
        "apply_operations",
        apply("by a viewer's token"),
        "forbidden",
    )?;
    // A stranger's token and a token that does not list the document: 404.
    let mut other = ctx.sync.user("g8 mcp stranger")?;
    let (_, strange) = ctx.sync.token(&mut other, "edit", None, None)?;
    let elsewhere = ctx.create(&mut c.owner, "g8 mcp elsewhere", &fx::basic())?;
    let (_, narrow) = ctx
        .sync
        .token(&mut c.owner, "edit", Some(vec![elsewhere]), None)?;
    for (who, token) in [
        ("a stranger's token", strange),
        ("a token that does not list the document", narrow),
    ] {
        let mut b = ctx.agent(&token);
        for (name, args) in &read_tools {
            mcp::call_refused(&mut b, name, args.clone(), "not_found").map_err(|e| match e {
                Fail::Mismatch(m) => Fail::Mismatch(format!("{who}: {m}")),
                e => e,
            })?;
        }
        mcp::call_refused(
            &mut b,
            "apply_operations",
            apply("by a stranger"),
            "not_found",
        )?;
        let docs = mcp::call_json(&mut b, "list_documents", json!({}))?;
        ensure!(
            !docs.to_string().contains(&doc),
            "{who}: list_documents shows the document"
        );
    }
    ensure!(
        label(&mut c.owner, &doc)? == "A",
        "a batch refused over MCP was applied"
    );
    // An edit token writes.
    let (_, token) = ctx
        .sync
        .token(&mut c.owner, "edit", Some(vec![doc.clone()]), None)?;
    let mut b = ctx.agent(&token);
    mcp::call_json(&mut b, "apply_operations", apply("by an edit token"))?;
    ensure!(
        label(&mut c.owner, &doc)? == "by an edit token",
        "an edit token's batch over MCP did not land"
    );
    // A disabled user's token: no tool works (401 or 403 `disabled`: the
    // contract names the 401 for "without a valid token" and 08 the 403).
    let mut gone = granted(ctx, &mut c, "g8 mcp disabled", "editor")?;
    let (_, token) = ctx.sync.token(&mut gone, "edit", None, None)?;
    ctx.sync.auth.disable(&gone.id)?;
    let mut b = ctx.agent(&token);
    let r = mcp::post(
        &mut b,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "apply_operations", "arguments": apply("by a disabled user")}}),
    );
    let refused = r.status == 401
        || (r.status == 403 && r.error_code().as_deref() == Some("disabled"))
        || (r.status == 200
            && mcp::answer(&r, 7)
                .is_some_and(|m| mcp::is_error(&m["result"]) || m.get("error").is_some()));
    ensure!(
        refused,
        "a disabled user's token over MCP answered {} {}",
        r.status,
        short(&r)
    );
    ensure!(
        label(&mut c.owner, &doc)? == "by an edit token",
        "a disabled user's batch over MCP landed"
    );
    Ok(())
}

fn rate(ctx: &Ctx) -> Check {
    if ctx.opts.rate_attempts == 0 {
        return Err(Fail::Skip("--rate-attempts 0".into()));
    }
    let mut c = cast(ctx, "g8 rate")?;
    let (_, token) = ctx.sync.token(&mut c.owner, "edit", None, None)?;
    let mut agent = ctx.agent(&token);
    let mut limited = None;
    let mut applied = 0;
    for i in 0..ctx.opts.rate_attempts {
        let r = write(&mut agent, &c.doc, &format!("batch {i}"));
        match r.status {
            200 => applied = i + 1,
            _ => {
                limited = Some(r);
                break;
            }
        }
    }
    let r = need(
        limited,
        &format!(
            "a 429 within {} batches (each counts as one save)",
            ctx.opts.rate_attempts
        ),
    )?;
    expect_error(&r, 429, "rate_limited", "a batch over the save rate")?;
    ensure!(
        r.header("retry-after").is_some(),
        "the 429 has no Retry-After"
    );
    ensure!(applied > 0, "the first batch was already limited");
    ensure!(
        label(&mut c.owner, &c.doc)? == format!("batch {}", applied - 1),
        "the limited batch was applied"
    );
    // The user's bucket: another token of the user and its session share it.
    let (_, second) = ctx.sync.token(&mut c.owner, "edit", None, None)?;
    let r = write(&mut ctx.agent(&second), &c.doc, "second token");
    expect_error(
        &r,
        429,
        "rate_limited",
        "a batch with another token of the limited user",
    )?;
    let r = write(&mut c.owner.b, &c.doc, "session");
    expect_error(
        &r,
        429,
        "rate_limited",
        "a batch with the limited user's session",
    )?;
    // Reads are not saves, and another user is not limited.
    ensure!(
        agent.get(&page_path(&c.doc, "@1", "outline")).status == 200,
        "a read was limited with the saves"
    );
    let mut editor = granted(ctx, &mut c, "g8 rate editor", "editor")?;
    may_write(&mut editor.b, &c.doc, "another user")
}

fn read_only(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g8 read-only", &fx::basic())?;
    // A socket takes the document over 10 MB of sealed text: eleven shapes
    // with labels of 1,000,000 characters (each within V6).
    let mut w = ctx
        .sync
        .connect("filler", ctx.sync.ep_session(&s.owner, &s.doc))?;
    for i in 0..11 {
        let ok = w.edit(vec![Op::CreateElement {
            page: "p1".into(),
            id: Some(format!("big{i}")),
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(ElementInit::shape(
                "whiteSpace=wrap;",
                &"x".repeat(1_000_000),
                diagrove_geom::Rect::new(40.0, 400.0 + 10.0 * f64::from(i), 80.0, 40.0),
            )),
        }]);
        ensure!(ok, "setup: the socket could not edit");
        ensure!(
            w.settle(PATIENCE * 4),
            "setup: the socket's update {i} was not answered"
        );
    }
    let rejected = w
        .sent
        .iter()
        .filter(|x| {
            !matches!(
                x.answer,
                Some((diagrove_syncjudge::client::Answer::Ack(_), _))
            )
        })
        .count();
    ensure!(
        rejected == 0,
        "setup: {rejected} of the socket's updates were not acknowledged"
    );
    w.close();
    std::thread::sleep(Duration::from_millis(200));
    // Sealing finds the text over the limit (08 "Limits").
    let versions = ctx.sync.versions(&mut s.owner, &s.doc)?;
    let size = versions
        .first()
        .and_then(|v| v["size"].as_u64())
        .unwrap_or(0);
    ensure!(
        size > 10 * 1024 * 1024,
        "setup: the sealed version has {size} bytes (expected over 10 MB)"
    );
    let r = write(&mut s.agent, &s.doc, "into a read-only document");
    expect_error(
        &r,
        403,
        "forbidden",
        "a batch on a document that is read-only for its size",
    )?;
    let r = write(&mut s.owner.b, &s.doc, "into a read-only document");
    expect_error(
        &r,
        403,
        "forbidden",
        "the owner's batch on a document that is read-only for its size",
    )?;
    let r = s.agent.get(&page_path(&s.doc, "@1", "outline"));
    ensure!(
        r.status == 200,
        "a read-only document's outline answered {}",
        r.status
    );
    ensure!(
        r.text_body().contains("shape a \"A\" rect"),
        "a batch landed in a read-only document"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G8", area, name, cites, run);
    const WHO: &str = "09 Pages: Who (viewer and up; editor and up, session or `edit` token)";
    vec![
        c("roles", "the owner and an editor read every route and apply batches", WHO, writers),
        c("roles", "a viewer and a commenter read every route; their batch is 403 forbidden", "09 Batch: A viewer, a commenter or a `read` token gets 403 `forbidden`", readers),
        c("roles", "a stranger gets 404 on every route, as for a document that does not exist", "08 Roles and sharing: Not found and not allowed answer the same (404)", stranger),
        c("roles", "a caller without session or token gets 401 on every route", "08 HTTP API contract: no session gives 401", signed_out),
        c("roles", "a session's batch needs the CSRF header and the Origin; a token's does not", "09: CSRF for sessions; 08: the CSRF header and `Origin` give 403 `csrf`", csrf),
        c("tokens", "an edit token reads and writes with its user's role on the document", "09: a token needs the document in its `documents` and, for writes, scope `edit`", edit_token),
        c("tokens", "a read token reads every route; its batch is 403 forbidden", "09 Batch: A viewer, a commenter or a `read` token gets 403 `forbidden`", read_token),
        c("tokens", "a token limited to listed documents gets 404 on any other", "09: a token needs the document in its `documents`", listed_tokens),
        c("tokens", "revoked, expired and unknown tokens get 401 on every route", "08 Conventions: a revoked, expired or unknown token gives 401 `unauthenticated`", dead_tokens),
        c("tokens", "the token of a disabled user gets 403 disabled on every route", "08 Conventions: a token whose user is disabled gives 403 `disabled`", disabled),
        c("mcp", "the MCP tools refuse what their routes refuse, for each kind of token", "09 MCP: Each tool is one route above with the same permissions, limits and errors", over_mcp),
        c("limits", "each batch counts as one save: over the rate is 429 with Retry-After, per user", "09 Batch: Rate: each batch counts as one save in the buckets of 08 \"Limits\"", rate),
        c("limits", "a document that is read-only for its size refuses every batch with 403 forbidden", "09 Batch: a document that is read-only for its size or quota refuses every batch with 403 `forbidden`", read_only),
    ]
}
