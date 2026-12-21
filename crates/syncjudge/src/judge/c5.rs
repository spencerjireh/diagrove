//! C5: history is trustworthy (08 "Version history", "Whole-document reads
//! and saves beside live sessions").

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::User;
use serde_json::{json, Value};

use super::c6::owner_doc;
use super::{case, docs, ensure, fail, need, set_label, Case, Ctx, Fail, PATIENCE};
use crate::client::Client;

const H: &str = "08 Version history";
const ROUTES: &str = "08 HTTP API, versions routes";

/// The latest sealed version as the document list shows it (no seal).
fn listed_version(u: &mut User, doc: &str) -> Result<Option<u64>, Fail> {
    let r = u.b.get("/api/documents");
    ensure!(r.status == 200, "the list answered {}", r.status);
    let v = need(r.json_body(), "list body")?;
    let items = v
        .get("documents")
        .and_then(Value::as_array)
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items
        .iter()
        .find(|x| x["id"].as_str() == Some(doc))
        .and_then(|x| x["version"].as_u64()))
}

fn all_versions(ctx: &Ctx, u: &mut User, doc: &str) -> Result<Vec<Value>, Fail> {
    let r = u.b.get(&format!("/api/documents/{doc}/versions?limit=200"));
    ensure!(
        r.status == 200,
        "listing versions answered {} {}",
        r.status,
        r.text_body()
    );
    let _ = ctx;
    Ok(need(r.json_body(), "versions body")?
        .as_array()
        .cloned()
        .unwrap_or_default())
}

fn numbers(vs: &[Value]) -> Vec<u64> {
    vs.iter().filter_map(|v| v["version"].as_u64()).collect()
}

/// One live edit and an HTTP read, which seals it: returns the new version.
fn sealed_edit(
    ctx: &Ctx,
    u: &mut User,
    c: &mut Client,
    doc: &str,
    label: &str,
) -> Result<u64, Fail> {
    ensure!(set_label(c, "a", label), "a local edit failed");
    ensure!(c.settle(PATIENCE), "no ack");
    Ok(ctx.read(u, doc)?.0)
}

fn version_text(u: &mut User, doc: &str, v: u64) -> Result<(u16, Vec<u8>), Fail> {
    let r = u.b.get(&format!("/api/documents/{doc}/versions/{v}"));
    Ok((r.status, r.body))
}

fn audit_mark(ctx: &Ctx) -> u64 {
    ctx.audit_rows(0)
        .iter()
        .filter_map(|r| r["seq"].as_u64())
        .max()
        .unwrap_or(0)
}

fn author_ids(v: &Value) -> Vec<(Option<String>, Option<String>, bool)> {
    v["authors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|x| {
                    let s = |p: &str| {
                        x.pointer(p).map(|v| {
                            v.as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| v.to_string())
                        })
                    };
                    (
                        s("/user/id"),
                        s("/token/id"),
                        x["agent"].as_bool().unwrap_or(false),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Polls the (non-sealing) list until it shows a version above `v0`.
fn wait_listed_above(
    u: &mut User,
    doc: &str,
    v0: u64,
    wait: Duration,
) -> Result<Option<u64>, Fail> {
    let end = Instant::now() + wait;
    loop {
        let v = listed_version(u, doc)?;
        if v.is_some_and(|x| x > v0) || Instant::now() >= end {
            return Ok(v);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C5", "history", "versions are numbered up by one and never reused", H, |ctx| {
            let (mut u, d) = owner_doc(ctx, "numbering")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let mut seen = vec![ctx.read(&mut u, &d)?.0];
            for i in 0..4 {
                seen.push(sealed_edit(ctx, &mut u, &mut c, &d, &format!("n{i}"))?);
            }
            for w in seen.windows(2) {
                ensure!(w[1] == w[0] + 1, "versions went {} then {} (by one required)", w[0], w[1]);
            }
            let listed = numbers(&all_versions(ctx, &mut u, &d)?);
            let mut sorted = listed.clone();
            sorted.sort_unstable_by(|a, b| b.cmp(a));
            sorted.dedup();
            ensure!(listed == sorted, "the list is not newest first without repeats: {listed:?}");
            Ok(())
        }),
        case("C5", "history", "a checkpoint seals 10 minutes after the first unsealed update", H, |ctx| {
            let (mut u, d) = owner_doc(ctx, "checkpoint")?;
            let v0 = need(listed_version(&mut u, &d)?, "listed version")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            ensure!(set_label(&mut c, "a", "checkpointed"), "a local edit failed");
            ensure!(c.settle(PATIENCE), "no ack");
            ctx.advance(540)?;
            std::thread::sleep(Duration::from_millis(600));
            let early = listed_version(&mut u, &d)?;
            ensure!(early == Some(v0), "a version was sealed 9 minutes after the update ({early:?})");
            ctx.advance(70)?;
            let v = wait_listed_above(&mut u, &d, v0, PATIENCE)?;
            ensure!(v.is_some_and(|x| x > v0), "no checkpoint 10 minutes after the update (list shows {v:?})");
            let vs = all_versions(ctx, &mut u, &d)?;
            let top = need(vs.first().cloned(), "a version")?;
            ensure!(top["kind"] == "auto", "the checkpoint's kind is {}", top["kind"]);
            let (_, t) = version_text(&mut u, &d, top["version"].as_u64().unwrap_or(0))?;
            ensure!(String::from_utf8_lossy(&t).contains("checkpointed"), "the checkpoint's text lacks the update");
            Ok(())
        }),
        case("C5", "history", "the last socket closing seals", H, |ctx| {
            let (mut u, d) = owner_doc(ctx, "last socket")?;
            let v0 = need(listed_version(&mut u, &d)?, "listed version")?;
            let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
            let mut b = ctx.connect("b", ctx.ep_session(&u, &d))?;
            ensure!(set_label(&mut a, "a", "sealed at close"), "a local edit failed");
            ensure!(a.settle(PATIENCE), "no ack");
            a.close();
            std::thread::sleep(Duration::from_millis(500));
            ensure!(listed_version(&mut u, &d)? == Some(v0), "a seal happened while a socket was still open");
            b.close();
            let v = wait_listed_above(&mut u, &d, v0, PATIENCE)?;
            ensure!(v.is_some_and(|x| x > v0), "the last socket closed and no version was sealed");
            Ok(())
        }),
        case("C5", "history", "naming with unsealed edits seals a named version (201)", ROUTES, |ctx| {
            let (mut u, d) = owner_doc(ctx, "name seals")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            ensure!(set_label(&mut c, "a", "named edit"), "a local edit failed");
            ensure!(c.settle(PATIENCE), "no ack");
            let r = u.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "  Milestone  "}));
            ensure!(r.status == 201, "naming with unsealed edits answered {} {}", r.status, r.text_body());
            let v = need(r.json_body(), "version object")?;
            ensure!(v["name"] == "Milestone", "the name is {} (trimmed expected)", v["name"]);
            let n = need(v["version"].as_u64(), "version number")?;
            let (_, t) = version_text(&mut u, &d, n)?;
            ensure!(String::from_utf8_lossy(&t).contains("named edit"), "the named version lacks the edit");
            let r = u.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "Renamed"}));
            ensure!(r.status == 200, "naming with nothing unsealed answered {}, expected 200", r.status);
            let v2 = need(r.json_body(), "version object")?;
            ensure!(v2["version"].as_u64() == Some(n) && v2["name"] == "Renamed", "renaming gave {v2}");
            Ok(())
        }),
        case("C5", "history", "an empty name is refused; PATCH null removes the name", ROUTES, |ctx| {
            let (mut u, d) = owner_doc(ctx, "name rules")?;
            let r = u.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "   "}));
            ensure!(r.status == 400 || r.status == 422, "a blank name answered {}", r.status);
            let r = u.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "x".repeat(201)}));
            ensure!(r.status == 400 || r.status == 422, "a 201-character name answered {}", r.status);
            let r = u.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "keep"}));
            ensure!(r.status == 200 || r.status == 201, "naming answered {}", r.status);
            let n = need(r.json_body().and_then(|v| v["version"].as_u64()), "version")?;
            let r = u.b.send("PATCH", &format!("/api/documents/{d}/versions/{n}"), &[], diagrove_authjudge::judge::Body::Json(&json!({"name": null})));
            ensure!(r.status == 200, "PATCH name null answered {}", r.status);
            ensure!(r.json_body().is_some_and(|v| v["name"].is_null()), "the name was not removed");
            Ok(())
        }),
        case("C5", "history", "restore makes a restore version with the old content, broadcast, nothing rewritten, audited", H, |ctx| {
            let (mut u, d) = owner_doc(ctx, "restore")?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            let v_old = sealed_edit(ctx, &mut u, &mut c, &d, "old content")?;
            let v_new = sealed_edit(ctx, &mut u, &mut c, &d, "new content")?;
            let (_, old_text) = version_text(&mut u, &d, v_old)?;
            let (_, new_text) = version_text(&mut u, &d, v_new)?;
            let mut watcher = ctx.connect("w", ctx.ep_session(&u, &d))?;
            let mark = audit_mark(ctx);
            let t = Instant::now();
            let r = u.b.post_empty(&format!("/api/documents/{d}/versions/{v_old}/restore"));
            ensure!(r.status == 201, "restore answered {} {}", r.status, r.text_body());
            let rv = need(r.json_body().and_then(|v| v["version"].as_u64()), "the restore's version")?;
            ensure!(rv == v_new + 1, "the restore is version {rv}, expected {}", v_new + 1);
            let end = t + PATIENCE;
            while watcher.broadcasts.iter().all(|b| b.at < t) && Instant::now() < end {
                watcher.pump(Duration::from_millis(30));
            }
            ensure!(watcher.broadcasts.iter().any(|b| b.at >= t), "live sockets did not receive the restore");
            let want = need(docs::import(&old_text), "import of the old text")?;
            let live = need(watcher.replica.as_ref().map(|r| r.document().clone()), "live")?;
            ensure!(docs::same(&live, &want), "after the restore the live document is not the old version's: {}", docs::difference(&live, &want));
            ensure!(version_text(&mut u, &d, v_old)?.1 == old_text, "the restored version's text was rewritten");
            ensure!(version_text(&mut u, &d, v_new)?.1 == new_text, "a later version's text was rewritten");
            let vs = all_versions(ctx, &mut u, &d)?;
            let top = need(vs.iter().find(|v| v["version"].as_u64() == Some(rv)).cloned(), "the restore in the list")?;
            ensure!(top["kind"] == "restore" && top["restored_from"].as_u64() == Some(v_old), "the restore version is {top}");
            let (_, rt) = ctx.read(&mut u, &d)?;
            ensure!(docs::import(&rt).is_some_and(|x| docs::same(&x, &want)), "the read after the restore is not the old content");
            let end = Instant::now() + PATIENCE;
            loop {
                let rows = ctx.audit_rows(mark);
                if rows.iter().any(|r| r["action"] == "version_restored" && r["target"].as_str() == Some(d.as_str())) {
                    break;
                }
                if Instant::now() >= end {
                    return fail("no audit row version_restored for the restore");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        }),
        case("C5", "history", "authors name each principal, agents with their token", H, |ctx| {
            let (mut o, d) = owner_doc(ctx, "authors")?;
            let mut e = ctx.user("authors editor")?;
            ctx.grant(&mut o, &d, &e, "editor")?;
            let (tid, secret) = ctx.token(&mut e, "edit", None, None)?;
            let mut a = ctx.connect("editor", ctx.ep_session(&e, &d))?;
            let mut g = ctx.connect("agent", ctx.ep_token(&secret, &d))?;
            ensure!(set_label(&mut a, "a", "by the editor"), "edit failed");
            ensure!(a.settle(PATIENCE), "no ack");
            ensure!(set_label(&mut g, "b", "by the agent"), "edit failed");
            ensure!(g.settle(PATIENCE), "no ack");
            let (v, _) = ctx.read(&mut o, &d)?;
            let vs = all_versions(ctx, &mut o, &d)?;
            let top = need(vs.iter().find(|x| x["version"].as_u64() == Some(v)).cloned(), "the sealed version")?;
            let au = author_ids(&top);
            ensure!(au.contains(&(Some(e.id.clone()), None, false)), "authors {au:?} lack the editor as a person");
            ensure!(au.contains(&(Some(e.id.clone()), Some(tid.clone()), true)), "authors {au:?} lack the agent with its token");
            ensure!(!au.iter().any(|x| x.0.as_deref() == Some(o.id.as_str())), "the owner, who changed nothing, is an author");
            Ok(())
        }),
        case("C5", "history", "thinning keeps create, named and the latest of each hour; removed authors merge forward", "08 Version history, Retention", |ctx| {
            let (mut o, d) = owner_doc(ctx, "thinning")?;
            let x = ctx.user("thin editor")?;
            ctx.grant(&mut o, &d, &x, "editor")?;
            let mut cx = ctx.connect("x", ctx.ep_session(&x, &d))?;
            let mut co = ctx.connect("o", ctx.ep_session(&o, &d))?;
            let v_x = sealed_edit(ctx, &mut o, &mut cx, &d, "x only")?;
            let v_named = sealed_edit(ctx, &mut o, &mut co, &d, "named one")?;
            let r = o.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "keep me"}));
            ensure!(r.status == 200, "naming answered {}", r.status);
            let v_mid = sealed_edit(ctx, &mut o, &mut co, &d, "middle")?;
            let v_hour = sealed_edit(ctx, &mut o, &mut co, &d, "latest of its hour")?;
            // The latest version in another hour, so that the latest of the
            // first hour is not also the latest version.
            ctx.advance(2 * 3600)?;
            let v_last = sealed_edit(ctx, &mut o, &mut co, &d, "last")?;
            ctx.advance(26 * 3600)?;
            ctx.advance(3700)?;
            let end = Instant::now() + PATIENCE * 2;
            let mut nums;
            loop {
                nums = numbers(&all_versions(ctx, &mut o, &d)?);
                if !nums.contains(&v_mid) || Instant::now() >= end {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            ensure!(nums.contains(&1), "the create version was thinned: {nums:?}");
            ensure!(nums.contains(&v_named), "the named version was thinned: {nums:?}");
            ensure!(nums.contains(&v_last), "the latest version was thinned: {nums:?}");
            ensure!(nums.contains(&v_hour), "the latest version of its hour was thinned: {nums:?}");
            ensure!(!nums.contains(&v_mid) && !nums.contains(&v_x), "versions {v_x} and {v_mid} (same hour, not latest, unnamed) were kept: {nums:?}");
            ensure!(version_text(&mut o, &d, v_mid)?.0 == 404, "a thinned version's text is still served");
            let vs = all_versions(ctx, &mut o, &d)?;
            let named = need(vs.iter().find(|v| v["version"].as_u64() == Some(v_named)).cloned(), "named")?;
            let au = author_ids(&named);
            ensure!(au.iter().any(|a| a.0.as_deref() == Some(x.id.as_str())), "the thinned version's author was not merged into the next retained version: {au:?}");
            Ok(())
        }),
        case("C5", "history", "at most DIAGROVE_HISTORY_VERSIONS (100) versions; version 1 and the newest kept", "08 Version history, Retention; Settings", |ctx| {
            let (mut o, d) = owner_doc(ctx, "cap")?;
            let mut c = ctx.connect("c", ctx.ep_session(&o, &d))?;
            let mut last = 0;
            for i in 0..104 {
                last = sealed_edit(ctx, &mut o, &mut c, &d, &format!("cap {i}"))?;
            }
            let nums = numbers(&all_versions(ctx, &mut o, &d)?);
            ensure!(nums.len() <= 100, "{} versions kept, the cap is 100", nums.len());
            ensure!(nums.contains(&1) && nums.contains(&last), "version 1 or the newest was dropped: {nums:?}");
            Ok(())
        }),
        case("C5", "history", "viewers and commenters cannot list, read, name or restore versions", "08 Version history, Who", |ctx| {
            let (mut o, d) = owner_doc(ctx, "who")?;
            for role in ["viewer", "commenter"] {
                let mut p = ctx.user(&format!("who {role}"))?;
                ctx.grant(&mut o, &d, &p, role)?;
                for (what, r) in [
                    ("list", p.b.get(&format!("/api/documents/{d}/versions"))),
                    ("read", p.b.get(&format!("/api/documents/{d}/versions/1"))),
                    ("name", p.b.post(&format!("/api/documents/{d}/versions"), &json!({"name": "no"}))),
                    ("restore", p.b.post_empty(&format!("/api/documents/{d}/versions/1/restore"))),
                ] {
                    ensure!(r.status == 403 || r.status == 404, "a {role}'s {what} answered {}", r.status);
                }
            }
            Ok(())
        }),
        case("C5", "history", "a read token lists and reads versions but cannot name or restore", "08 Version history, Who", |ctx| {
            let (mut o, d) = owner_doc(ctx, "read token versions")?;
            let (_, secret) = ctx.token(&mut o, "read", None, None)?;
            let mut b = ctx.auth.browser();
            let auth = format!("Bearer {secret}");
            let h = [("Authorization", auth.as_str())];
            let r = b.send("GET", &format!("/api/documents/{d}/versions"), &h, diagrove_authjudge::judge::Body::None);
            ensure!(r.status == 200, "a read token listing versions answered {}", r.status);
            let r = b.send("GET", &format!("/api/documents/{d}/versions/1"), &h, diagrove_authjudge::judge::Body::None);
            ensure!(r.status == 200, "a read token reading version 1 answered {}", r.status);
            let r = b.send("POST", &format!("/api/documents/{d}/versions"), &h, diagrove_authjudge::judge::Body::Json(&json!({"name": "no"})));
            ensure!(r.status == 403, "a read token naming answered {}", r.status);
            let r = b.send("POST", &format!("/api/documents/{d}/versions/1/restore"), &h, diagrove_authjudge::judge::Body::None);
            ensure!(r.status == 403, "a read token restoring answered {}", r.status);
            Ok(())
        }),
        case("C5", "history", "a version's text is served with its ETag", ROUTES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "version etag")?;
            let r = o.b.get(&format!("/api/documents/{d}/versions/1"));
            ensure!(r.status == 200, "version 1 answered {}", r.status);
            ensure!(super::etag(&r) == Some(1), "ETag {:?}", r.header("etag"));
            ensure!(o.b.get(&format!("/api/documents/{d}/versions/999")).status == 404, "a version that never existed is not 404");
            Ok(())
        }),
        case("C5", "history", "the latest of an hour when that hour also holds the latest version", "08 Version history, Retention", |_| {
            super::undecided("whether \"the latest of each hour\" counts among all versions (the latest version, kept for life, is then that hour's) or among the other versions (the one before it is kept too); the thinning case above keeps the latest version in another hour")
        }),
    ]
}
