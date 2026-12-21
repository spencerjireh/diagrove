//! C9: presence is ephemeral and honest (08 "Presence").

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::User;
use serde_json::{json, Value};

use super::c6::owner_doc;
use super::proxy::Proxy;
use super::{case, ensure, expect_close, need, Case, Check, Ctx, Fail, PATIENCE, WITHIN};
use crate::client::Client;
use crate::proto::{self, colour_for, COLOURS};

const P: &str = "08 Presence";

fn is_presence_from(m: &Value, session: &str) -> bool {
    proto::ty(m) == "presence" && m.get("session").and_then(Value::as_str) == Some(session)
}

/// Checks a participant object against 08's shape.
fn participant(p: &Value, kind: &str, user_id: &str, token_id: Option<&str>, role: &str) -> Check {
    ensure!(
        p.get("session")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty()),
        "participant without a session: {p}"
    );
    ensure!(
        p.get("kind").and_then(Value::as_str) == Some(kind),
        "participant kind {:?}, expected {kind:?}",
        p.get("kind")
    );
    let uid = p.pointer("/user/id").map(|v| {
        v.as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| v.to_string())
    });
    ensure!(
        uid.as_deref() == Some(user_id),
        "participant user.id {uid:?}, expected {user_id:?}"
    );
    ensure!(
        p.pointer("/user/name").is_some_and(Value::is_string),
        "participant user.name is not a string: {p}"
    );
    match token_id {
        Some(t) => {
            let tid = p.pointer("/token/id").map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string())
            });
            ensure!(
                tid.as_deref() == Some(t),
                "participant token.id {tid:?}, expected {t:?}"
            );
            ensure!(
                p.pointer("/token/name").is_some_and(Value::is_string),
                "participant token.name is not a string"
            );
        }
        None => ensure!(
            p.get("token") == Some(&Value::Null),
            "participant token {:?}, expected null",
            p.get("token")
        ),
    }
    let want = colour_for(token_id.unwrap_or(user_id));
    let got = p.get("colour").and_then(Value::as_str).unwrap_or("");
    ensure!(
        COLOURS.contains(&got),
        "colour {got:?} is not one of the 12"
    );
    ensure!(
        got == want,
        "colour {got:?}, expected {want} (SHA-256 of {:?}, first byte mod 12)",
        token_id.unwrap_or(user_id)
    );
    ensure!(
        p.get("role").and_then(Value::as_str) == Some(role),
        "participant role {:?}, expected {role:?}",
        p.get("role")
    );
    ensure!(
        p.get("presence").is_some(),
        "participant without a presence field"
    );
    Ok(())
}

struct Two {
    owner: User,
    doc: String,
    a: Client,
    b: Client,
}

fn two(ctx: &Ctx, what: &str) -> Result<Two, Fail> {
    let (owner, doc) = owner_doc(ctx, what)?;
    let a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
    let b = ctx.connect("b", ctx.ep_session(&owner, &doc))?;
    Ok(Two { owner, doc, a, b })
}

fn cursor(x: f64) -> Value {
    json!({"page": "p1", "x": x, "y": 1.0})
}

pub fn cases() -> Vec<Case> {
    vec![
        case(
            "C9",
            "presence",
            "join reaches others within 1 s with the participant of 08",
            P,
            |ctx| {
                let (mut owner, doc) = owner_doc(ctx, "join")?;
                let p = ctx.user("join grantee")?;
                ctx.grant(&mut owner, &doc, &p, "commenter")?;
                let mut a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let t = Instant::now();
                let b = ctx.connect("b", ctx.ep_session(&p, &doc))?;
                let bs = need(b.session(), "b's session")?;
                let (m, at) = need(
                    a.wait_for(PATIENCE, t, |m| {
                        proto::ty(m) == "join"
                            && m.pointer("/participant/session").and_then(Value::as_str)
                                == Some(bs.as_str())
                    }),
                    "a join for the new socket",
                )?;
                ensure!(
                    at.duration_since(t) <= WITHIN + Duration::from_millis(500),
                    "join came {:.2} s after the connect",
                    at.duration_since(t).as_secs_f64()
                );
                participant(&m["participant"], "person", &p.id, None, "commenter")
            },
        ),
        case(
            "C9",
            "presence",
            "welcome lists those already there; me is the socket's own participant",
            P,
            |ctx| {
                let (owner, doc) = owner_doc(ctx, "listed")?;
                let a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let b = ctx.connect("b", ctx.ep_session(&owner, &doc))?;
                let w = need(b.welcome.clone(), "welcome")?;
                let a_s = need(a.session(), "a's session")?;
                let list = need(
                    w.get("participants").and_then(Value::as_array).cloned(),
                    "participants array",
                )?;
                let found = need(
                    list.iter()
                        .find(|p| p.get("session").and_then(Value::as_str) == Some(a_s.as_str())),
                    "a in b's participants",
                )?;
                participant(found, "person", &owner.id, None, "owner")?;
                participant(&w["me"], "person", &owner.id, None, "owner")?;
                ensure!(
                    w["me"]["session"].as_str() == b.session().as_deref(),
                    "me.session differs from welcome.session"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "a token socket is an agent with the token's colour",
            P,
            |ctx| {
                let (mut owner, doc) = owner_doc(ctx, "agent")?;
                let (tid, secret) = ctx.token(&mut owner, "edit", None, None)?;
                let mut a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let t = Instant::now();
                let g = ctx.connect("agent", ctx.ep_token(&secret, &doc))?;
                let gs = need(g.session(), "agent session")?;
                let (m, _) = need(
                    a.wait_for(PATIENCE, t, |m| {
                        proto::ty(m) == "join"
                            && m.pointer("/participant/session").and_then(Value::as_str)
                                == Some(gs.as_str())
                    }),
                    "a join for the agent",
                )?;
                participant(&m["participant"], "agent", &owner.id, Some(&tid), "owner")
            },
        ),
        case(
            "C9",
            "presence",
            "the same user keeps the same colour across sessions",
            P,
            |ctx| {
                let (owner, doc) = owner_doc(ctx, "stable colour")?;
                let a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let c1 = a
                    .welcome
                    .as_ref()
                    .and_then(|w| w.pointer("/me/colour").cloned());
                drop(a);
                let b = ctx.connect("b", ctx.ep_session(&owner, &doc))?;
                let c2 = b
                    .welcome
                    .as_ref()
                    .and_then(|w| w.pointer("/me/colour").cloned());
                ensure!(c1.is_some() && c1 == c2, "colours {c1:?} and {c2:?}");
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "an anonymous view-link socket is never listed and its presence is ignored",
            P,
            |ctx| {
                let (mut owner, doc) = owner_doc(ctx, "anon presence")?;
                let l = ctx.link(&mut owner, &doc, "viewer", None)?;
                let mut a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let t = Instant::now();
                let mut z = ctx.connect("anonymous", ctx.ep_link(&l))?;
                let w = need(z.welcome.clone(), "welcome")?;
                ensure!(
                    w.get("me") == Some(&Value::Null),
                    "an anonymous socket's me is {:?}, expected null",
                    w.get("me")
                );
                let zs = z.session();
                z.presence(json!({"cursor": cursor(3.0)}));
                a.pump(Duration::from_millis(1200));
                let joins = a.messages("join").iter().filter(|r| r.at >= t).count();
                ensure!(joins == 0, "the anonymous socket was announced with join");
                if let Some(zs) = zs {
                    ensure!(
                        !a.received.iter().any(|r| is_presence_from(&r.msg, &zs)),
                        "the anonymous socket's presence was relayed"
                    );
                }
                let b = ctx.connect("b", ctx.ep_session(&owner, &doc))?;
                let n = b
                    .welcome
                    .as_ref()
                    .and_then(|w| w["participants"].as_array().map(Vec::len))
                    .unwrap_or(0);
                ensure!(n == 1, "a later welcome lists {n} participants, expected 1 (the anonymous socket is not one)");
                // The anonymous socket still receives others' presence.
                let t2 = Instant::now();
                a.presence(json!({"cursor": cursor(4.0)}));
                let a_s = need(a.session(), "a's session")?;
                ensure!(
                    z.wait_for(PATIENCE, t2, |m| is_presence_from(m, &a_s))
                        .is_some(),
                    "the anonymous socket did not receive presence"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "presence reaches others within 1 s as the sender's whole state",
            P,
            |ctx| {
                let mut s = two(ctx, "relay")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                s.a.presence(json!({"cursor": cursor(5.0)}));
                let (m, at) = need(
                    s.b.wait_for(PATIENCE, t, |m| is_presence_from(m, &a_s)),
                    "a's presence at b",
                )?;
                ensure!(
                    at.duration_since(t) <= WITHIN,
                    "presence came after {:.2} s",
                    at.duration_since(t).as_secs_f64()
                );
                ensure!(
                    m.pointer("/presence/cursor") == Some(&cursor(5.0)),
                    "relayed presence {m}"
                );
                let t = Instant::now();
                s.a.presence(json!({"selection": {"page": "p1", "ids": ["a"]}}));
                let (m, _) = need(
                    s.b.wait_for(PATIENCE, t, |m| is_presence_from(m, &a_s)),
                    "the second presence",
                )?;
                ensure!(
                    m.pointer("/presence/cursor") == Some(&cursor(5.0)),
                    "an absent field changed: {m}"
                );
                ensure!(
                    m.pointer("/presence/selection/ids/0") == Some(&json!("a")),
                    "the selection is missing: {m}"
                );
                let t = Instant::now();
                s.a.presence(json!({"cursor": null}));
                let (m, _) = need(
                    s.b.wait_for(PATIENCE, t, |m| is_presence_from(m, &a_s)),
                    "the third presence",
                )?;
                let c = m.pointer("/presence/cursor");
                ensure!(
                    c.is_none() || c == Some(&Value::Null),
                    "null did not clear the cursor: {m}"
                );
                ensure!(
                    m.pointer("/presence/selection/ids/0") == Some(&json!("a")),
                    "clearing the cursor changed the selection: {m}"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "viewers and commenters may send presence",
            P,
            |ctx| {
                let (mut owner, doc) = owner_doc(ctx, "viewer presence")?;
                let v = ctx.user("viewer p")?;
                ctx.grant(&mut owner, &doc, &v, "viewer")?;
                let mut a = ctx.connect("a", ctx.ep_session(&owner, &doc))?;
                let mut b = ctx.connect("viewer", ctx.ep_session(&v, &doc))?;
                let bs = need(b.session(), "session")?;
                let t = Instant::now();
                b.presence(
                    json!({"viewport": {"page": "p1", "x": 0, "y": 0, "width": 100, "height": 50}}),
                );
                ensure!(
                    a.wait_for(PATIENCE, t, |m| is_presence_from(m, &bs))
                        .is_some(),
                    "a viewer's presence was not relayed"
                );
                ensure!(b.is_open(), "the viewer's socket closed after presence");
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "identity fields in a presence message are ignored",
            P,
            |ctx| {
                let mut s = two(ctx, "spoof")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                s.a.presence(json!({
                "cursor": cursor(1.0), "session": "someone-else",
                "user": {"id": "victim", "name": "Victim"}, "colour": "#000000", "kind": "agent",
            }));
                let (m, _) = need(
                    s.b.wait_for(PATIENCE, t, |m| proto::ty(m) == "presence"),
                    "a presence at b",
                )?;
                ensure!(
                    m.get("session").and_then(Value::as_str) == Some(a_s.as_str()),
                    "the relayed session is {:?}, the sender's is {a_s}",
                    m.get("session")
                );
                for k in ["user", "colour", "kind", "session"] {
                    ensure!(
                        m["presence"].get(k).is_none(),
                        "the relayed presence carries the client's {k:?}: {m}"
                    );
                }
                let c = ctx.connect("c", ctx.ep_session(&s.owner, &s.doc))?;
                let list = c
                    .welcome
                    .as_ref()
                    .and_then(|w| w["participants"].as_array().cloned())
                    .unwrap_or_default();
                let me = need(
                    list.iter()
                        .find(|p| p["session"].as_str() == Some(a_s.as_str())),
                    "a in the list",
                )?;
                participant(me, "person", &s.owner.id, None, "owner")
            },
        ),
        case(
            "C9",
            "presence",
            "at most 10 presence messages a second per sender; the latest state wins",
            P,
            |ctx| {
                let mut s = two(ctx, "throttle")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                // 18 over 1 s: under the incoming limit of 20 a second.
                for i in 0..18 {
                    s.a.presence(json!({"cursor": cursor(f64::from(i))}));
                    std::thread::sleep(Duration::from_millis(55));
                }
                s.b.pump(Duration::from_millis(1200));
                let got: Vec<(Value, Instant)> =
                    s.b.received
                        .iter()
                        .filter(|r| r.at >= t && is_presence_from(&r.msg, &a_s))
                        .map(|r| (r.msg.clone(), r.at))
                        .collect();
                ensure!(!got.is_empty(), "no presence relayed");
                for (i, (_, at)) in got.iter().enumerate() {
                    let n = got[i..]
                        .iter()
                        .take_while(|(_, b)| b.duration_since(*at) < Duration::from_millis(1000))
                        .count();
                    ensure!(
                        n <= 11,
                        "{n} presence messages within one second (at most 10, one of margin)"
                    );
                }
                let last = &got[got.len() - 1].0;
                ensure!(
                    last.pointer("/presence/cursor") == Some(&cursor(17.0)),
                    "the last relayed state is {last}, expected the latest (x 17)"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "presence is never stored: no log row, no version, no state",
            P,
            |ctx| {
                let mut s = two(ctx, "ephemeral")?;
                let before = ctx.storage(&s.doc)?;
                let vb = ctx.versions(&mut s.owner, &s.doc)?.len();
                for i in 0..5 {
                    s.a.presence(json!({"cursor": cursor(f64::from(i)), "following": null}));
                }
                s.b.pump(Duration::from_millis(800));
                let after = ctx.storage(&s.doc)?;
                ensure!(
                    before.get("log_seq") == after.get("log_seq"),
                    "log_seq moved from {:?} to {:?} on presence",
                    before.get("log_seq"),
                    after.get("log_seq")
                );
                ensure!(
                    s.b.broadcasts.is_empty(),
                    "presence produced {} update frames",
                    s.b.broadcasts.len()
                );
                ensure!(
                    ctx.versions(&mut s.owner, &s.doc)?.len() == vb,
                    "presence made a version"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "leave reaches others within 1 s of a close",
            P,
            |ctx| {
                let mut s = two(ctx, "leave")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                s.a.close();
                let (_, at) = need(
                    s.b.wait_for(PATIENCE, t, |m| {
                        proto::ty(m) == "leave" && m["session"].as_str() == Some(a_s.as_str())
                    }),
                    "a leave for the closed socket",
                )?;
                ensure!(
                    at.duration_since(t) <= WITHIN,
                    "leave came after {:.2} s",
                    at.duration_since(t).as_secs_f64()
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "leave reaches others after a dropped connection",
            P,
            |ctx| {
                let mut s = two(ctx, "leave drop")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                s.a.abort();
                ensure!(
                    s.b.wait_for(PATIENCE, t, |m| proto::ty(m) == "leave"
                        && m["session"].as_str() == Some(a_s.as_str()))
                        .is_some(),
                    "no leave after the connection dropped"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "a socket gone silent is closed 4408 and left within 45 s",
            P,
            |ctx| {
                let (owner, doc) = owner_doc(ctx, "leave silent")?;
                let p = Proxy::start(&ctx.server).map_err(Fail::Mismatch)?;
                let mut ep = ctx.ep_session(&owner, &doc);
                ep.via = Some(p.addr);
                let mut a = Client::new("a", ep);
                a.connect().map_err(|e| Fail::Mismatch(e.describe()))?;
                let mut b = ctx.connect("b", ctx.ep_session(&owner, &doc))?;
                let a_s = need(a.session(), "a's session")?;
                let t = Instant::now();
                p.stall_upstream(true);
                let got = b.wait_for(Duration::from_secs(52), t, |m| {
                    proto::ty(m) == "leave" && m["session"].as_str() == Some(a_s.as_str())
                });
                let (_, at) = need(got, "a leave within 45 s (plus margin) of silence")?;
                ensure!(
                    at.duration_since(t) <= Duration::from_secs(47),
                    "leave after {:.1} s",
                    at.duration_since(t).as_secs_f64()
                );
                Ok(())
            },
        )
        .slow(),
        case(
            "C9",
            "presence",
            "a string over 1 KiB closes 4400",
            P,
            |ctx| {
                let mut s = two(ctx, "long string")?;
                s.a.presence(json!({"cursor": {"page": "p".repeat(1100), "x": 1, "y": 1}}));
                expect_close(&mut s.a, 4400, PATIENCE, "a 1.1 KiB page key").map(|_| ())
            },
        ),
        case(
            "C9",
            "presence",
            "a selection of more than 1,000 ids closes 4400",
            P,
            |ctx| {
                let mut s = two(ctx, "big selection")?;
                let ids: Vec<String> = (0..1001).map(|i| format!("e{i}")).collect();
                s.a.presence(json!({"selection": {"page": "p1", "ids": ids}}));
                expect_close(&mut s.a, 4400, PATIENCE, "1,001 selected ids").map(|_| ())
            },
        ),
        case(
            "C9",
            "presence",
            "a cursor coordinate that is not a number closes 4400",
            P,
            |ctx| {
                let mut s = two(ctx, "bad number")?;
                s.a.presence(json!({"cursor": {"page": "p1", "x": "left", "y": 1}}));
                expect_close(&mut s.a, 4400, PATIENCE, "x as a string").map(|_| ())
            },
        ),
        case(
            "C9",
            "presence",
            "following is relayed with the followed session",
            P,
            |ctx| {
                let mut s = two(ctx, "follow")?;
                let a_s = need(s.a.session(), "a's session")?;
                let b_s = need(s.b.session(), "b's session")?;
                let t = Instant::now();
                s.a.presence(json!({"following": b_s}));
                let (m, _) = need(
                    s.b.wait_for(PATIENCE, t, |m| is_presence_from(m, &a_s)),
                    "a's presence",
                )?;
                ensure!(
                    m.pointer("/presence/following").and_then(Value::as_str) == Some(b_s.as_str()),
                    "following relayed as {m}"
                );
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "a client sending 100 presence a second: others still get at most 10 a second",
            P,
            |ctx| {
                let mut s = two(ctx, "flood relay")?;
                let a_s = need(s.a.session(), "a's session")?;
                let t = Instant::now();
                for i in 0..100 {
                    s.a.presence(json!({"cursor": cursor(f64::from(i))}));
                    std::thread::sleep(Duration::from_millis(10));
                }
                s.b.pump(Duration::from_millis(1200));
                let got: Vec<Instant> =
                    s.b.received
                        .iter()
                        .filter(|r| r.at >= t && is_presence_from(&r.msg, &a_s))
                        .map(|r| r.at)
                        .collect();
                ensure!(!got.is_empty(), "nothing relayed");
                for (i, at) in got.iter().enumerate() {
                    let n = got[i..]
                        .iter()
                        .take_while(|b| b.duration_since(*at) < Duration::from_millis(1000))
                        .count();
                    ensure!(
                        n <= 11,
                        "{n} presence messages within one second (at most 10, one of margin)"
                    );
                }
                ensure!(s.a.is_open(), "the sender was closed");
                Ok(())
            },
        ),
        case(
            "C9",
            "presence",
            "a document reopened after everyone left has no stale participants or presence",
            P,
            |ctx| {
                let mut s = two(ctx, "reopened")?;
                s.a.presence(
                    json!({"cursor": cursor(9.0), "selection": {"page": "p1", "ids": ["a"]}}),
                );
                s.b.pump(Duration::from_millis(500));
                s.a.close();
                s.b.close();
                std::thread::sleep(Duration::from_millis(500));
                let c = ctx.connect("c", ctx.ep_session(&s.owner, &s.doc))?;
                let list = c
                    .welcome
                    .as_ref()
                    .and_then(|w| w["participants"].as_array().cloned())
                    .unwrap_or_default();
                let mine = c.session();
                let others: Vec<&Value> = list
                    .iter()
                    .filter(|p| p["session"].as_str() != mine.as_deref())
                    .collect();
                ensure!(
                    others.is_empty(),
                    "the welcome lists {} participants from closed sockets",
                    others.len()
                );
                let me = c
                    .welcome
                    .as_ref()
                    .map(|w| w["me"]["presence"].clone())
                    .unwrap_or(Value::Null);
                ensure!(
                    me.is_null()
                        || me
                            .as_object()
                            .is_some_and(|o| o.values().all(Value::is_null)),
                    "a new socket starts with presence {me}"
                );
                Ok(())
            },
        ),
    ]
}
