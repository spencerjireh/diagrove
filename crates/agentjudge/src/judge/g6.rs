//! G6: live effects (09 "Live state", "Presence and attribution"), watched
//! through the sync judge's socket client.

use std::time::{Duration, Instant};

use diagrove_syncjudge::client::Client;
use diagrove_syncjudge::judge::add_shape;
use diagrove_syncjudge::proto;
use serde_json::{json, Value};

use super::fixtures::{self as fx, BOX_STYLE};
use super::{
    bounds, case, changed, element, elements, ensure, id_is, need, ops_ok, outline, state, str_of,
    Case, Check, Ctx, Fail, Scene, PATIENCE, WITHIN,
};

fn watcher(ctx: &Ctx, s: &Scene, name: &str) -> Result<Client, Fail> {
    let mut c = ctx
        .sync
        .connect(name, ctx.sync.ep_session(&s.owner, &s.doc))?;
    c.pump(Duration::from_millis(100));
    Ok(c)
}

/// Pumps until `n` more update frames than `from` arrived, at most `wait`.
fn wait_updates(c: &mut Client, from: usize, n: usize, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while c.broadcasts.len() < from + n && Instant::now() < deadline {
        c.pump(Duration::from_millis(20));
    }
    c.broadcasts.len() >= from + n
}

fn joins(c: &Client, since: Instant) -> Vec<Value> {
    c.received
        .iter()
        .filter(|r| r.at >= since && proto::ty(&r.msg) == "join")
        .map(|r| r.msg["participant"].clone())
        .collect()
}

fn one_update(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 one update", &fx::work())?;
    let mut w = watcher(ctx, &s, "watcher")?;
    let from = w.broadcasts.len();
    let sent = Instant::now();
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_shape("p1", "n1", "1", "From the agent", BOX_STYLE, (600.0, 40.0, 100.0, 50.0)),
            fx::op_shape("p1", "n2", "1", "Second", BOX_STYLE, (600.0, 140.0, 100.0, 50.0)),
            fx::op_edge("p1", Some("n3"), "1", "n1", "n2"),
            fx::op_move("p1", "a", 44.0, 48.0),
            fx::op_label("p1", "b", "relabelled"),
            {"AddPage": {"key": "p7", "name": "Seventh", "index": 9}},
        ]),
    )?;
    ensure!(
        wait_updates(&mut w, from, 1, PATIENCE),
        "a socket on the document received no update after a batch"
    );
    let took = w.broadcasts[from].at.saturating_duration_since(sent);
    ensure!(
        took <= WITHIN + Duration::from_millis(500),
        "the batch reached the socket after {} ms",
        took.as_millis()
    );
    // Anything more would be a second update for the same batch.
    w.pump(Duration::from_millis(600));
    let got = w.broadcasts.len() - from;
    ensure!(
        got == 1,
        "the batch of 6 operations reached the socket as {got} updates (expected one)"
    );
    ensure!(
        w.violations.is_empty(),
        "the server broke the protocol: {:?}",
        w.violations
    );
    // The socket's replica now holds what the routes show.
    let r = need(w.replica.as_ref(), "the watcher's replica")?;
    let page = need(r.page("p1"), "page p1 in the watcher's replica")?;
    for e in elements(&mut s.agent, &s.doc, "p1")? {
        let id = str_of(&e, "id");
        let mine = need(
            page.get(id),
            &format!("element {id} in the watcher's replica"),
        )?;
        ensure!(
            mine.label == str_of(&e, "label"),
            "the socket has label {:?} for {id} and the route {}",
            mine.label,
            e["label"]
        );
        if let (Some(g), Some(x)) = (mine.geometry.as_ref(), e["geometry"]["x"].as_f64()) {
            ensure!(
                (g.x - x).abs() < 0.01,
                "the socket has x {} for {id} and the route {x}",
                g.x
            );
        }
    }
    ensure!(
        r.page_keys().any(|k| k == "p7"),
        "the socket's replica lacks the page the batch added"
    );
    for id in changed(&answer) {
        ensure!(
            page.get(&id).is_some()
                || r.page("p2").is_some_and(|p| p.get(&id).is_some())
                || r.page("p7").is_some_and(|p| p.get(&id).is_some()),
            "changed names {id}, which the socket's replica lacks"
        );
    }
    w.close();
    Ok(())
}

fn live_reads(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 live reads", &fx::basic())?;
    let before = state(&mut s.agent, &s.doc)?;
    let mut w = watcher(ctx, &s, "editor")?;
    ensure!(
        add_shape(&mut w, Some("sock1"), "Typed in the editor"),
        "the socket could not edit"
    );
    ensure!(w.settle(PATIENCE), "the socket's update was not answered");
    let v = ctx.sync.storage(&s.doc)?;
    ensure!(
        v.get("unsealed").and_then(Value::as_bool) == Some(true),
        "setup: the socket's edit is not unsealed: {v}"
    );
    let e = element(&mut s.agent, &s.doc, "p1", "sock1")?;
    ensure!(
        str_of(&e, "label") == "Typed in the editor" && bounds(&e)?.near(10.0, 10.0, 80.0, 40.0),
        "elements shows the socket's unsealed shape as {e}"
    );
    let text = outline(&mut s.agent, &s.doc, "p1")?;
    ensure!(
        text.contains("shape sock1 \"Typed in the editor\" rect @10,10 80x40"),
        "the outline lacks the socket's unsealed shape: {text:?}"
    );
    let after = state(&mut s.agent, &s.doc)?;
    ensure!(
        after != before,
        "the state did not change with the socket's edit"
    );
    // And a batch builds on it.
    let from = w.broadcasts.len();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "sock1", "Renamed by the agent")]),
    )?;
    ensure!(
        wait_updates(&mut w, from, 1, PATIENCE),
        "the editor's socket received no update"
    );
    w.pump(Duration::from_millis(100));
    let label = w
        .replica
        .as_ref()
        .and_then(|r| r.page("p1"))
        .and_then(|p| p.get("sock1").map(|e| e.label.clone()));
    ensure!(
        label.as_deref() == Some("Renamed by the agent"),
        "the editor's replica has label {label:?} for its shape after the agent's batch"
    );
    w.close();
    Ok(())
}

fn late_socket(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 late socket", &fx::basic())?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_shape(
            "p1",
            "early",
            "1",
            "Before any socket",
            BOX_STYLE,
            (40.0, 200.0, 100.0, 50.0)
        )]),
    )?;
    let w = watcher(ctx, &s, "late")?;
    let has = w
        .replica
        .as_ref()
        .and_then(|r| r.page("p1"))
        .is_some_and(|p| {
            p.get("early")
                .is_some_and(|e| e.label == "Before any socket")
        });
    ensure!(
        has,
        "a socket opened after a batch on a document with no socket does not receive the batch's change"
    );
    Ok(())
}

fn agent_of<'a>(list: &'a [Value], token_id: &str) -> Option<&'a Value> {
    list.iter().find(|p| id_is(&p["token"]["id"], token_id))
}

fn join(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 join", &fx::work())?;
    let mut w = watcher(ctx, &s, "watcher")?;
    let since = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "first batch")]),
    )?;
    let token_id = s.token_id.clone();
    let got = w.wait_for(PATIENCE, since, |m| {
        proto::ty(m) == "join" && m["participant"]["kind"] == json!("agent")
    });
    let (msg, at) = need(got, "a `join` of kind agent after a token's first batch")?;
    ensure!(
        at.saturating_duration_since(since) <= WITHIN + Duration::from_millis(500),
        "the join came {} ms after the batch",
        at.saturating_duration_since(since).as_millis()
    );
    let p = &msg["participant"];
    ensure!(
        agent_of(std::slice::from_ref(p), &token_id).is_some(),
        "the agent participant carries token {} (expected the id {token_id} of the token that wrote)",
        p["token"]
    );
    ensure!(
        p["token"]["name"].is_string(),
        "the agent participant's token has no name: {}",
        p["token"]
    );
    ensure!(
        id_is(&p["user"]["id"], &s.owner.id),
        "the agent participant's user is {} (expected the token's user {})",
        p["user"],
        s.owner.id
    );
    ensure!(
        p["session"].as_str().is_some_and(|x| !x.is_empty()),
        "the agent participant has no session id"
    );
    ensure!(
        p["colour"].as_str() == Some(proto::colour_for(&token_id)),
        "the agent participant's colour is {} (expected {}, from the token id)",
        p["colour"],
        proto::colour_for(&token_id)
    );
    // A second batch is the same participant: no second join.
    let again = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "second batch")]),
    )?;
    w.pump(Duration::from_millis(1200));
    let more = joins(&w, again);
    ensure!(
        more.is_empty(),
        "a second batch of the same token joined again: {more:?}"
    );
    // A socket opened now finds the agent among the participants.
    let mut late = watcher(ctx, &s, "late")?;
    let listed = late
        .welcome
        .as_ref()
        .and_then(|v| v["participants"].as_array().cloned())
        .unwrap_or_default();
    ensure!(
        agent_of(&listed, &token_id).is_some_and(|p| p["kind"] == json!("agent")),
        "a socket welcomed after the batch does not list the agent among the participants: {listed:?}"
    );
    late.close();
    w.close();
    Ok(())
}

/// The latest presence known for a session: from its `presence` messages,
/// else from its `join`.
fn presence_of(c: &Client, session: &str, since: Instant) -> Option<Value> {
    c.received
        .iter()
        .rev()
        .filter(|r| r.at >= since)
        .find_map(|r| match proto::ty(&r.msg) {
            "presence" if r.msg["session"].as_str() == Some(session) => {
                Some(r.msg["presence"].clone())
            }
            "join" if r.msg["participant"]["session"].as_str() == Some(session) => {
                Some(r.msg["participant"]["presence"].clone())
            }
            _ => None,
        })
}

fn selection(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 selection", &fx::work())?;
    let mut w = watcher(ctx, &s, "watcher")?;
    let since = Instant::now();
    let answer = ops_ok(
        &mut s.agent,
        &s.doc,
        json!([
            fx::op_move("p1", "a", 50.0, 50.0),
            fx::op_label("p1", "b", "picked"),
            fx::op_shape(
                "p1",
                "fresh",
                "1",
                "Fresh",
                BOX_STYLE,
                (600.0, 40.0, 80.0, 40.0)
            ),
        ]),
    )?;
    let mut want = changed(&answer);
    want.sort();
    ensure!(want == ["a", "b", "fresh"], "changed is {want:?}");
    let got = w.wait_for(PATIENCE, since, |m| {
        proto::ty(m) == "join" && m["participant"]["kind"] == json!("agent")
    });
    let (msg, _) = need(got, "a `join` of kind agent")?;
    let session = need(
        msg["participant"]["session"].as_str().map(str::to_owned),
        "the agent's session id",
    )?;
    let deadline = Instant::now() + PATIENCE;
    let ids_of = |p: &Value| -> Option<Vec<String>> {
        let mut ids: Vec<String> = p["selection"]["ids"]
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        ids.sort();
        Some(ids)
    };
    let mut p = presence_of(&w, &session, since);
    while p.as_ref().and_then(ids_of).as_ref() != Some(&want) && Instant::now() < deadline {
        w.pump(Duration::from_millis(50));
        p = presence_of(&w, &session, since);
    }
    let p = need(p, "the agent's presence")?;
    ensure!(
        ids_of(&p).as_ref() == Some(&want),
        "the agent's presence is {p} (expected `selection` with the ids of changed, {want:?})"
    );
    ensure!(
        p["selection"]["page"] == json!("p1"),
        "the agent's selection names page {} (expected p1)",
        p["selection"]["page"]
    );
    for key in ["cursor", "viewport", "following"] {
        ensure!(
            p.get(key).is_none_or(Value::is_null),
            "the agent's presence carries `{key}`: {p} (expected `selection` and nothing else)"
        );
    }
    // The next batch replaces the selection.
    let again = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "c", "next")]),
    )?;
    let deadline = Instant::now() + PATIENCE;
    let want = vec!["c".to_owned()];
    let mut p = presence_of(&w, &session, again);
    while p.as_ref().and_then(ids_of).as_ref() != Some(&want) && Instant::now() < deadline {
        w.pump(Duration::from_millis(50));
        p = presence_of(&w, &session, again);
    }
    ensure!(
        p.as_ref().and_then(ids_of).as_ref() == Some(&want),
        "after a second batch the agent's presence is {p:?} (expected the selection [\"c\"])"
    );
    w.close();
    Ok(())
}

fn leaves(c: &Client, session: &str, since: Instant) -> Option<Instant> {
    c.received
        .iter()
        .find(|r| {
            r.at >= since
                && proto::ty(&r.msg) == "leave"
                && r.msg["session"].as_str() == Some(session)
        })
        .map(|r| r.at)
}

fn stays(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 stays", &fx::work())?;
    let mut w = watcher(ctx, &s, "watcher")?;
    let since = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "one batch")]),
    )?;
    let got = w.wait_for(PATIENCE, since, |m| {
        proto::ty(m) == "join" && m["participant"]["kind"] == json!("agent")
    });
    let (msg, _) = need(got, "a `join` of kind agent")?;
    let session = need(
        msg["participant"]["session"].as_str().map(str::to_owned),
        "the agent's session id",
    )?;
    w.pump(Duration::from_secs(4));
    ensure!(
        leaves(&w, &session, since).is_none(),
        "the agent left within 4 s of its batch (expected 30 s after its last)"
    );
    w.close();
    Ok(())
}

fn leave(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 leave", &fx::work())?;
    let mut w = watcher(ctx, &s, "watcher")?;
    let since = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "first")]),
    )?;
    let got = w.wait_for(PATIENCE, since, |m| {
        proto::ty(m) == "join" && m["participant"]["kind"] == json!("agent")
    });
    let (msg, _) = need(got, "a `join` of kind agent")?;
    let session = need(
        msg["participant"]["session"].as_str().map(str::to_owned),
        "the agent's session id",
    )?;
    w.pump(Duration::from_secs(8));
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "last")]),
    )?;
    let last = Instant::now();
    // 30 s after the last batch, not after the first.
    w.pump(Duration::from_secs(27));
    ensure!(
        leaves(&w, &session, since).is_none(),
        "the agent left {} s after its last batch (expected 30 s)",
        leaves(&w, &session, since).map_or(0, |t| t.saturating_duration_since(last).as_secs())
    );
    let deadline = last + Duration::from_secs(30) + WITHIN + Duration::from_secs(2);
    while leaves(&w, &session, since).is_none() && Instant::now() < deadline {
        w.pump(Duration::from_millis(100));
    }
    let at = need(
        leaves(&w, &session, since),
        "a `leave` for the agent within 33 s of its last batch",
    )?;
    let after = at.saturating_duration_since(last);
    ensure!(
        after >= Duration::from_secs(29),
        "the agent left {} ms after its last batch (expected 30 s)",
        after.as_millis()
    );
    // A batch after that joins anew.
    let again = Instant::now();
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "back")]),
    )?;
    let got = w.wait_for(PATIENCE, again, |m| {
        proto::ty(m) == "join" && m["participant"]["kind"] == json!("agent")
    });
    ensure!(
        got.is_some(),
        "a batch after the agent left did not join it again"
    );
    w.close();
    Ok(())
}

fn session_not_listed(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 session", &fx::work())?;
    let mut other = ctx.sync.user("g6 session editor")?;
    ctx.sync.grant(&mut s.owner, &s.doc, &other, "editor")?;
    let mut w = ctx
        .sync
        .connect("watcher", ctx.sync.ep_session(&s.owner, &s.doc))?;
    w.pump(Duration::from_millis(100));
    let from = w.broadcasts.len();
    let since = Instant::now();
    ops_ok(
        &mut other.b,
        &s.doc,
        json!([fx::op_label("p1", "a", "by a session")]),
    )?;
    ensure!(
        wait_updates(&mut w, from, 1, PATIENCE),
        "a session's batch did not reach the socket"
    );
    w.pump(Duration::from_millis(1500));
    let got = joins(&w, since);
    ensure!(
        got.is_empty(),
        "a session that used the route was listed as a participant: {got:?}"
    );
    w.close();
    Ok(())
}

fn storage(ctx: &Ctx, doc: &str) -> Result<(u64, bool), Fail> {
    let v = ctx.sync.storage(doc)?;
    Ok((
        need(v.get("version").and_then(Value::as_u64), "storage.version")?,
        need(
            v.get("unsealed").and_then(Value::as_bool),
            "storage.unsealed",
        )?,
    ))
}

fn attribution(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 attribution", &fx::work())?;
    let before = storage(ctx, &s.doc)?;
    ops_ok(
        &mut s.agent,
        &s.doc,
        json!([fx::op_label("p1", "a", "by the agent")]),
    )?;
    let after = storage(ctx, &s.doc)?;
    ensure!(
        after.0 == before.0 && after.1,
        "after a batch the latest version went from {} to {} and unsealed is {} (expected no new version and unsealed edits: a batch does not seal)",
        before.0,
        after.0,
        after.1
    );
    // Listing versions seals the live edits (08 "Version history").
    let versions = ctx.sync.versions(&mut s.owner, &s.doc)?;
    let newest = need(versions.first().cloned(), "a version")?;
    ensure!(
        newest["version"].as_u64().is_some_and(|v| v > before.0),
        "listing versions did not seal the batch: the newest is {}",
        newest["version"]
    );
    ensure!(
        newest["kind"] == json!("auto"),
        "the sealed version is of kind {}",
        newest["kind"]
    );
    let authors = need(
        newest["authors"].as_array().cloned(),
        "authors of the sealed version",
    )?;
    let token_id = s.token_id.as_str();
    let mine = authors.iter().find(|a| id_is(&a["token"]["id"], token_id));
    let mine = need(
        mine,
        &format!(
            "an author with the token {token_id} among {}",
            newest["authors"]
        ),
    )?;
    ensure!(
        id_is(&mine["user"]["id"], &s.owner.id),
        "the author with the token lists user {} (expected the token's user {})",
        mine["user"],
        s.owner.id
    );
    ensure!(
        mine["agent"] == json!(true),
        "the author with the token has agent {}",
        mine["agent"]
    );
    // The sealed text holds the change.
    let (_, text) = ctx.sync.read(&mut s.owner, &s.doc)?;
    let d = diagrove_compat_drawio::import(&text)
        .map_err(|e| Fail::Mismatch(format!("the sealed version does not import: {e:?}")))?
        .document;
    ensure!(
        d.pages[0]
            .get("a")
            .is_some_and(|e| e.label == "by the agent"),
        "the sealed version lacks the batch's change"
    );
    Ok(())
}

fn find_number(v: &Value, n: u64) -> bool {
    match v {
        Value::Number(x) => x.as_u64() == Some(n),
        Value::String(s) => s.parse::<u64>().ok() == Some(n),
        Value::Array(a) => a.iter().any(|x| find_number(x, n)),
        Value::Object(o) => o.values().any(|x| find_number(x, n)),
        _ => false,
    }
}

fn audit(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g6 audit", &fx::work())?;
    let last = |rows: &[Value]| {
        rows.iter()
            .filter_map(|r| r["seq"].as_u64())
            .max()
            .unwrap_or(0)
    };
    let from = last(&ctx.sync.audit_rows(0));
    const MARK: &str = "audit-content-marker-7c1e";
    let list: Vec<Value> = (0..7)
        .map(|i| fx::op_label("p1", "a", &format!("{MARK} {i}")))
        .collect();
    ops_ok(&mut s.agent, &s.doc, Value::Array(list))?;
    let rows = ctx.sync.audit_rows(from);
    let about = |r: &&Value| {
        r["target"].to_string().contains(&s.doc) || r["detail"].to_string().contains(&s.doc)
    };
    let token_id = s.token_id.as_str();
    let mine: Vec<&Value> = rows
        .iter()
        .filter(about)
        .filter(|r| r["actor"]["kind"] == json!("token") && id_is(&r["actor"]["id"], token_id))
        .collect();
    ensure!(
        !mine.is_empty(),
        "the audit log has no row for the document by the token after a batch: {rows:?}"
    );
    ensure!(
        mine.iter().any(|r| find_number(&r["detail"], 7)),
        "no audit row for the batch gives its number of operations (7): {mine:?}"
    );
    ensure!(
        !rows.iter().any(|r| r.to_string().contains(MARK)),
        "the audit log holds the batch's content"
    );
    // A session's batch is recorded with the user.
    let from = last(&ctx.sync.audit_rows(from));
    let mut owner = s.owner.b.clone();
    ops_ok(
        &mut owner,
        &s.doc,
        json!([
            fx::op_label("p1", "b", "x"),
            fx::op_label("p1", "b", "y"),
            fx::op_label("p1", "b", "z")
        ]),
    )?;
    let rows = ctx.sync.audit_rows(from);
    let owner_id = s.owner.id.as_str();
    let mine: Vec<&Value> = rows
        .iter()
        .filter(about)
        .filter(|r| r["actor"]["kind"] == json!("user") && id_is(&r["actor"]["id"], owner_id))
        .collect();
    ensure!(
        mine.iter().any(|r| find_number(&r["detail"], 3)),
        "the audit log has no row for the session's batch of 3 operations: {rows:?}"
    );
    // A refused batch applied nothing; whether it is recorded is not said.
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G6", area, name, cites, run);
    vec![
        c("socket", "a batch reaches a socket as one update, and the socket converges with the routes", "09 Live state: A write is applied as one update ... and broadcast to every socket on the document", one_update),
        c("socket", "the routes read the live document, a socket's unsealed edits included", "09 Live state: the state a sync socket would receive now, unsealed edits included", live_reads),
        c("socket", "a batch on a document with no socket open is there for the next socket", "09 Live state: A document with no socket open is loaded, changed and left to seal", late_socket),
        c("presence", "a token that writes joins as a participant of kind agent, with its token, once", "09 Presence and attribution: listed to the sockets on the document as a participant of kind `agent`", join),
        c("presence", "the agent's presence carries the selection of changed and nothing else", "09 Presence and attribution: Its `presence` carries `selection` with the ids of `changed`", selection),
        c("presence", "the agent stays listed after its batch", "09 Presence and attribution: from its first batch until 30 s after its last", stays),
        c("presence", "the agent leaves 30 s after its last batch", "09 Presence and attribution: until 30 s after its last, then `leave`", leave).slow(),
        c("presence", "a session that uses the route is not listed", "09 Presence and attribution: A session that uses the route is not listed for it", session_not_listed),
        c("attribution", "a batch does not seal; the version sealed later lists the token among its authors", "09 Live state: The sealed version that results lists the token's user in `authors` with the token", attribution),
        c("audit", "the audit log records each batch with its actor and number of operations, not its content", "09 Presence and attribution: The audit log records each batch", audit),
    ]
}
