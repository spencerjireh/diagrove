//! C10: limits hold (08 "Limits", the upgrade checks 5 and 6).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::c6::owner_doc;
use super::{case, docs, ensure, expect_close, fail, need, Case, Check, Ctx, Fail, PATIENCE};
use crate::client::{Answer, Client};
use crate::proto::{self, MAX_BINARY, MAX_TEXT};
use crate::ws::{self, Dialed};

const LIMITS: &str = "08 Sync protocol contract, Limits";
const UPGRADE: &str = "08 Sync protocol contract, Connecting (checks 5 and 6)";

fn refused_busy(ctx: &Ctx, ep: crate::client::Endpoint, status: u16, code: &str) -> Check {
    let _ = ctx;
    match ws::dial(&ep.dial()) {
        Dialed::Refused(r) => {
            ensure!(
                r.status == status && r.error_code().as_deref() == Some(code),
                "expected {status} {code}, got {}",
                r.describe()
            );
            ensure!(
                r.header("retry-after").is_some(),
                "{status} {code} without Retry-After"
            );
            Ok(())
        }
        Dialed::Open(mut w) => {
            w.close();
            fail(format!(
                "the upgrade was accepted, expected {status} {code}"
            ))
        }
        Dialed::Failed(e) => fail(format!("the upgrade failed: {e}")),
    }
}

/// Sends `n` edits back to back (new shapes with `label`-byte labels, or a
/// short label change when `label` is 0) and returns how long the answers
/// took.
fn burst(c: &mut Client, n: usize, label: usize) -> Result<Duration, Fail> {
    let (page, layer) = need(super::page_and_layer(c), "page")?;
    let t = Instant::now();
    let from = c.sent.len();
    for i in 0..n {
        let op = if label == 0 {
            diagrove_replica::Op::SetLabel {
                page: page.clone(),
                id: "a".into(),
                text: format!("{i:06}"),
            }
        } else {
            let text: String = format!("{i:06}") + &"y".repeat(label);
            diagrove_replica::Op::CreateElement {
                page: page.clone(),
                id: Some(format!("burst{i}")),
                parent: layer.clone(),
                place: diagrove_replica::Place::Top,
                init: Box::new(diagrove_replica::ElementInit::shape(
                    "",
                    &text,
                    diagrove_geom::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 10.0,
                        height: 10.0,
                    },
                )),
            }
        };
        ensure!(c.edit(vec![op]), "a local edit failed");
    }
    ensure!(
        c.settle(Duration::from_secs(60)),
        "not every frame was answered within 60 s (open: {})",
        c.is_open()
    );
    let bad = c.sent[from..]
        .iter()
        .filter(|s| !matches!(s.answer, Some((Answer::Ack(_), _))))
        .count();
    ensure!(bad == 0, "{bad} of {n} frames were not acknowledged");
    Ok(t.elapsed())
}

/// `shapes` labels of about 1 MB written over sync.
fn grow(c: &mut Client, shapes: usize, fill: char) -> Check {
    let (page, layer) = need(super::page_and_layer(c), "page")?;
    for i in 0..shapes {
        let label: String = std::iter::repeat_n(fill, 1_000_000).collect();
        ensure!(
            c.edit(vec![diagrove_replica::Op::CreateElement {
                page: page.clone(),
                id: Some(format!("g{fill}{i}")),
                parent: layer.clone(),
                place: diagrove_replica::Place::Top,
                init: Box::new(diagrove_replica::ElementInit::shape(
                    "",
                    &label,
                    diagrove_geom::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 10.0,
                        height: 10.0
                    }
                )),
            }]),
            "a local edit failed"
        );
        ensure!(
            c.settle(Duration::from_secs(30)),
            "a 1 MB label was not answered"
        );
    }
    ensure!(
        c.sent
            .iter()
            .all(|s| matches!(s.answer, Some((Answer::Ack(_), _)))),
        "a big label was refused"
    );
    Ok(())
}

fn role_reason(c: &mut Client, since: Instant, readonly: bool, reason: Option<&str>) -> Check {
    let want_reason = reason.map(Value::from).unwrap_or(Value::Null);
    let got = c.wait_for(PATIENCE * 2, since, |m| {
        proto::ty(m) == "role"
            && m["readonly"] == json!(readonly)
            && m["readonly_reason"] == want_reason
    });
    ensure!(
        got.is_some(),
        "no role message with readonly {readonly} and reason {reason:?} (got {:?})",
        c.messages("role").last().map(|r| r.msg.to_string())
    );
    Ok(())
}

fn welcome_reason(c: &Client) -> (Option<bool>, Value) {
    let w = c.welcome.clone().unwrap_or(Value::Null);
    (w["readonly"].as_bool(), w["readonly_reason"].clone())
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C10", "limits", "a binary frame over 4 MiB closes 4413 with no answer", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "big frame")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let before = ctx.storage(&d)?;
            c.seq += 1;
            let frame = proto::client_update(c.seq, &vec![0u8; MAX_BINARY]);
            ensure!(c.ws.as_mut().is_some_and(|w| w.send_binary(frame)), "setup: sending failed");
            expect_close(&mut c, 4413, PATIENCE * 2, "a 4 MiB + 5 byte frame")?;
            ensure!(c.messages("ack").is_empty() && c.messages("reject").is_empty() && c.messages("nack").is_empty(), "the frame was answered");
            ensure!(ctx.storage(&d)?.get("log_seq") == before.get("log_seq"), "log_seq moved");
            Ok(())
        }),
        case("C10", "limits", "a text frame over 64 KiB closes 4413", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "big text")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let msg = json!({"type": "ping", "id": "x".repeat(MAX_TEXT)}).to_string();
            ensure!(c.ws.as_mut().is_some_and(|w| w.send_text(&msg)), "setup: sending failed");
            expect_close(&mut c, 4413, PATIENCE, "a 64 KiB + text frame").map(|_| ())
        }),
        case("C10", "limits", "a binary frame of exactly 4 MiB is not closed 4413", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "4 MiB frame")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            c.seq += 1;
            let frame = proto::client_update(c.seq, &vec![0u8; MAX_BINARY - 5]);
            ensure!(frame.len() == MAX_BINARY, "setup: frame of {} bytes", frame.len());
            ensure!(c.ws.as_mut().is_some_and(|w| w.send_binary(frame)), "setup: sending failed");
            let end = Instant::now() + PATIENCE * 2;
            while c.messages("reject").is_empty() && c.is_open() && Instant::now() < end {
                c.pump(Duration::from_millis(50));
            }
            ensure!(c.last_close().is_none_or(|cl| cl.code != 4413), "a frame of exactly 4 MiB closed 4413");
            ensure!(!c.messages("reject").is_empty(), "the 4 MiB of zeros was not rejected invalid");
            Ok(())
        }),
        case("C10", "limits", "update frames beyond the burst of 120 are slowed to 30 a second, none dropped", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "update rate")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let took = burst(&mut c, 210, 0)?;
            // 90 frames past the burst at 30 a second: 3 s; one of margin.
            ensure!(took >= Duration::from_secs(2), "210 frames were all answered in {:.2} s; the rate is 30 a second after a burst of 120", took.as_secs_f64());
            ensure!(c.is_open(), "the socket closed");
            Ok(())
        }),
        case("C10", "limits", "update bytes beyond the 8 MiB burst are slowed to 2 MiB a second", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "byte rate")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            // 14 updates of about 900 KB: 12.6 MB, 4.6 MB past the burst.
            let took = burst(&mut c, 14, 900_000)?;
            ensure!(took >= Duration::from_millis(1500), "12.6 MB were answered in {:.2} s; the rate is 2 MiB a second after 8 MiB", took.as_secs_f64());
            Ok(())
        }),
        case("C10", "limits", "a frame waiting more than 10 s for the rate closes 4429", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "4429")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let (page, _) = need(super::page_and_layer(&c), "page")?;
            // 120 + 30 x 12 frames: the last waits about 12 s.
            for i in 0..480 {
                c.edit(vec![diagrove_replica::Op::SetLabel { page: page.clone(), id: "a".into(), text: format!("r{i}") }]);
            }
            let got = c.wait_close(Duration::from_secs(25));
            match got {
                Some((cl, _)) => ensure!(cl.code == 4429 && cl.reason == "rate_limited", "closed {} {:?}, expected 4429 rate_limited", cl.code, cl.reason),
                None => return fail("480 frames at once did not close 4429"),
            }
            Ok(())
        })
        .slow(),
        case("C10", "limits", "presence beyond 20 a second is dropped silently, the socket stays open", LIMITS, |ctx| {
            let (u, d) = owner_doc(ctx, "presence flood")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = ctx.connect("b", ctx.ep_session(&u, &d))?;
            for i in 0..200 {
                a.presence(json!({"cursor": {"page": "p1", "x": i, "y": 0}}));
            }
            b.pump(Duration::from_millis(1500));
            a.pump(Duration::from_millis(100));
            ensure!(a.is_open(), "the socket closed: {:?}", a.last_close());
            ensure!(a.messages("error").is_empty(), "the server answered the excess");
            Ok(())
        }),
        case("C10", "limits", "the 51st socket on a document is 503 busy", UPGRADE, |ctx| {
            let (mut o, d) = owner_doc(ctx, "doc cap")?;
            let mut users = vec![];
            for i in 0..2 {
                let p = ctx.user(&format!("doc cap {i}"))?;
                ctx.grant(&mut o, &d, &p, "viewer")?;
                users.push(p);
            }
            let mut held = Vec::new();
            for i in 0..50 {
                let ep = match i / 20 {
                    0 => ctx.ep_session(&o, &d),
                    1 => ctx.ep_session(&users[0], &d),
                    _ => ctx.ep_session(&users[1], &d),
                };
                held.push(ctx.connect(&format!("s{i}"), ep)?);
            }
            let p = ctx.user("doc cap extra")?;
            ctx.grant(&mut o, &d, &p, "viewer")?;
            refused_busy(ctx, ctx.ep_session(&p, &d), 503, "busy")?;
            held.pop();
            std::thread::sleep(Duration::from_millis(300));
            let mut again = Client::new("again", ctx.ep_session(&p, &d));
            let r = again.connect();
            ensure!(r.is_ok(), "after one socket closed, a new one is still refused: {}", r.err().map(|e| e.describe()).unwrap_or_default());
            Ok(())
        }),
        case("C10", "limits", "the 21st socket of one user is 503 busy", UPGRADE, |ctx| {
            let mut u = ctx.user("user cap")?;
            let d1 = ctx.create(&mut u, &docs::base("cap 1"))?;
            let d2 = ctx.create(&mut u, &docs::base("cap 2"))?;
            let mut held = Vec::new();
            for i in 0..20 {
                held.push(ctx.connect(&format!("s{i}"), ctx.ep_session(&u, if i % 2 == 0 { &d1 } else { &d2 }))?);
            }
            refused_busy(ctx, ctx.ep_session(&u, &d1), 503, "busy")
        }),
        case("C10", "limits", "the 21st socket of one token is 503 busy", UPGRADE, |ctx| {
            let (mut u, d) = owner_doc(ctx, "token cap")?;
            let (_, secret) = ctx.token(&mut u, "read", None, None)?;
            let mut held = Vec::new();
            for i in 0..20 {
                held.push(ctx.connect(&format!("t{i}"), ctx.ep_token(&secret, &d))?);
            }
            refused_busy(ctx, ctx.ep_token(&secret, &d), 503, "busy")
        }),
        case("C10", "limits", "new sockets beyond DIAGROVE_RATE_SYNC are 429 rate_limited", UPGRADE, |ctx| {
            let (u, d) = owner_doc(ctx, "sync rate")?;
            let n = crate::setup::SYNC_RATE_COUNT;
            for i in 0..n {
                match ws::dial(&ctx.ep_session(&u, &d).dial()) {
                    Dialed::Open(mut w) => w.abort(),
                    Dialed::Refused(r) => return fail(format!("socket {} of {n} was refused: {}", i + 1, r.describe())),
                    Dialed::Failed(e) => return fail(format!("socket {} failed: {e}", i + 1)),
                }
                if i % 15 == 14 {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            refused_busy(ctx, ctx.ep_session(&u, &d), 429, "rate_limited")
        }),
        case("C10", "limits", "a sealed text over 10 MB makes the document read-only (too_large) until a restore makes it smaller", LIMITS, |ctx| {
            let (mut u, d) = owner_doc(ctx, "too large")?;
            let first = ctx.meta_version(&mut u, &d)?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            grow(&mut c, 11, 'q')?;
            let t = Instant::now();
            // Seal before read.
            let _ = u.b.get(&format!("/api/documents/{d}"));
            role_reason(&mut c, t, true, Some("too_large"))?;
            let mut n = ctx.connect("n", ctx.ep_session(&u, &d))?;
            let (ro, why) = welcome_reason(&n);
            ensure!(ro == Some(true) && why == json!("too_large"), "a new socket's welcome has readonly {ro:?} reason {why}");
            // The client holds edits while read-only; send one anyway.
            let f = need(super::hostile::Forge::of(&n, None), "forge")?;
            need(f.layer().and_then(|l| f.new_node(Some(l), "while-too-large", 1)), "forge")?;
            n.send_update(f.finish(), true, false);
            n.settle(PATIENCE);
            ensure!(matches!(n.sent.last().and_then(|s| s.answer.clone()), Some((Answer::Reject(code, _), _)) if code == "too_large"), "an update was answered {:?}, expected reject too_large", n.sent.last().and_then(|s| s.answer.clone()));
            let t = Instant::now();
            let r = u.b.post_empty(&format!("/api/documents/{d}/versions/{first}/restore"));
            ensure!(r.status == 201, "restoring the first version answered {} {}", r.status, r.text_body());
            role_reason(&mut c, t, false, None)?;
            let n2 = ctx.connect("n2", ctx.ep_session(&u, &d))?;
            let (ro, _) = welcome_reason(&n2);
            ensure!(ro == Some(false), "after the restore a new socket is still read-only");
            Ok(())
        }),
        case("C10", "limits", "over the owner's byte quota every document is read-only (quota_exceeded) until under it again", LIMITS, |ctx| {
            let mut u = ctx.user("quota")?;
            let a = ctx.create(&mut u, &docs::base("quota a"))?;
            let b = ctx.create(&mut u, &docs::base("quota b"))?;
            let quota = ctx.auth.setup.quota_bytes as usize;
            // Whole-document saves up to under 90 % of the quota, each under 10 MB.
            let per = 9_000_000usize;
            let saves = (quota * 9 / 10) / per;
            for (i, fill) in ['h', 'i', 'j', 'k', 'l'].into_iter().take(saves).enumerate() {
                let (v, _) = ctx.read(&mut u, &b)?;
                let r = ctx.put(&mut u, &b, v, &docs::big(9, per / 9 - 200, fill));
                ensure!(r.status == 200 || r.status == 201, "setup: save {} answered {} {}", i + 1, r.status, r.text_body());
            }
            // Live edits then a seal take it over.
            let mut c = ctx.connect("c", ctx.ep_session(&u, &b))?;
            let mut other = ctx.connect("other", ctx.ep_session(&u, &a))?;
            let (page, _) = need(super::page_and_layer(&c), "page")?;
            // Replace the saved shapes by new ones (no text diffs of 1 MB labels).
            let ids: Vec<String> = (0..9).map(|i| format!("s{i}")).collect();
            ensure!(c.edit(vec![diagrove_replica::Op::DeleteElements { page: page.clone(), ids, include_edges: true }]), "deleting the saved shapes failed");
            ensure!(c.settle(Duration::from_secs(30)), "the delete was not answered");
            grow(&mut c, 9, 'z')?;
            let t = Instant::now();
            let _ = u.b.get(&format!("/api/documents/{b}"));
            role_reason(&mut c, t, true, Some("quota_exceeded"))?;
            other.pump(Duration::from_millis(10));
            let n = ctx.connect("n", ctx.ep_session(&u, &a))?;
            let (ro, why) = welcome_reason(&n);
            ensure!(ro == Some(true) && why == json!("quota_exceeded"), "a new socket on the owner's other document: readonly {ro:?} reason {why}");
            let r = u.b.delete(&format!("/api/documents/{b}"));
            ensure!(r.status == 204, "deleting the big document answered {}", r.status);
            let n2 = ctx.connect("n2", ctx.ep_session(&u, &a))?;
            let (ro, why) = welcome_reason(&n2);
            ensure!(ro == Some(false), "under quota again, a new socket is still read-only ({why})");
            Ok(())
        }),
        case("C10", "limits", "anonymous upgrades beyond DIAGROVE_RATE_SYNC from one IP are 429; another IP is not limited", UPGRADE, |ctx| {
            let (mut u, d) = owner_doc(ctx, "anon rate")?;
            let l = ctx.link(&mut u, &d, "viewer", None)?;
            let ip = |a: u64| format!("10.{}.{}.{}", 64 + (a >> 16) % 64, (a >> 8) % 256, a % 256);
            let seed = crate::rng::Rng::fresh_seed();
            let (one, two) = (ip(seed), ip(seed.wrapping_add(1)));
            let ep = |who: &str| {
                let mut e = ctx.ep_link(&l);
                e.forwarded_for = Some(who.to_owned());
                e
            };
            let n = crate::setup::SYNC_RATE_COUNT;
            for i in 0..n {
                match ws::dial(&ep(&one).dial()) {
                    Dialed::Open(mut w) => w.abort(),
                    Dialed::Refused(r) => return fail(format!("anonymous socket {} of {n} was refused: {}", i + 1, r.describe())),
                    Dialed::Failed(e) => return fail(format!("anonymous socket {} failed: {e}", i + 1)),
                }
                if i % 15 == 14 {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            refused_busy(ctx, ep(&one), 429, "rate_limited")?;
            match ws::dial(&ep(&two).dial()) {
                Dialed::Open(mut w) => {
                    w.abort();
                    Ok(())
                }
                Dialed::Refused(r) => fail(format!("another IP was refused too: {}", r.describe())),
                Dialed::Failed(e) => fail(format!("another IP failed: {e}")),
            }
        }),
    ]
}
