//! C6: the handshake and frames are as written (08 "Route and
//! authentication", "Frames", "Handshake", "Updates, acks and nacks",
//! "Close codes").

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::Body;
use serde_json::{json, Value};

use super::{
    add_shape, case, docs, edits, ensure, fail, need, undecided, Case, Check, Ctx, Fail, PATIENCE,
};
use crate::client::{spans, vv, Answer, Client, Endpoint};
use crate::proto::{self, ServerBinary};
use crate::ws::{self, Dialed, Event, Ws};

const ROUTE: &str = "08 Sync protocol contract, Route and authentication";
const FRAMES: &str = "08 Sync protocol contract, Frames";
const HANDSHAKE: &str = "08 Sync protocol contract, Handshake";
const ACKS: &str = "08 Sync protocol contract, Updates, acks and nacks";
const PEERS: &str = "08 Sync protocol contract, Peers";
const CLOSE: &str = "08 Sync protocol contract, Close codes";

/// An owner with a document.
pub(crate) fn owner_doc(
    ctx: &Ctx,
    what: &str,
) -> Result<(diagrove_authjudge::judge::User, String), Fail> {
    let mut u = ctx.user(what)?;
    let d = ctx.create(&mut u, &docs::base(what))?;
    Ok((u, d))
}

fn refused(ctx: &Ctx, ep: &Endpoint, status: u16, code: &str) -> Check {
    let _ = ctx;
    match ws::dial(&ep.dial()) {
        Dialed::Refused(r) => {
            ensure!(
                r.status == status && r.error_code().as_deref() == Some(code),
                "expected {status} {code}, got {}",
                r.describe()
            );
            Ok(())
        }
        Dialed::Open(_) => fail(format!(
            "the upgrade was accepted; expected {status} {code}"
        )),
        Dialed::Failed(e) => fail(format!(
            "the upgrade failed ({e}); expected {status} {code}"
        )),
    }
}

fn open_raw(ep: &Endpoint) -> Result<Ws, Fail> {
    match ws::dial(&ep.dial()) {
        Dialed::Open(w) => Ok(*w),
        other => fail(format!(
            "the upgrade was not accepted: {}",
            other.describe()
        )),
    }
}

/// Reads until the socket closes; returns the code.
fn read_close(w: &mut Ws, wait: Duration) -> Option<(u16, String)> {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if let Some(Event::Closed(c)) = w.recv(end.saturating_duration_since(Instant::now())) {
            return Some((c.code, c.reason));
        }
    }
    None
}

fn closes_with(w: &mut Ws, code: u16, what: &str) -> Check {
    match read_close(w, PATIENCE) {
        Some((c, reason)) => {
            ensure!(c == code, "{what}: closed {c} {reason:?}, expected {code}");
            if let Some(n) = proto::close_name(code) {
                ensure!(
                    reason == n,
                    "{what}: close {code} with reason {reason:?}, expected {n:?}"
                );
            }
            Ok(())
        }
        None => fail(format!("{what}: the socket stayed open (expected {code})")),
    }
}

/// A welcomed socket, read up to the sync frame.
fn welcomed(ep: &Endpoint) -> Result<(Ws, Value), Fail> {
    let mut w = open_raw(ep)?;
    w.send_json(&proto::hello(None, None, "judge"));
    let mut welcome = None;
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        match w.recv(Duration::from_millis(200)) {
            Some(Event::Text(t)) => {
                let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
                if proto::ty(&v) == "welcome" {
                    welcome = Some(v);
                }
            }
            Some(Event::Binary(b)) => {
                if matches!(proto::parse_server_binary(&b), ServerBinary::Sync(_)) {
                    return Ok((w, need(welcome, "welcome before the sync frame")?));
                }
            }
            Some(Event::Closed(c)) => {
                return fail(format!("closed {} before the sync frame", c.code))
            }
            None => {}
        }
    }
    fail("no welcome and sync frame")
}

pub fn cases() -> Vec<Case> {
    let mut v = Vec::new();
    // Route and authentication: refusals before the upgrade, in order.
    v.push(case(
        "C6",
        "upgrade",
        "a plain GET on the sync route is 400 invalid",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "plain get")?;
            let mut b = u.b.clone();
            let r = b.get(&format!("/api/documents/{d}/sync"));
            ensure!(
                r.status == 400 && r.error_code().as_deref() == Some("invalid"),
                "expected 400 invalid, got {} {:?}",
                r.status,
                r.error_code()
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "an upgrade without diagrove-sync.1 is 400 invalid",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "no subprotocol")?;
            let mut ep = ctx.ep_session(&u, &d).dial();
            ep.protocols = vec!["chat".into()];
            match ws::dial(&ep) {
                Dialed::Refused(r) => {
                    ensure!(
                        r.status == 400 && r.error_code().as_deref() == Some("invalid"),
                        "expected 400 invalid, got {}",
                        r.describe()
                    );
                    Ok(())
                }
                other => fail(format!("expected 400 invalid, got {}", other.describe())),
            }
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "the server echoes diagrove-sync.1",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "echo")?;
            let w = open_raw(&ctx.ep_session(&u, &d))?;
            ensure!(
                w.protocol.as_deref() == Some(proto::SUBPROTOCOL),
                "Sec-WebSocket-Protocol answered {:?}",
                w.protocol
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "the document route with neither cookie nor token is 401",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "anon doc")?;
            let mut ep = ctx.ep_session(&u, &d);
            ep.cookie = None;
            refused(ctx, &ep, 401, "unauthenticated")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a revoked token is 401",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "revoked token")?;
            let (id, secret) = ctx.token(&mut u, "edit", None, None)?;
            let r = u.b.delete(&format!("/api/tokens/{id}"));
            ensure!(r.status == 204, "setup: revoking answered {}", r.status);
            refused(ctx, &ctx.ep_token(&secret, &d), 401, "unauthenticated")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "an unknown token is 401",
        ROUTE,
        |ctx| {
            let (_, d) = owner_doc(ctx, "unknown token")?;
            refused(
                ctx,
                &ctx.ep_token("dgt_not_a_token_of_this_server", &d),
                401,
                "unauthenticated",
            )
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "an expired token is 401",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "expired token")?;
            let (_, secret) = ctx.token(&mut u, "edit", None, Some(3600))?;
            ctx.advance(7200)?;
            refused(ctx, &ctx.ep_token(&secret, &d), 401, "unauthenticated")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a disabled user's token is 403 disabled",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "disabled token")?;
            let (_, secret) = ctx.token(&mut u, "edit", None, None)?;
            ctx.auth.disable(&u.id)?;
            refused(ctx, &ctx.ep_token(&secret, &d), 403, "disabled")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a session upgrade without Origin is 403 csrf",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "no origin")?;
            let mut ep = ctx.ep_session(&u, &d);
            ep.origin = None;
            refused(ctx, &ep, 403, "csrf")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a session upgrade from another Origin is 403 csrf",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "bad origin")?;
            let mut ep = ctx.ep_session(&u, &d);
            ep.origin = Some("http://evil.example".into());
            refused(ctx, &ep, 403, "csrf")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a token upgrade from another Origin is 403 csrf",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "token origin")?;
            let (_, secret) = ctx.token(&mut u, "edit", None, None)?;
            let mut ep = ctx.ep_token(&secret, &d);
            ep.origin = Some("http://evil.example".into());
            refused(ctx, &ep, 403, "csrf")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a token upgrade without Origin passes",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "token no origin")?;
            let (_, secret) = ctx.token(&mut u, "edit", None, None)?;
            ctx.connect("agent", ctx.ep_token(&secret, &d)).map(|_| ())
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "the link route checks Origin too",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "link origin")?;
            let l = ctx.link(&mut u, &d, "viewer", None)?;
            let mut ep = ctx.ep_link(&l);
            ep.origin = Some("http://evil.example".into());
            refused(ctx, &ep, 403, "csrf")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "authentication is checked before Origin (401, not 403)",
        ROUTE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "order auth origin")?;
            let mut ep = ctx.ep_session(&u, &d);
            ep.cookie = None;
            ep.origin = Some("http://evil.example".into());
            refused(ctx, &ep, 401, "unauthenticated")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a person without access gets 404",
        ROUTE,
        |ctx| {
            let (_, d) = owner_doc(ctx, "no access")?;
            let other = ctx.user("stranger")?;
            refused(ctx, &ctx.ep_session(&other, &d), 404, "not_found")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a token not covering the document gets 404",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "token cover")?;
            let d2 = ctx.create(&mut u, &docs::base("other"))?;
            let (_, secret) = ctx.token(&mut u, "edit", Some(vec![d2]), None)?;
            refused(ctx, &ctx.ep_token(&secret, &d), 404, "not_found")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "a revoked link gets 404",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "revoked link")?;
            let l = ctx.link(&mut u, &d, "viewer", None)?;
            let r = u.b.delete(&format!("/api/documents/{d}/links/{l}"));
            ensure!(
                r.status == 204,
                "setup: revoking the link answered {}",
                r.status
            );
            refused(ctx, &ctx.ep_link(&l), 404, "not_found")
        },
    ));
    v.push(case(
        "C6",
        "upgrade",
        "the link route ignores a dead token and opens read-only, anonymous",
        ROUTE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "link dead token")?;
            let l = ctx.link(&mut u, &d, "viewer", None)?;
            let mut ep = ctx.ep_link(&l);
            ep.bearer = Some("dgt_dead_token_value_here".into());
            let c = ctx.connect("reader", ep)?;
            let w = need(c.welcome.clone(), "welcome")?;
            ensure!(
                w.get("peer") == Some(&Value::Null),
                "an anonymous socket got peer {:?}",
                w.get("peer")
            );
            ensure!(
                w.get("readonly") == Some(&json!(true)),
                "an anonymous socket is not read-only"
            );
            ensure!(
                w.get("role") == Some(&json!("viewer")),
                "role {:?}, expected viewer",
                w.get("role")
            );
            ensure!(
                w.get("me") == Some(&Value::Null),
                "me is {:?}, expected null",
                w.get("me")
            );
            Ok(())
        },
    ));
    // Handshake.
    v.push(case(
        "C6",
        "handshake",
        "welcome carries every field of 08",
        HANDSHAKE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "welcome fields")?;
            let version = ctx.meta_version(&mut u, &d)?;
            let c = ctx.connect("owner", ctx.ep_session(&u, &d))?;
            let w = need(c.welcome.clone(), "welcome")?;
            let mut bad = Vec::new();
            let want = [
                ("protocol", json!(1)),
                ("crdt", json!("loro-1")),
                ("schema", json!(1)),
                ("role", json!("owner")),
                ("readonly", json!(false)),
                ("readonly_reason", Value::Null),
                ("version", json!(version)),
            ];
            for (k, x) in want {
                if w.get(k) != Some(&x) {
                    bad.push(format!("{k} = {:?}, expected {x}", w.get(k)));
                }
            }
            if !w.get("session").is_some_and(Value::is_string) {
                bad.push("session is not a string".into());
            }
            if w.get("peer")
                .and_then(proto::parse_peer)
                .is_none_or(|p| p == 0 || p == u64::MAX)
            {
                bad.push(format!(
                    "peer {:?} is not a decimal string of a 64-bit value other than 0 and max",
                    w.get("peer")
                ));
            }
            if !w.get("log_seq").is_some_and(Value::is_u64) {
                bad.push("log_seq is not an integer".into());
            }
            if w.get("vv")
                .and_then(Value::as_str)
                .and_then(proto::unb64)
                .and_then(|b| vv(&b))
                .is_none()
            {
                bad.push("vv is not base64 of a version vector".into());
            }
            if !w.get("participants").is_some_and(Value::is_array) {
                bad.push("participants is not a list".into());
            }
            if !w.get("me").is_some_and(Value::is_object) {
                bad.push("me is not a participant".into());
            }
            let limits = json!({"update_bytes":4194304,"text_bytes":65536,"updates_per_second":30,
            "presence_per_second":20,"elements":50000,"grace_seconds":10});
            for (k, x) in limits.as_object().into_iter().flatten() {
                if w.get("limits").and_then(|l| l.get(k)) != Some(x) {
                    bad.push(format!(
                        "limits.{k} = {:?}, expected {x}",
                        w.get("limits").and_then(|l| l.get(k))
                    ));
                }
            }
            ensure!(bad.is_empty(), "{}", bad.join("; "));
            ensure!(c.violations.is_empty(), "{}", c.violations.join("; "));
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "handshake",
        "a fresh client's sync frame is a snapshot of the document",
        HANDSHAKE,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "snapshot")?;
            let c = ctx.connect("owner", ctx.ep_session(&u, &d))?;
            let (_, text) = ctx.read(&mut u, &d)?;
            let want = need(docs::import(&text), "the document imports")?;
            let have = need(c.replica.as_ref(), "a replica")?.document().clone();
            ensure!(
                have == want,
                "the replica loaded from the sync frame differs from the document's text"
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "handshake",
        "a returning client's sync frame is an update to its vv; it sends what the server lacks",
        HANDSHAKE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "returning")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = ctx.connect("b", ctx.ep_session(&u, &d))?;
            a.close();
            edits(&mut b, 2, "while away")?;
            // A edits offline, then returns.
            ensure!(add_shape(&mut a, None, "offline"), "a local edit failed");
            let sent_before = a.sent.len();
            a.connect().map_err(|e| Fail::Mismatch(e.describe()))?;
            ensure!(
                a.sent.len() == sent_before + 1,
                "the returning client sent {} frames after welcome, expected 1",
                a.sent.len() - sent_before
            );
            ensure!(a.settle(PATIENCE), "no answer to the resent changes");
            ensure!(
                matches!(
                    a.sent.last().and_then(|s| s.answer.clone()),
                    Some((Answer::Ack(Some(_)), _))
                ),
                "the resent changes were not acknowledged with a log_seq: {:?}",
                a.sent.last().and_then(|s| s.answer.clone())
            );
            b.pump(Duration::from_millis(800));
            let (av, bv) = (need(a.vv(), "a vv")?, need(b.vv(), "b vv")?);
            ensure!(
                av == bv,
                "the two clients did not converge after the return"
            );
            Ok(())
        },
    ));
    v.push(
        case(
            "C6",
            "handshake",
            "no hello within 10 s closes 4408",
            HANDSHAKE,
            |ctx| {
                let (u, d) = owner_doc(ctx, "hello timeout")?;
                let mut w = open_raw(&ctx.ep_session(&u, &d))?;
                let t = Instant::now();
                match read_close(&mut w, Duration::from_secs(16)) {
                    Some((4408, r)) => {
                        ensure!(r == "timeout", "close reason {r:?}, expected \"timeout\"");
                        ensure!(
                            t.elapsed() >= Duration::from_secs(9),
                            "closed after {:.1} s, before the 10 s",
                            t.elapsed().as_secs_f64()
                        );
                        Ok(())
                    }
                    Some((c, r)) => fail(format!("closed {c} {r:?}, expected 4408")),
                    None => fail("still open 16 s after the upgrade without a hello"),
                }
            },
        )
        .slow(),
    );
    v.push(case(
        "C6",
        "handshake",
        "protocol 2 closes 4426",
        HANDSHAKE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "protocol 2")?;
            let mut w = open_raw(&ctx.ep_session(&u, &d))?;
            w.send_json(
                &json!({"type":"hello","protocol":2,"vv":null,"peer":null,"client":"judge"}),
            );
            closes_with(&mut w, 4426, "protocol 2")
        },
    ));
    v.push(case("C6", "handshake", "vv without peer closes 4400", HANDSHAKE, |ctx| {
        let (u, d) = owner_doc(ctx, "vv no peer")?;
        let c = ctx.connect("first", ctx.ep_session(&u, &d))?;
        let vvb = need(c.replica.as_ref(), "replica")?.version();
        let mut w = open_raw(&ctx.ep_session(&u, &d))?;
        w.send_json(&json!({"type":"hello","protocol":1,"vv":proto::b64(&vvb),"peer":null,"client":"judge"}));
        closes_with(&mut w, 4400, "vv without peer")
    }));
    v.push(case("C6", "handshake", "peer without vv closes 4400", HANDSHAKE, |ctx| {
        let (u, d) = owner_doc(ctx, "peer no vv")?;
        let c = ctx.connect("first", ctx.ep_session(&u, &d))?;
        let p = need(c.peer(), "peer")?;
        let mut w = open_raw(&ctx.ep_session(&u, &d))?;
        w.send_json(&json!({"type":"hello","protocol":1,"vv":null,"peer":p.to_string(),"client":"judge"}));
        closes_with(&mut w, 4400, "peer without vv")
    }));
    v.push(case(
        "C6",
        "frames",
        "an update frame before welcome closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "update first")?;
            let mut w = open_raw(&ctx.ep_session(&u, &d))?;
            w.send_binary(proto::client_update(1, b"\x00\x01"));
            closes_with(&mut w, 4400, "an update before hello")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "presence before welcome closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "presence first")?;
            let mut w = open_raw(&ctx.ep_session(&u, &d))?;
            w.send_json(&json!({"type":"presence","cursor":{"page":"p1","x":1,"y":2}}));
            closes_with(&mut w, 4400, "presence before hello")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "an unknown message type closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "unknown type")?;
            let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
            w.send_json(&json!({"type":"teleport"}));
            closes_with(&mut w, 4400, "an unknown type")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "invalid JSON closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "invalid json")?;
            let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
            w.send_text("{\"type\": \"ping\", ");
            closes_with(&mut w, 4400, "invalid JSON")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "an unknown binary tag closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "unknown tag")?;
            let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
            w.send_binary(vec![0x07, 0, 0, 0, 1, 2, 3]);
            closes_with(&mut w, 4400, "tag 0x07")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "a binary frame shorter than its header closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "short frame")?;
            let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
            w.send_binary(vec![0x01, 0x00]);
            closes_with(&mut w, 4400, "a 2-byte update frame")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "a field of the wrong type closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "wrong type")?;
            let mut w = open_raw(&ctx.ep_session(&u, &d))?;
            w.send_json(
                &json!({"type":"hello","protocol":"1","vv":null,"peer":null,"client":"judge"}),
            );
            closes_with(&mut w, 4400, "protocol as a string")
        },
    ));
    v.push(case(
        "C6",
        "frames",
        "a second hello closes 4400",
        FRAMES,
        |ctx| {
            let (u, d) = owner_doc(ctx, "second hello")?;
            let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
            w.send_json(&proto::hello(None, None, "judge"));
            closes_with(&mut w, 4400, "a second hello")
        },
    ));
    v.push(case("C6", "frames", "unknown extra fields are ignored", FRAMES, |ctx| {
        let (u, d) = owner_doc(ctx, "extra fields")?;
        let mut w = open_raw(&ctx.ep_session(&u, &d))?;
        w.send_json(&json!({"type":"hello","protocol":1,"vv":null,"peer":null,"client":"judge","future":{"x":1}}));
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            match w.recv(Duration::from_millis(200)) {
                Some(Event::Text(t)) if t.contains("\"welcome\"") => {
                    w.send_json(&json!({"type":"ping","id":3,"later":true}));
                    let end2 = Instant::now() + PATIENCE;
                    while Instant::now() < end2 {
                        match w.recv(Duration::from_millis(200)) {
                            Some(Event::Text(t)) if t.contains("\"pong\"") => return Ok(()),
                            Some(Event::Closed(c)) => return fail(format!("a ping with an extra field closed {}", c.code)),
                            _ => {}
                        }
                    }
                    return fail("no pong to a ping with an extra field");
                }
                Some(Event::Closed(c)) => return fail(format!("a hello with an extra field closed {}", c.code)),
                _ => {}
            }
        }
        fail("no welcome to a hello with an extra field")
    }));
    v.push(case(
        "C6",
        "frames",
        "ping is answered by pong with the same id",
        CLOSE,
        |ctx| {
            let (u, d) = owner_doc(ctx, "ping")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let t = Instant::now();
            c.send_json(&json!({"type":"ping","id":41}));
            ensure!(
                c.wait_for(PATIENCE, t, |m| proto::ty(m) == "pong"
                    && m.get("id") == Some(&json!(41)))
                    .is_some(),
                "no pong with id 41"
            );
            Ok(())
        },
    ));
    v.push(case("C6", "frames", "seq that does not increase by exactly 1", FRAMES, |_| {
        undecided("what the server does with an update frame whose seq skips (08 says the client must count by 1, not what follows)")
    }));
    v.push(case(
        "C6",
        "frames",
        "a client name over 100 characters",
        HANDSHAKE,
        |_| undecided("what the server does with a hello whose client is over 100 characters"),
    ));
    // Peers.
    v.push(case(
        "C6",
        "peers",
        "a returning client keeps its issued peer",
        PEERS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "keep peer")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let p = need(c.peer(), "peer")?;
            c.close();
            c.connect().map_err(|e| Fail::Mismatch(e.describe()))?;
            ensure!(
                c.peer() == Some(p),
                "welcome gave peer {:?}, expected the client's own {p}",
                c.peer()
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "peers",
        "a peer issued to another user closes 4409",
        PEERS,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "foreign peer")?;
            let other = ctx.user("other peer")?;
            ctx.grant(&mut u, &d, &other, "editor")?;
            let a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = Client::new("b", ctx.ep_session(&other, &d));
            b.replica = Some(need(
                diagrove_replica::Replica::load(
                    &need(a.replica.as_ref(), "replica")?.snapshot(),
                    need(a.peer(), "peer")?,
                )
                .ok(),
                "a copy of a's replica",
            )?);
            match b.connect() {
                Err(crate::client::ConnectError::Closed(c)) => {
                    ensure!(
                        c.code == 4409 && c.reason == "peer",
                        "closed {} {:?}, expected 4409 peer",
                        c.code,
                        c.reason
                    );
                    Ok(())
                }
                Ok(()) => fail("another user's peer was accepted"),
                Err(e) => fail(e.describe()),
            }
        },
    ));
    v.push(case(
        "C6",
        "peers",
        "a peer the server never issued closes 4409",
        PEERS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "unknown peer")?;
            let a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = Client::new("b", ctx.ep_session(&u, &d));
            b.replica = Some(need(
                diagrove_replica::Replica::load(
                    &need(a.replica.as_ref(), "replica")?.snapshot(),
                    0x1234_5678_9abc,
                )
                .ok(),
                "a replica",
            )?);
            match b.connect() {
                Err(crate::client::ConnectError::Closed(c)) => {
                    ensure!(
                        c.code == 4409 && c.reason == "peer",
                        "closed {} {:?}, expected 4409 peer",
                        c.code,
                        c.reason
                    );
                    Ok(())
                }
                Ok(()) => fail("an unknown peer was accepted"),
                Err(e) => fail(e.describe()),
            }
        },
    ));
    // Acks.
    v.push(case(
        "C6",
        "acks",
        "acks come in seq order with increasing log_seq",
        ACKS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "ack order")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let start = need(
                c.welcome
                    .as_ref()
                    .and_then(|w| w.get("log_seq"))
                    .and_then(Value::as_u64),
                "welcome.log_seq",
            )?;
            edits(&mut c, 8, "ack")?;
            let seqs: Vec<u64> = c
                .sent
                .iter()
                .filter_map(|s| match &s.answer {
                    Some((Answer::Ack(Some(l)), _)) => Some(*l),
                    _ => None,
                })
                .collect();
            ensure!(
                seqs.len() == 8,
                "{} of 8 acks carried a log_seq",
                seqs.len()
            );
            ensure!(
                seqs.windows(2).all(|w| w[1] > w[0]) && seqs[0] > start,
                "log_seq not increasing from {start}: {seqs:?}"
            );
            ensure!(c.violations.is_empty(), "{}", c.violations.join("; "));
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "acks",
        "a duplicate is acknowledged with log_seq null and not broadcast",
        ACKS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "duplicate")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut o = ctx.connect("observer", ctx.ep_session(&u, &d))?;
            edits(&mut a, 1, "dup")?;
            let bytes = a.sent[0].bytes.clone();
            let i = a.send_update(bytes, false, true);
            ensure!(a.settle(PATIENCE), "no answer to the duplicate");
            ensure!(
                matches!(a.sent[i].answer, Some((Answer::Ack(None), _))),
                "the duplicate was answered {:?}, expected ack with log_seq null",
                a.sent[i].answer.as_ref().map(|x| &x.0)
            );
            o.pump(Duration::from_millis(800));
            ensure!(
                o.broadcasts.len() == 1,
                "the observer received {} update frames, expected 1",
                o.broadcasts.len()
            );
            Ok(())
        },
    ));
    v.push(case("C6", "acks", "an update sent before its predecessor gets nack gap with the server's vv; nothing is stored", ACKS, |ctx| {
        let (u, d) = owner_doc(ctx, "gap")?;
        let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
        let r = need(a.replica.as_mut(), "replica")?;
        let v0 = r.version();
        let page = need(r.page_keys().next().map(str::to_owned), "page")?;
        r.apply(diagrove_replica::Op::SetLabel { page: page.clone(), id: "a".into(), text: "one".into() }).map_err(|e| Fail::Mismatch(format!("{e:?}")))?;
        let v1 = r.version();
        r.apply(diagrove_replica::Op::SetLabel { page, id: "b".into(), text: "two".into() }).map_err(|e| Fail::Mismatch(format!("{e:?}")))?;
        let u1 = r.updates_since(&v0).map_err(|e| Fail::Mismatch(format!("{e:?}")))?;
        let u2 = r.updates_since(&v1).map_err(|e| Fail::Mismatch(format!("{e:?}")))?;
        let _ = u1;
        a.no_resend = true;
        let before = ctx.storage(&d)?;
        let i = a.send_update(u2.clone(), false, false);
        // Answer without the client's automatic resend.
        let end = Instant::now() + PATIENCE;
        while a.sent[i].answer.is_none() && Instant::now() < end {
            a.pump(Duration::from_millis(30));
        }
        let ans = need(a.sent[i].answer.clone(), "an answer to the frame sent out of order")?.0;
        let server_vv = match &ans {
            Answer::Nack(code, Some(vvb)) if code == "gap" => {
                let sv = need(proto::unb64(vvb).and_then(|b| vv(&b)), "nack vv decodes")?;
                ensure!(!crate::client::holds_any(&sv, &spans(&u2)), "the nack's vv holds the refused update");
                vvb.clone()
            }
            other => return fail(format!("answered {other:?}, expected nack gap with a vv")),
        };
        let after = ctx.storage(&d)?;
        ensure!(before.get("log_seq") == after.get("log_seq"), "log_seq moved from {:?} to {:?} after a nack", before.get("log_seq"), after.get("log_seq"));
        // Resend updates_since(vv); everything must now be acked.
        a.resend_since(&server_vv);
        ensure!(a.settle(PATIENCE), "the resend after the nack got no answer");
        ensure!(matches!(a.sent.last().and_then(|s| s.answer.clone()), Some((Answer::Ack(Some(_)), _))), "the resend was not acknowledged");
        let fresh = ctx.connect("fresh", ctx.ep_session(&u, &d))?;
        let fv = need(fresh.vv(), "vv")?;
        ensure!(crate::client::holds_all(&fv, &spans(&u2)), "after the resend the server lacks the update");
        Ok(())
    }));
    v.push(case(
        "C6",
        "acks",
        "the sender's own update is not echoed",
        ACKS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "no echo")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            edits(&mut a, 3, "echo")?;
            a.pump(Duration::from_millis(800));
            ensure!(
                a.broadcasts.is_empty(),
                "the sender received {} update frames of its own",
                a.broadcasts.len()
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "acks",
        "accepted updates reach read-only sockets with the ack's log_seq",
        ACKS,
        |ctx| {
            let (mut u, d) = owner_doc(ctx, "broadcast")?;
            let viewer = ctx.user("viewer bc")?;
            ctx.grant(&mut u, &d, &viewer, "viewer")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut v = ctx.connect("viewer", ctx.ep_session(&viewer, &d))?;
            edits(&mut a, 3, "bc")?;
            let acks: Vec<u64> = a
                .sent
                .iter()
                .filter_map(|s| match &s.answer {
                    Some((Answer::Ack(Some(l)), _)) => Some(*l),
                    _ => None,
                })
                .collect();
            let end = Instant::now() + PATIENCE;
            while v.broadcasts.len() < 3 && Instant::now() < end {
                v.pump(Duration::from_millis(50));
            }
            let got: Vec<u64> = v.broadcasts.iter().map(|b| b.log_seq).collect();
            ensure!(
                got == acks,
                "the viewer got log_seq {got:?}, the acks said {acks:?}"
            );
            ensure!(
                v.vv() == a.vv(),
                "the viewer's replica differs from the writer's"
            );
            Ok(())
        },
    ));
    v.push(case(
        "C6",
        "acks",
        "updates from two writers reach a third in log_seq order",
        ACKS,
        |ctx| {
            let (u, d) = owner_doc(ctx, "two writers")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = ctx.connect("b", ctx.ep_session(&u, &d))?;
            let mut o = ctx.connect("o", ctx.ep_session(&u, &d))?;
            for i in 0..5 {
                add_shape(&mut a, None, &format!("a{i}"));
                add_shape(&mut b, None, &format!("b{i}"));
            }
            ensure!(
                a.settle(PATIENCE) && b.settle(PATIENCE),
                "not every update was answered"
            );
            let end = Instant::now() + PATIENCE;
            while o.broadcasts.len() < 10 && Instant::now() < end {
                o.pump(Duration::from_millis(50));
            }
            let got: Vec<u64> = o.broadcasts.iter().map(|b| b.log_seq).collect();
            ensure!(
                got.len() == 10,
                "the observer got {} of 10 updates",
                got.len()
            );
            ensure!(
                got.windows(2).all(|w| w[1] > w[0]),
                "not in log_seq order: {got:?}"
            );
            a.pump(Duration::from_millis(300));
            b.pump(Duration::from_millis(300));
            ensure!(
                a.vv() == o.vv() && b.vv() == o.vv(),
                "the three replicas differ"
            );
            Ok(())
        },
    ));
    v.push(
        case(
            "C6",
            "keepalive",
            "the server pings within 20 s (plus margin)",
            CLOSE,
            |ctx| {
                let (u, d) = owner_doc(ctx, "server ping")?;
                let (mut w, _) = welcomed(&ctx.ep_session(&u, &d))?;
                let t = Instant::now();
                let start = w.last_received;
                while t.elapsed() < Duration::from_secs(24) {
                    let _ = w.recv(Duration::from_millis(500));
                    if w.last_received > start + Duration::from_secs(1) {
                        return Ok(());
                    }
                    if w.is_closed() {
                        return fail("the socket closed while idle");
                    }
                }
                fail("nothing (no ping) arrived on an idle socket for 24 s")
            },
        )
        .slow(),
    );
    v.push(
        case(
            "C6",
            "keepalive",
            "a socket from which nothing arrives for 45 s is closed 4408",
            CLOSE,
            |ctx| {
                let (u, d) = owner_doc(ctx, "silent")?;
                // Stall the client through a proxy so it does not answer pings.
                let p = super::proxy::Proxy::start(&ctx.server).map_err(Fail::Mismatch)?;
                let mut ep = ctx.ep_session(&u, &d);
                ep.via = Some(p.addr);
                let mut c = ctx.connect("silent", ep)?;
                p.stall_upstream(true);
                let t = Instant::now();
                // The proxy holds the client's bytes, so the server sees silence;
                // it drops the stall once the server's close arrives.
                let got = p.wait_downstream_close(Duration::from_secs(60));
                p.stall_upstream(false);
                c.pump(Duration::from_millis(300));
                match got {
                    Some(code) => {
                        ensure!(code == 4408, "the server closed {code}, expected 4408");
                        ensure!(
                            t.elapsed() >= Duration::from_secs(40),
                            "closed after {:.0} s of silence, before 45",
                            t.elapsed().as_secs_f64()
                        );
                        Ok(())
                    }
                    None => fail("no close within 60 s of silence"),
                }
            },
        )
        .slow(),
    );
    let _ = Body::None;
    v
}
