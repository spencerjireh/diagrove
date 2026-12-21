//! C7: refused updates never land (08 "Updates, acks and nacks", order of
//! checks; "Validation" V1 to V7; "Peers"; 12-evals O5).

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::User;
use loro::{ExportMode, LoroMap, LoroValue};
use serde_json::Value;

use super::c6::owner_doc;
use super::hostile::{nums, Forge};
use super::{case, ensure, expect_close, fail, need, undecided, Case, Check, Ctx, Fail, PATIENCE};
use crate::client::{holds_any, spans, Answer, Client, ConnectError, Spans};

const ORDER: &str = "08 Sync protocol contract, Updates, acks and nacks (order of checks)";
const V: &str = "08 Sync protocol contract, Validation";
const PEERS: &str = "08 Sync protocol contract, Peers";

#[derive(Clone, Copy)]
enum Who {
    Editor,
    Viewer,
    Commenter,
    ReadToken,
    /// An `edit` token whose user is only a viewer.
    EditTokenOfViewer,
    Anonymous,
    /// An editor lowered to viewer while connected.
    Lowered,
}

struct Scene {
    owner: User,
    doc: String,
    observer: Client,
    h: Client,
}

fn scene(ctx: &Ctx, what: &str, who: Who) -> Result<Scene, Fail> {
    let (mut owner, doc) = owner_doc(ctx, what)?;
    let observer = ctx.connect("observer", ctx.ep_session(&owner, &doc))?;
    let h = match who {
        Who::Anonymous => {
            let l = ctx.link(&mut owner, &doc, "viewer", None)?;
            ctx.connect("anonymous", ctx.ep_link(&l))?
        }
        Who::ReadToken => {
            let (_, t) = ctx.token(&mut owner, "read", None, None)?;
            ctx.connect("read token", ctx.ep_token(&t, &doc))?
        }
        Who::EditTokenOfViewer => {
            let mut p = ctx.user(&format!("{what} agent"))?;
            ctx.grant(&mut owner, &doc, &p, "viewer")?;
            let (_, t) = ctx.token(&mut p, "edit", None, None)?;
            ctx.connect("edit token of a viewer", ctx.ep_token(&t, &doc))?
        }
        Who::Editor | Who::Viewer | Who::Commenter | Who::Lowered => {
            let p = ctx.user(&format!("{what} h"))?;
            let role = match who {
                Who::Viewer => "viewer",
                Who::Commenter => "commenter",
                _ => "editor",
            };
            let g = ctx.grant(&mut owner, &doc, &p, role)?;
            let mut c = ctx.connect("h", ctx.ep_session(&p, &doc))?;
            if let Who::Lowered = who {
                let t = Instant::now();
                ctx.change_grant(&mut owner, &doc, &g, "viewer")?;
                ensure!(
                    c.wait_for(PATIENCE, t, |m| crate::proto::ty(m) == "role")
                        .is_some(),
                    "setup: no role message after lowering the grant"
                );
            }
            c
        }
    };
    Ok(Scene {
        owner,
        doc,
        observer,
        h,
    })
}

fn overlaps(a: &Spans, b: &Spans) -> bool {
    a.iter()
        .any(|(p, (s, e))| b.get(p).is_some_and(|(s2, e2)| s < e2 && s2 < e))
}

/// Sends `bytes` from the scene's hostile socket and judges the refusal:
/// the code, the close 4409, nothing in anyone's state (O5), the peer
/// retired.
fn judge(ctx: &Ctx, s: &mut Scene, bytes: Vec<u8>, codes: &[&str]) -> Check {
    ensure!(!bytes.is_empty(), "setup: the forged update is empty");
    let peer = s.h.peer();
    let i = s.h.send_update(bytes, true, false);
    let end = Instant::now() + PATIENCE * 3;
    while s.h.sent[i].answer.is_none() && s.h.is_open() && Instant::now() < end {
        s.h.pump(Duration::from_millis(30));
    }
    // Only the changes the server did not already hold count (a snapshot
    // carries the whole history).
    let known = s.h.vv().unwrap_or_default();
    let sp: Spans = s.h.sent[i]
        .spans
        .iter()
        .filter_map(|(p, (st, e))| {
            let st = (*st).max(known.get(p).copied().unwrap_or(0));
            (*e > st).then_some((*p, (st, *e)))
        })
        .collect();
    match s.h.sent[i].answer.clone() {
        Some((Answer::Reject(code, _), _)) => ensure!(
            codes.contains(&code.as_str()),
            "rejected with {code:?}, expected {}",
            codes.join(" or ")
        ),
        Some((a, _)) => {
            return fail(format!(
                "answered {a:?}, expected reject {}",
                codes.join(" or ")
            ))
        }
        None => {
            return fail(format!(
                "no answer (socket open: {}), expected reject {}",
                s.h.is_open(),
                codes.join(" or ")
            ))
        }
    }
    expect_close(&mut s.h, 4409, PATIENCE, "after the reject")?;
    s.observer.pump(Duration::from_millis(700));
    let leaked: Vec<u64> = s
        .observer
        .broadcasts
        .iter()
        .filter(|b| overlaps(&spans(&b.bytes), &sp))
        .map(|b| b.log_seq)
        .collect();
    ensure!(
        leaked.is_empty(),
        "the refused update reached another socket (log_seq {leaked:?})"
    );
    let fresh = ctx.connect("fresh", ctx.ep_session(&s.owner, &s.doc))?;
    let fv = need(fresh.vv(), "the fresh client's vv")?;
    ensure!(
        !holds_any(&fv, &sp),
        "a fresh client's state holds changes of the refused update"
    );
    // The peer is retired: a hello with it is refused.
    if let Some(p) = peer {
        let mut again = Client::new("again", s.h.ep.clone());
        let r = need(s.h.replica.as_ref(), "replica")?;
        again.replica = diagrove_replica::Replica::load(&r.snapshot(), p).ok();
        match again.connect() {
            Err(ConnectError::Closed(c)) if c.code == 4409 && c.reason == "peer" => {}
            Err(ConnectError::Closed(c)) => {
                return fail(format!(
                    "a hello with the rejected peer closed {} {:?}, expected 4409 peer",
                    c.code, c.reason
                ))
            }
            Ok(()) => return fail("the rejected peer was accepted again: it was not retired"),
            Err(e) => {
                return fail(format!(
                    "reconnecting with the rejected peer: {}",
                    e.describe()
                ))
            }
        }
    }
    Ok(())
}

/// A forged update from the hostile socket's own state, as its peer.
fn forged(
    s: &Scene,
    peer: Option<u64>,
    f: impl FnOnce(&Forge) -> Option<()>,
) -> Result<Vec<u8>, Fail> {
    let forge = need(
        Forge::of(&s.h, peer),
        "a copy of the hostile client's state",
    )?;
    need(f(&forge), "setup: the forged write")?;
    Ok(forge.finish())
}

fn honest_shape(f: &Forge) -> Option<()> {
    let layer = f.layer()?;
    let t = f.new_node(Some(layer), "judge-honest", 1)?;
    f.meta(t).insert("geo", true).ok()?;
    Some(())
}

fn refusal(
    what: &'static str,
    who: Who,
    codes: &'static [&'static str],
    cites: &'static str,
    f: fn(&Forge) -> Option<()>,
) -> Case {
    case("C7", "refusals", what, cites, move |ctx| {
        let mut s = scene(ctx, what, who)?;
        let peer = if matches!(who, Who::Anonymous) {
            Some(0x5eed_0bad_0000_0001)
        } else {
            None
        };
        let bytes = forged(&s, peer, f)?;
        judge(ctx, &mut s, bytes, codes)
    })
}

fn rule(what: &'static str, f: fn(&Forge) -> Option<()>) -> Case {
    refusal(what, Who::Editor, &["invalid"], V, f)
}

fn style_map(f: &Forge) -> Option<LoroMap> {
    f.child_map(f.shape()?, "style")
}

pub fn cases() -> Vec<Case> {
    let mut v = vec![
        refusal(
            "a viewer's update is rejected forbidden",
            Who::Viewer,
            &["forbidden"],
            ORDER,
            honest_shape,
        ),
        refusal(
            "a commenter's update is rejected forbidden",
            Who::Commenter,
            &["forbidden"],
            ORDER,
            honest_shape,
        ),
        refusal(
            "a read token's update is rejected forbidden",
            Who::ReadToken,
            &["forbidden"],
            ORDER,
            honest_shape,
        ),
        refusal(
            "an edit token of a viewer is rejected forbidden",
            Who::EditTokenOfViewer,
            &["forbidden"],
            ORDER,
            honest_shape,
        ),
        refusal(
            "an anonymous view-link socket's update is rejected forbidden",
            Who::Anonymous,
            &["forbidden"],
            ORDER,
            honest_shape,
        ),
        refusal(
            "an update after the role was lowered is rejected forbidden",
            Who::Lowered,
            &["forbidden"],
            "08 Sync protocol contract, Roles during a session",
            honest_shape,
        ),
        refusal(
            "a read-only socket's invalid bytes are rejected forbidden (check 2 before 3)",
            Who::Viewer,
            &["forbidden"],
            ORDER,
            |f| f.doc.get_map("evil").insert("x", 1).ok().map(|_| ()),
        ),
    ];
    v.push(case(
        "C7",
        "refusals",
        "bytes that are not a Loro update are rejected invalid",
        ORDER,
        |ctx| {
            let mut s = scene(ctx, "garbage", Who::Editor)?;
            judge(
                ctx,
                &mut s,
                b"this is not a loro update at all".to_vec(),
                &["invalid"],
            )
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "a snapshot is rejected invalid",
        ORDER,
        |ctx| {
            let mut s = scene(ctx, "snapshot", Who::Editor)?;
            let f = need(Forge::of(&s.h, None), "forge")?;
            honest_shape(&f);
            f.doc.commit();
            let snap = f.doc.export(ExportMode::Snapshot).unwrap_or_default();
            judge(ctx, &mut s, snap, &["invalid"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "a shallow snapshot is rejected invalid",
        ORDER,
        |ctx| {
            let mut s = scene(ctx, "shallow", Who::Editor)?;
            let f = need(Forge::of(&s.h, None), "forge")?;
            honest_shape(&f);
            f.doc.commit();
            let snap = f
                .doc
                .export(ExportMode::shallow_snapshot(&f.doc.oplog_frontiers()))
                .unwrap_or_default();
            judge(ctx, &mut s, snap, &["invalid"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "an update under another socket's peer is rejected peer",
        ORDER,
        |ctx| {
            let mut s = scene(ctx, "other peer", Who::Editor)?;
            let other = need(s.observer.peer(), "the observer's peer")?;
            let bytes = forged(&s, Some(other), honest_shape)?;
            judge(ctx, &mut s, bytes, &["peer"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "an update under another peer with invalid content is rejected peer (check 4 before 6)",
        ORDER,
        |ctx| {
            let mut s = scene(ctx, "other peer invalid", Who::Editor)?;
            let other = need(s.observer.peer(), "the observer's peer")?;
            let bytes = forged(&s, Some(other), |f| {
                f.doc.get_map("evil").insert("x", 1).ok().map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["peer"])
        },
    ));
    // V1 to V5 one by one.
    v.push(rule(
        "V1: a write to a root container outside the layout",
        |f| f.doc.get_map("evil").insert("x", 1).ok().map(|_| ()),
    ));
    v.push(rule(
        "V1: a write to a page container named in no `pages` entry",
        |f| {
            f.doc
                .get_map("page:k6e6f70616765")
                .insert("name", "ghost")
                .ok()
                .map(|_| ())
        },
    ));
    v.push(rule(
        "V1: a node's label holding a map instead of text",
        |f| {
            let t = f.shape()?;
            f.meta(t)
                .insert_container("label", LoroMap::new())
                .ok()
                .map(|_| ())
        },
    ));
    v.push(rule("V2: a key outside schema 1 in a node's data", |f| {
        f.meta(f.shape()?).insert("zzz", "x").ok().map(|_| ())
    }));
    v.push(rule("V2: pos with three numbers", |f| {
        f.meta(f.shape()?)
            .insert("pos", nums(&[1.0, 2.0, 3.0]))
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V2: a negative size", |f| {
        f.meta(f.shape()?)
            .insert("size", nums(&[-5.0, 10.0]))
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V2: NaN in pos", |f| {
        f.meta(f.shape()?)
            .insert("pos", nums(&[f64::NAN, 1.0]))
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V2: k outside 0, 1, 2 on a new node", |f| {
        let layer = f.layer()?;
        f.new_node(Some(layer), "judge-k7", 7).map(|_| ())
    }));
    v.push(rule("V2: a style key with `=`", |f| {
        style_map(f)?.insert("a=b", "1").ok().map(|_| ())
    }));
    v.push(rule("V2: a style value with `;`", |f| {
        style_map(f)?
            .insert("fillColor", "red;x=1")
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V2: a `pages` entry that is not a boolean", |f| {
        let mut key = None;
        f.doc.get_map("pages").for_each(|k, _| {
            key.get_or_insert_with(|| k.to_owned());
        });
        f.doc.get_map("pages").insert(&key?, "yes").ok().map(|_| ())
    }));
    v.push(rule("V2: a page width that is a string", |f| {
        f.page().insert("pw", "wide").ok().map(|_| ())
    }));
    v.push(rule("V3: meta.schema written by a client", |f| {
        f.doc.get_map("meta").insert("schema", 2).ok().map(|_| ())
    }));
    v.push(rule("V4: a node's id set to a different value", |f| {
        f.meta(f.shape()?)
            .insert("id", "judge-renamed")
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V4: a node's k set to a different value", |f| {
        f.meta(f.shape()?).insert("k", 2).ok().map(|_| ())
    }));
    v.push(rule("V4: a node's passthrough deleted", |f| {
        let t = f.shape()?;
        f.meta(t).get("pt")?;
        f.meta(t).delete("pt").ok().map(|_| ())
    }));
    v.push(rule("V4: a page's root changed", |f| {
        f.page().insert("root", "judge-root").ok().map(|_| ())
    }));
    v.push(rule("V4: meta.pt written by a client", |f| {
        f.doc
            .get_map("meta")
            .insert("pt", LoroValue::List(vec![LoroValue::from("#open")].into()))
            .ok()
            .map(|_| ())
    }));
    v.push(rule("V5: the page's root node moved", |f| {
        let root = f.root()?;
        let top = f.new_node(None, "judge-top", 1)?;
        f.meta(top).insert("praw", "nowhere").ok()?;
        f.tree().mov(root, top).ok().map(|_| ())
    }));
    v.push(rule("V5: the page's root node deleted", |f| {
        f.tree().delete(f.root()?).ok().map(|_| ())
    }));
    v.push(rule("V5: a shape directly under the root", |f| {
        let root = f.root()?;
        f.new_node(Some(root), "judge-under-root", 1).map(|_| ())
    }));
    v.push(rule("V5: a layer under a layer", |f| {
        let layer = f.layer()?;
        f.new_node(Some(layer), "judge-sublayer", 0).map(|_| ())
    }));
    v.push(rule("V5: a top-level node without praw", |f| {
        f.new_node(None, "judge-floating", 1).map(|_| ())
    }));
    v.push(case("C7", "refusals", "V1 to V5 checked on every operation, not only winners", V, |ctx| {
        // The hostile write is made on an old state, so an honest later
        // write wins the race: only a check of every operation sees it.
        let mut s = scene(ctx, "losing op", Who::Editor)?;
        let base = need(s.h.replica.as_ref(), "replica")?.snapshot();
        let peer = need(s.h.peer(), "peer")?;
        for i in 0..20 {
            let page = need(super::page_and_layer(&s.observer), "page")?.0;
            s.observer.edit(vec![diagrove_replica::Op::Move {
                page,
                id: "a".into(),
                to: diagrove_geom::Point { x: f64::from(i), y: 5.0 },
            }]);
        }
        ensure!(s.observer.settle(PATIENCE), "setup: honest moves not acknowledged");
        s.h.pump(Duration::from_millis(500));
        let f = need(Forge::from_snapshot(&base, peer), "forge")?;
        let t = need(f.shape(), "a shape")?;
        let a = (|| {
            for n in f.tree().nodes() {
                if matches!(f.meta(n).get("id"), Some(loro::ValueOrContainer::Value(LoroValue::String(s))) if s.as_str() == "a") {
                    return Some(n);
                }
            }
            None
        })()
        .unwrap_or(t);
        need(f.meta(a).insert("pos", nums(&[1.0, 2.0, 3.0])).ok(), "write")?;
        let bytes = f.finish();
        judge(ctx, &mut s, bytes, &["invalid"])
    }));
    v.push(case(
        "C7",
        "refusals",
        "V6: a label over 1 MiB is refused",
        V,
        |ctx| {
            let mut s = scene(ctx, "big label", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                let t = f.label(f.shape()?)?;
                t.insert(0, &"x".repeat(1024 * 1024 + 16)).ok().map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["invalid", "too_large"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "V6: a style string over 64 KiB is refused",
        V,
        |ctx| {
            let mut s = scene(ctx, "big style", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                let layer = f.layer()?;
                let t = f.new_node(Some(layer), "judge-big-style", 1)?;
                f.meta(t)
                    .insert("style0", "a=".to_owned() + &"x".repeat(65 * 1024))
                    .ok()
                    .map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["invalid", "too_large"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "V6: a page name over 64 KiB is refused",
        V,
        |ctx| {
            let mut s = scene(ctx, "big page name", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                f.page()
                    .insert("name", "n".repeat(65 * 1024))
                    .ok()
                    .map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["invalid", "too_large"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "V6: a property value over 64 KiB is refused",
        V,
        |ctx| {
            let mut s = scene(ctx, "big property", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                let t = f.shape()?;
                let props = f.child_map(t, "props")?;
                props.insert("k", "v".repeat(65 * 1024)).ok().map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["invalid", "too_large"])
        },
    ));
    v.push(case("C7", "refusals", "the reject code for V6 (text sizes)", V, |_| {
        undecided("08 gives V6 `invalid` in the order of checks (6. Content, V1 to V6) and `too_large` in the Limits table; the cases above accept either")
    }));
    v.push(case(
        "C7",
        "refusals",
        "V7: more than 50,000 elements is rejected too_large",
        V,
        |ctx| {
            let mut s = scene(ctx, "many elements", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                let layer = f.layer()?;
                let tree = f.tree();
                for i in 0..50_001 {
                    let t = tree.create(Some(layer)).ok()?;
                    let m = tree.get_meta(t).ok()?;
                    m.insert("id", format!("n{i}")).ok()?;
                    m.insert("k", 1).ok()?;
                }
                Some(())
            })?;
            ensure!(
                bytes.len() < crate::proto::MAX_BINARY,
                "setup: the update is {} bytes, over the frame limit",
                bytes.len()
            );
            judge(ctx, &mut s, bytes, &["too_large"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "an honest editor's own update is accepted (the control for the forge)",
        V,
        |ctx| {
            let mut s = scene(ctx, "honest forge", Who::Editor)?;
            let bytes = forged(&s, None, honest_shape)?;
            let i = s.h.send_update(bytes, false, false);
            ensure!(s.h.settle(PATIENCE), "no answer");
            ensure!(
                matches!(s.h.sent[i].answer, Some((Answer::Ack(Some(_)), _))),
                "answered {:?}, expected ack",
                s.h.sent[i].answer.as_ref().map(|a| &a.0)
            );
            Ok(())
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "a retired peer is refused at hello",
        PEERS,
        |ctx| {
            let mut s = scene(ctx, "retired", Who::Editor)?;
            let bytes = forged(&s, None, |f| {
                f.doc.get_map("evil").insert("x", 1).ok().map(|_| ())
            })?;
            // `judge` ends by reconnecting with the rejected peer.
            judge(ctx, &mut s, bytes, &["invalid"])
        },
    ));
    v.push(case(
        "C7",
        "refusals",
        "after a reset the client gets a new peer and can write",
        PEERS,
        |ctx| {
            let mut s = scene(ctx, "after reset", Who::Editor)?;
            let old = s.h.peer();
            let bytes = forged(&s, None, |f| {
                f.doc.get_map("evil").insert("x", 1).ok().map(|_| ())
            })?;
            judge(ctx, &mut s, bytes, &["invalid"])?;
            s.h.reset();
            s.h.connect().map_err(|e| Fail::Mismatch(e.describe()))?;
            ensure!(
                s.h.peer().is_some() && s.h.peer() != old,
                "the fresh replica got peer {:?} (old {old:?})",
                s.h.peer()
            );
            super::edits(&mut s.h, 2, "after reset")
        },
    ));
    let _: Option<Value> = None;
    v
}
