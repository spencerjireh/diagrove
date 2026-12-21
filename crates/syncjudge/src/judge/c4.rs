//! C4, the server's side: shared content cannot attack a reader. The server
//! keeps hostile payloads as data (relayed and stored verbatim, served as
//! XML with `nosniff`), never fetches what a document names, and never
//! expands entities (08 "Security"; 12-evals C4). Whether the editor runs a
//! script is EV-31's to judge, in a browser.

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use diagrove_geom::Rect;
use diagrove_replica::{ElementInit, Op, Place};

use super::c6::owner_doc;
use super::{case, ensure, need, page_and_layer, Case, Check, Fail, PATIENCE};
use crate::client::Client;

const SEC: &str = "08 Security; 12-evals C4";

const PAYLOADS: &[&str] = &[
    "<script>alert(1)</script>",
    "<img src=x onerror=alert(1)>",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<svg onload=alert(1)>",
    "\"><iframe srcdoc=\"<script>alert(1)</script>\">",
];

/// A loopback listener counting every connection made to it.
struct Canary {
    url: String,
    hits: Arc<AtomicUsize>,
}

fn canary() -> Result<Canary, Fail> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| Fail::Mismatch(format!("setup: {e}")))?;
    let port = l
        .local_addr()
        .map_err(|e| Fail::Mismatch(e.to_string()))?
        .port();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            if c.is_ok() {
                h.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    Ok(Canary {
        url: format!("http://127.0.0.1:{port}/judge-canary.png"),
        hits,
    })
}

fn create_with(c: &mut Client, id: &str, style: &str, label: &str) -> bool {
    let Some((page, layer)) = page_and_layer(c) else {
        return false;
    };
    c.edit(vec![Op::CreateElement {
        page,
        id: Some(id.to_owned()),
        parent: layer,
        place: Place::Top,
        init: Box::new(ElementInit::shape(
            style,
            label,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 50.0,
                height: 50.0,
            },
        )),
    }])
}

fn label_in(doc: &diagrove_model::Document, id: &str) -> Option<String> {
    doc.pages
        .iter()
        .flat_map(|p| p.elements().iter())
        .find(|e| e.id == id)
        .map(|e| e.label.clone())
}

fn served_safely(r: &diagrove_authjudge::http::Response, what: &str) -> Check {
    let ct = r.header("content-type").unwrap_or("").to_ascii_lowercase();
    ensure!(!ct.contains("html"), "{what} is served as {ct:?}");
    ensure!(
        r.header("x-content-type-options")
            .is_some_and(|v| v.eq_ignore_ascii_case("nosniff")),
        "{what} is served without X-Content-Type-Options: nosniff"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C4", "hostile", "script payloads in labels reach a second user and the stored text verbatim, served as XML with nosniff", SEC, |ctx| {
            let (mut o, d) = owner_doc(ctx, "payloads")?;
            let reader = ctx.user("payload reader")?;
            ctx.grant(&mut o, &d, &reader, "viewer")?;
            let mut a = ctx.connect("author", ctx.ep_session(&o, &d))?;
            let mut b = ctx.connect("reader", ctx.ep_session(&reader, &d))?;
            for (i, p) in PAYLOADS.iter().enumerate() {
                ensure!(create_with(&mut a, &format!("x{i}"), "html=1;", p), "a local edit failed");
            }
            ensure!(a.settle(PATIENCE), "no ack");
            let end = Instant::now() + PATIENCE;
            while b.vv() != a.vv() && Instant::now() < end {
                b.pump(Duration::from_millis(30));
            }
            let bd = need(b.replica.as_ref().map(|r| r.document().clone()), "reader's document")?;
            let (_, text) = ctx.read(&mut o, &d)?;
            let stored = need(super::docs::import(&text), "import of the stored text")?;
            for (i, p) in PAYLOADS.iter().enumerate() {
                let id = format!("x{i}");
                ensure!(label_in(&bd, &id).as_deref() == Some(*p), "the reader got label {:?} for {p:?}", label_in(&bd, &id));
                ensure!(label_in(&stored, &id).as_deref() == Some(*p), "the stored text holds {:?} for {p:?}", label_in(&stored, &id));
            }
            let r = o.b.get(&format!("/api/documents/{d}"));
            served_safely(&r, "the document")?;
            let v = need(super::etag(&r), "ETag")?;
            served_safely(&o.b.get(&format!("/api/documents/{d}/versions/{v}")), "a version's text")
        }),
        case("C4", "hostile", "the server never fetches what a document names (images, links, stylesheets)", SEC, |ctx| {
            let can = canary()?;
            let (mut o, d) = owner_doc(ctx, "no fetch")?;
            let mut a = ctx.connect("a", ctx.ep_session(&o, &d))?;
            let u = &can.url;
            ensure!(create_with(&mut a, "img", &format!("shape=image;image={u};"), "img"), "edit failed");
            ensure!(create_with(&mut a, "lnk", "", &format!("<a href=\"{u}\">x</a><img src=\"{u}\"><link rel=stylesheet href=\"{u}\">")), "edit failed");
            ensure!(a.settle(PATIENCE), "no ack");
            let (v, _) = ctx.read(&mut o, &d)?;
            let body = format!(
                "<mxfile><diagram id=\"p1\" name=\"P\"><mxGraphModel background=\"{u}\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<UserObject id=\"m\" label=\"m\" link=\"{u}\" tooltip=\"{u}\"><mxCell style=\"shape=image;image={u};\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></UserObject>\
</root></mxGraphModel></diagram></mxfile>"
            );
            let r = ctx.put(&mut o, &d, v, body.as_bytes());
            ensure!(r.status == 200, "the save answered {}", r.status);
            let _ = ctx.read(&mut o, &d)?;
            let _ = o.b.get(&format!("/api/documents/{d}/versions"));
            let _ = o.b.post_empty("/api/me/export");
            std::thread::sleep(Duration::from_millis(1500));
            let n = can.hits.load(Ordering::SeqCst);
            ensure!(n == 0, "the server connected {n} time(s) to a URL the document named");
            Ok(())
        }),
        case("C4", "hostile", "entities are not expanded (a document with an internal DTD)", SEC, |ctx| {
            let mut o = ctx.user("entities")?;
            let lol = "<?xml version=\"1.0\"?><!DOCTYPE mxfile [<!ENTITY a \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\"><!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;\"><!ENTITY f \"&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;\"><!ENTITY g \"&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;\">]>\
<mxfile><diagram id=\"p1\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"x\" value=\"&g;\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></root></mxGraphModel></diagram></mxfile>";
            let t = Instant::now();
            let r = o.b.send("POST", "/api/documents", &[("X-Diagrove-Title", "judge")], diagrove_authjudge::judge::Body::Xml(lol.as_bytes()));
            ensure!(t.elapsed() < Duration::from_secs(5), "creating took {:.1} s", t.elapsed().as_secs_f64());
            if r.status == 201 || r.status == 200 {
                let id = need(r.json_body().and_then(|v| v["id"].as_str().map(str::to_owned)), "document id")?;
                let c = ctx.connect("c", ctx.ep_session(&o, &id))?;
                let doc = need(c.replica.as_ref().map(|r| r.document().clone()), "document")?;
                let l = label_in(&doc, "x").unwrap_or_default();
                ensure!(l.len() < 1000, "an entity was expanded to {} bytes", l.len());
                let (_, text) = ctx.read(&mut o, &id)?;
                ensure!(text.len() < 100_000, "the stored text grew to {} bytes", text.len());
            } else {
                ensure!((400..500).contains(&r.status), "the upload answered {}", r.status);
            }
            Ok(())
        }),
        case("C4", "hostile", "oversized content arriving as CRDT updates is refused (see C7 V6, V7 and C10)", SEC, |ctx| {
            let (o, d) = owner_doc(ctx, "oversized update")?;
            let mut c = ctx.connect("c", ctx.ep_session(&o, &d))?;
            let f = need(super::hostile::Forge::of(&c, None), "forge")?;
            let t = need(f.shape(), "shape")?;
            let l = need(f.label(t), "label")?;
            need(l.insert(0, &"o".repeat(1024 * 1024 + 1)).ok(), "insert")?;
            let i = c.send_update(f.finish(), true, false);
            c.settle(PATIENCE);
            ensure!(matches!(&c.sent[i].answer, Some((crate::client::Answer::Reject(..), _))), "a label over 1 MiB was answered {:?}", c.sent[i].answer.as_ref().map(|a| &a.0));
            Ok(())
        }),
    ]
}
