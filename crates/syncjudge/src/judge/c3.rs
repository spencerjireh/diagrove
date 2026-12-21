//! C3: nothing acknowledged is lost; the server holds up (08 "Persistence";
//! 12-evals C3, O4). The kill cases need `--server-cmd` (or the stub).

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::User;

use super::c6::owner_doc;
use super::{add_shape, case, ensure, need, Case, Check, Ctx, Fail, PATIENCE};
use crate::client::{holds_all, Answer, Client};
use crate::rng::Rng;

const P: &str = "08 Sync protocol contract, Persistence";

fn control(ctx: &Ctx) -> Result<&std::sync::Arc<dyn super::Control>, Fail> {
    ctx.control
        .as_ref()
        .ok_or_else(|| Fail::Skip("needs --server-cmd".into()))
}

fn restart(ctx: &Ctx) -> Check {
    let c = control(ctx)?;
    c.kill().map_err(Fail::Mismatch)?;
    c.start().map_err(Fail::Mismatch)?;
    Ok(())
}

/// Every change of every acknowledged update of `c` is in a fresh client's
/// state (O4).
fn nothing_acked_lost(ctx: &Ctx, u: &User, doc: &str, clients: &[&Client]) -> Check {
    let fresh = ctx.connect("fresh", ctx.ep_session(u, doc))?;
    let fv = need(fresh.vv(), "the fresh client's vv")?;
    let mut lost = 0;
    let mut acked = 0;
    for c in clients {
        for s in &c.sent {
            if matches!(s.answer, Some((Answer::Ack(_), _))) {
                acked += 1;
                if !holds_all(&fv, &s.spans) {
                    lost += 1;
                }
            }
        }
    }
    ensure!(acked > 0, "setup: nothing was acknowledged");
    ensure!(
        lost == 0,
        "{lost} of {acked} acknowledged updates are missing after the restart"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C3", "durability", "a kill right after the acks loses nothing acknowledged", P, |ctx| {
            let (u, d) = owner_doc(ctx, "kill after ack")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            super::edits(&mut c, 15, "k")?;
            restart(ctx)?;
            nothing_acked_lost(ctx, &u, &d, &[&c])
        })
        .kills(),
        case("C3", "durability", "kills at random moments in a stream of edits lose nothing acknowledged", P, |ctx| {
            let (u, d) = owner_doc(ctx, "kill random")?;
            let mut rng = Rng::new(ctx.opts.seed ^ 0xc3);
            let mut all = Vec::new();
            for round in 0..3 {
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                for i in 0..25 {
                    add_shape(&mut c, None, &format!("r{round}-{i}"));
                    if rng.chance(0.3) {
                        c.pump(Duration::from_millis(rng.below(15) as u64));
                    }
                }
                c.pump(Duration::from_millis(rng.below(60) as u64));
                restart(ctx)?;
                c.pump(Duration::from_millis(50));
                all.push(c);
            }
            let refs: Vec<&Client> = all.iter().collect();
            nothing_acked_lost(ctx, &u, &d, &refs)
        })
        .kills(),
        case("C3", "durability", "a kill after compaction keeps the snapshot and the log after it", P, |ctx| {
            let (u, d) = owner_doc(ctx, "kill compaction")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            super::edits(&mut c, 6, "before")?;
            let s = ctx.compact(&d)?;
            ensure!(s["log_rows"].as_u64() == Some(0), "compaction left {} log rows", s["log_rows"]);
            super::edits(&mut c, 6, "after")?;
            let s = ctx.storage(&d)?;
            ensure!(s["log_rows"].as_u64().is_some_and(|n| n > 0), "the edits after compaction are not in the log: {s}");
            restart(ctx)?;
            nothing_acked_lost(ctx, &u, &d, &[&c])
        })
        .kills(),
        case("C3", "durability", "compaction keeps every row it deletes", P, |ctx| {
            let (u, d) = owner_doc(ctx, "compaction tail")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            super::edits(&mut c, 8, "tail")?;
            let _ = ctx.compact(&d)?;
            restart(ctx)?;
            nothing_acked_lost(ctx, &u, &d, &[&c])
        })
        .kills(),
        case("C3", "durability", "after a history trim a client with an older vv is reset 4409; the state survives a kill", P, |ctx| {
            let (u, d) = owner_doc(ctx, "trim")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let old = need(c.replica.as_ref(), "replica")?.snapshot();
            let old_peer = need(c.peer(), "peer")?;
            let (page, _) = need(super::page_and_layer(&c), "page")?;
            // History far bigger than the state: one label rewritten whole
            // ten times with 1 MB that does not compress.
            let mut len = need(c.replica.as_ref().and_then(|r| r.page(&page).and_then(|p| p.get("a").map(|e| e.label.chars().count()))), "a's label")?;
            for i in 0..10 {
                let label = super::docs::noise(1_000_000, i);
                ensure!(c.edit(vec![diagrove_replica::Op::SpliceLabel { page: page.clone(), id: "a".into(), at: 0, delete: len, insert: label }]), "edit failed");
                len = 1_000_000;
                ensure!(c.settle(Duration::from_secs(30)), "no ack");
            }
            let s = ctx.compact(&d)?;
            ensure!(s["trimmed"] == true, "the history was not trimmed: {s}");
            let mut stale = Client::new("stale", ctx.ep_session(&u, &d));
            stale.replica = diagrove_replica::Replica::load(&old, old_peer).ok();
            match stale.connect() {
                Err(crate::client::ConnectError::Closed(cl)) => ensure!(cl.code == 4409, "a client with a vv older than the trim was closed {} {:?}, expected 4409", cl.code, cl.reason),
                Ok(()) => return super::fail("a client with a vv older than the trim was welcomed"),
                Err(e) => return super::fail(format!("the stale client: {}", e.describe())),
            }
            if ctx.control.is_some() {
                restart(ctx)?;
                nothing_acked_lost(ctx, &u, &d, &[&c])?;
            }
            Ok(())
        }),
        case("C3", "load", "documents and sockets stepped up: every update acknowledged and delivered; latency recorded", P, |ctx| {
            let mut sockets: Vec<(Client, usize)> = Vec::new();
            let mut owners = Vec::new();
            for k in 0..4 {
                let (u, d) = owner_doc(ctx, &format!("load {k}"))?;
                for j in 0..4 {
                    sockets.push((ctx.connect(&format!("d{k}s{j}"), ctx.ep_session(&u, &d))?, k));
                }
                owners.push((u, d));
            }
            let t = Instant::now();
            for round in 0..20 {
                for (c, _) in sockets.iter_mut() {
                    add_shape(c, None, &format!("l{round}"));
                }
                for (c, _) in sockets.iter_mut() {
                    c.pump(Duration::from_millis(5));
                }
            }
            for (c, _) in sockets.iter_mut() {
                ensure!(c.settle(Duration::from_secs(20)), "{}: not every update was answered", c.name);
            }
            let end = Instant::now() + PATIENCE * 2;
            loop {
                let done = (0..4).all(|k| {
                    let vs: Vec<_> = sockets.iter().filter(|(_, d)| *d == k).map(|(c, _)| c.vv()).collect();
                    vs.windows(2).all(|w| w[0] == w[1])
                });
                if done || Instant::now() >= end {
                    break;
                }
                for (c, _) in sockets.iter_mut() {
                    c.pump(Duration::from_millis(5));
                }
            }
            let mut m = ctx.metrics();
            for (c, k) in &sockets {
                for s in &c.sent {
                    if let Some((Answer::Ack(Some(seq)), at)) = &s.answer {
                        m.ack_ms.push(at.duration_since(s.at).as_secs_f64() * 1000.0);
                        for (o, k2) in &sockets {
                            if k2 == k && o.name != c.name {
                                if let Some(b) = o.broadcasts.iter().find(|b| b.log_seq == *seq) {
                                    m.broadcast_ms.push(b.at.saturating_duration_since(s.at).as_secs_f64() * 1000.0);
                                }
                            }
                        }
                    }
                }
            }
            drop(m);
            for k in 0..4 {
                let vs: Vec<_> = sockets.iter().filter(|(_, d)| *d == k).map(|(c, _)| c.vv()).collect();
                ensure!(vs.windows(2).all(|w| w[0] == w[1]), "document {k}: the sockets did not converge within {:.0} s", t.elapsed().as_secs_f64());
            }
            let bad: usize = sockets.iter().map(|(c, _)| c.sent.iter().filter(|s| !matches!(s.answer, Some((Answer::Ack(_), _)))).count()).sum();
            ensure!(bad == 0, "{bad} updates were not acknowledged");
            let _ = owners;
            Ok(())
        }),
    ]
}
