//! C11: saves and live sessions agree (08 "Whole-document reads and saves
//! beside live sessions").

use std::time::{Duration, Instant};

use serde_json::Value;

use super::c6::owner_doc;
use super::{case, docs, ensure, need, set_label, Case, PATIENCE};
use crate::client::{spans, Client};

const RW: &str = "08 Sync protocol contract, Whole-document reads and saves beside live sessions";

fn text_has(t: &[u8], s: &str) -> bool {
    String::from_utf8_lossy(t).contains(s)
}

fn live_doc(c: &Client) -> Option<diagrove_model::Document> {
    c.replica.as_ref().map(|r| r.document().clone())
}

fn label_of(doc: &diagrove_model::Document, id: &str) -> Option<String> {
    for p in &doc.pages {
        if let Some(e) = p.elements().iter().find(|e| e.id == id) {
            return Some(e.label.clone());
        }
    }
    None
}

pub fn cases() -> Vec<Case> {
    vec![
        case(
            "C11",
            "saves",
            "a read seals live edits into a new version; a second read does not",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "seal on read")?;
                let (v0, _) = ctx.read(&mut u, &d)?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                ensure!(
                    set_label(&mut c, "a", "sealed live edit"),
                    "a local edit failed"
                );
                ensure!(c.settle(PATIENCE), "no ack");
                let (v1, t1) = ctx.read(&mut u, &d)?;
                ensure!(
                    v1 > v0,
                    "the read returned version {v1}, not newer than {v0}"
                );
                ensure!(
                    text_has(&t1, "sealed live edit"),
                    "the read's text lacks the acknowledged live edit"
                );
                let (v2, _) = ctx.read(&mut u, &d)?;
                ensure!(
                    v2 == v1,
                    "a read with no new update made version {v2} after {v1}"
                );
                ensure!(
                    ctx.meta_version(&mut u, &d)? == v1,
                    "meta's version differs from the read's"
                );
                Ok(())
            },
        ),
        case("C11", "saves", "meta seals too", RW, |ctx| {
            let (mut u, d) = owner_doc(ctx, "seal on meta")?;
            let v0 = ctx.meta_version(&mut u, &d)?;
            let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
            ensure!(set_label(&mut c, "a", "meta edit"), "a local edit failed");
            ensure!(c.settle(PATIENCE), "no ack");
            let v1 = ctx.meta_version(&mut u, &d)?;
            ensure!(
                v1 > v0,
                "meta returned version {v1} after a live edit (was {v0})"
            );
            Ok(())
        }),
        case(
            "C11",
            "saves",
            "the document list does not seal",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "list no seal")?;
                let v0 = ctx.meta_version(&mut u, &d)?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                ensure!(set_label(&mut c, "a", "unsealed"), "a local edit failed");
                ensure!(c.settle(PATIENCE), "no ack");
                let r = u.b.get("/api/documents");
                ensure!(r.status == 200, "the list answered {}", r.status);
                let v = need(r.json_body(), "list body")?;
                let items = v
                    .get("documents")
                    .and_then(Value::as_array)
                    .or_else(|| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let me = need(
                    items.iter().find(|x| x["id"].as_str() == Some(d.as_str())),
                    "the document in the list",
                )?;
                ensure!(
                    me["version"].as_u64() == Some(v0),
                    "the list shows version {:?}, expected the sealed {v0}",
                    me["version"]
                );
                let versions = ctx.versions(&mut u, &d)?;
                let _ = versions;
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "the auto version's text is the exporter's output of the live document",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "auto text")?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                ensure!(set_label(&mut c, "b", "exported"), "a local edit failed");
                ensure!(c.settle(PATIENCE), "no ack");
                let (_, t) = ctx.read(&mut u, &d)?;
                let live = need(live_doc(&c), "live document")?;
                let want = diagrove_compat_drawio::export(&live);
                ensure!(t == want.as_bytes(), "the sealed text is not the exporter's output of the live document ({} vs {} bytes)", t.len(), want.len());
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "a save with a version older than live edits is 409 conflict with current_version",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "stale put")?;
                let (v0, _) = ctx.read(&mut u, &d)?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                ensure!(
                    set_label(&mut c, "a", "live before put"),
                    "a local edit failed"
                );
                ensure!(c.settle(PATIENCE), "no ack");
                let r = ctx.put(&mut u, &d, v0, &docs::base_edited("stale"));
                ensure!(
                    r.status == 409,
                    "a save at version {v0} after live edits answered {} {}",
                    r.status,
                    r.text_body()
                );
                let b = r.json_body().unwrap_or(Value::Null);
                ensure!(
                    b["error"]["code"] == "conflict"
                        || b["code"] == "conflict"
                        || b["error"] == "conflict",
                    "409 without code conflict: {b}"
                );
                let cur = b
                    .pointer("/error/current_version")
                    .or_else(|| b.get("current_version"))
                    .and_then(Value::as_u64);
                ensure!(
                    cur.is_some_and(|x| x > v0),
                    "409 current_version {cur:?}, expected newer than {v0}"
                );
                let (_, t) = ctx.read(&mut u, &d)?;
                ensure!(
                    text_has(&t, "live before put"),
                    "the refused save replaced the live edit"
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "a current save reaches live clients as one remote update under a fresh peer",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "put live")?;
                let mut a = ctx.connect("a", ctx.ep_session(&u, &d))?;
                let mut b = ctx.connect("b", ctx.ep_session(&u, &d))?;
                let (v, _) = ctx.read(&mut u, &d)?;
                let body = docs::base_edited("put live");
                let t = Instant::now();
                let r = ctx.put(&mut u, &d, v, &body);
                ensure!(
                    r.status == 200,
                    "the save answered {} {}",
                    r.status,
                    r.text_body()
                );
                let want = need(docs::import(&body), "import of the body")?;
                for c in [&mut a, &mut b] {
                    let end = t + PATIENCE;
                    while c.broadcasts.iter().all(|x| x.at < t) && Instant::now() < end {
                        c.pump(Duration::from_millis(30));
                    }
                    let got: Vec<_> = c.broadcasts.iter().filter(|x| x.at >= t).collect();
                    ensure!(
                        got.len() == 1,
                        "{} received {} update frames for the save, expected 1",
                        c.name,
                        got.len()
                    );
                    let sp = spans(&got[0].bytes);
                    ensure!(
                        sp.keys().all(|p| Some(*p) != c.peer()),
                        "the save was written under a live client's peer"
                    );
                    ensure!(
                        live_doc(c).is_some_and(|x| docs::same(&x, &want)),
                        "{}'s live document after the save differs from the import of the body",
                        c.name
                    );
                }
                let pa = spans(
                    &a.broadcasts
                        .last()
                        .map(|x| x.bytes.clone())
                        .unwrap_or_default(),
                );
                ensure!(
                    pa.keys()
                        .all(|p| Some(*p) != a.peer() && Some(*p) != b.peer()),
                    "the save's peer is a socket's peer"
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "after a save the read is the body as sent, a version of kind save",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "put text")?;
                let _c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                let (v, _) = ctx.read(&mut u, &d)?;
                let body = docs::base_edited("put text");
                let r = ctx.put(&mut u, &d, v, &body);
                ensure!(
                    r.status == 200,
                    "the save answered {} {}",
                    r.status,
                    r.text_body()
                );
                let nv =
                    super::etag(&r).or_else(|| r.json_body().and_then(|j| j["version"].as_u64()));
                let (v2, t) = ctx.read(&mut u, &d)?;
                ensure!(t == body, "the read after the save is not the body as sent");
                ensure!(
                    nv.is_none_or(|n| n == v2),
                    "the save answered version {nv:?}, the read {v2}"
                );
                let vs = ctx.versions(&mut u, &d)?;
                let top = need(
                    vs.iter().find(|x| x["version"].as_u64() == Some(v2)),
                    "the save in the version list",
                )?;
                ensure!(
                    top["kind"] == "save",
                    "the save's version has kind {}",
                    top["kind"]
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "live edits after a save build on it",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "after put")?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                let (v, _) = ctx.read(&mut u, &d)?;
                let r = ctx.put(&mut u, &d, v, &docs::base_edited("after put"));
                ensure!(r.status == 200, "the save answered {}", r.status);
                let end = Instant::now() + PATIENCE;
                while label_of(&need(live_doc(&c), "doc")?, "n").is_none() && Instant::now() < end {
                    c.pump(Duration::from_millis(30));
                }
                ensure!(
                    set_label(&mut c, "n", "edited after the save"),
                    "the saved shape n is not in the live replica"
                );
                ensure!(c.settle(PATIENCE), "no ack");
                let last = c.sent.last().and_then(|s| s.answer.clone()).map(|a| a.0);
                ensure!(
                    matches!(last, Some(crate::client::Answer::Ack(Some(_)))),
                    "the edit after the save was answered {last:?}"
                );
                let (_, t) = ctx.read(&mut u, &d)?;
                ensure!(
                    text_has(&t, "edited after the save") && text_has(&t, "A saved after put"),
                    "the read lacks the save or the later edit: {}",
                    String::from_utf8_lossy(&t)
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "a save breaking V6 is 413 too_large",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "put v6")?;
                let (v, _) = ctx.read(&mut u, &d)?;
                let r = ctx.put(&mut u, &d, v, &docs::with_label(1024 * 1024 + 10));
                ensure!(r.status == 413, "a label over 1 MiB answered {}", r.status);
                ensure!(
                    r.text_body().contains("too_large"),
                    "413 without too_large: {}",
                    r.text_body()
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "a save breaking V7 is 413 too_large",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "put v7")?;
                let (v, _) = ctx.read(&mut u, &d)?;
                let r = ctx.put(&mut u, &d, v, &docs::big(50_001, 0, 'x'));
                ensure!(r.status == 413, "50,001 elements answered {}", r.status);
                ensure!(
                    r.text_body().contains("too_large"),
                    "413 without too_large: {}",
                    r.text_body()
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "a document created over HTTP opens live as the import of its text",
            RW,
            |ctx| {
                let mut u = ctx.user("http created")?;
                let body = docs::two_pages("http created");
                let d = ctx.create(&mut u, &body)?;
                let c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                let want = need(docs::import(&body), "import")?;
                ensure!(
                    live_doc(&c).is_some_and(|x| docs::same(&x, &want)),
                    "the first live state differs from the import of the created text"
                );
                let c2 = ctx.connect("c2", ctx.ep_session(&u, &d))?;
                ensure!(
                    c2.vv() == c.vv(),
                    "a second socket's state differs from the first: built twice"
                );
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "the import of every read equals the live document at that moment",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "read equals live")?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                for i in 0..4 {
                    super::edits(&mut c, 2, &format!("r{i}"))?;
                    let (_, t) = ctx.read(&mut u, &d)?;
                    let got = need(docs::import(&t), "import of the read")?;
                    ensure!(
                        live_doc(&c).is_some_and(|x| docs::same(&x, &got)),
                        "read {i}: its import differs from the live document"
                    );
                }
                Ok(())
            },
        ),
        case(
            "C11",
            "saves",
            "the account export seals live edits first",
            RW,
            |ctx| {
                let (mut u, d) = owner_doc(ctx, "export seals")?;
                let mut c = ctx.connect("c", ctx.ep_session(&u, &d))?;
                ensure!(
                    set_label(&mut c, "a", "exported live edit"),
                    "a local edit failed"
                );
                ensure!(c.settle(PATIENCE), "no ack");
                let r = u.b.post_empty("/api/me/export");
                ensure!(
                    r.status == 200,
                    "the export answered {} {}",
                    r.status,
                    r.text_body()
                );
                let files = diagrove_authjudge::zip::read(&r.body).map_err(|e| {
                    crate::judge::Fail::Mismatch(format!("the export is not a zip: {e}"))
                })?;
                let found = files.iter().any(|(_, b)| text_has(b, "exported live edit"));
                ensure!(
                    found,
                    "no file of the export holds the acknowledged live edit"
                );
                Ok(())
            },
        ),
    ]
}
