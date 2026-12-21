//! Live co-editing over WebSockets (08 "Sync protocol contract", "Persistence",
//! "Roles during a session", "Limits"; 12-evals M3-13).

mod common;
#[path = "../../replica/tests/common/mod.rs"]
mod rc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::*;
use diagrove_replica::Replica;
use futures_util::{SinkExt, StreamExt};
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::TestRunner;
use reqwest::Method;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

const WAIT: Duration = Duration::from_secs(5);

#[allow(dead_code)]
enum Who<'a> {
    Browser(&'a Browser),
    Token(&'a str),
    Anon,
}

/// Opens a socket: the HTTP status when the upgrade is refused.
async fn open_with(
    s: &TestServer,
    path: &str,
    who: Who<'_>,
    protocol: Option<&str>,
    origin: Option<&str>,
) -> Result<Ws, u16> {
    let url = format!("{}{path}", s.base.replacen("http", "ws", 1));
    let mut req = url.into_client_request().unwrap();
    let h = req.headers_mut();
    if let Some(p) = protocol {
        h.insert("sec-websocket-protocol", HeaderValue::from_str(p).unwrap());
    }
    match who {
        Who::Browser(b) => {
            h.insert("cookie", HeaderValue::from_str(&b.cookie).unwrap());
        }
        Who::Token(t) => {
            let v = format!("Bearer {t}");
            h.insert("authorization", HeaderValue::from_str(&v).unwrap());
        }
        Who::Anon => {}
    }
    if let Some(o) = origin {
        h.insert("origin", HeaderValue::from_str(o).unwrap());
    }
    match tokio_tungstenite::connect_async(req).await {
        Ok((ws, resp)) => {
            assert_eq!(
                resp.headers()["sec-websocket-protocol"],
                "diagrove-sync.1",
                "the server echoes the subprotocol"
            );
            Ok(ws)
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => Err(r.status().as_u16()),
        Err(e) => panic!("connect: {e}"),
    }
}

async fn open(s: &TestServer, path: &str, who: Who<'_>) -> Result<Ws, u16> {
    let origin = matches!(who, Who::Browser(_)).then_some(s.public.clone());
    open_with(s, path, who, Some("diagrove-sync.1"), origin.as_deref()).await
}

#[derive(Debug)]
enum Frame {
    Json(Value),
    Bin(Vec<u8>),
    Closed(Option<u16>),
}

async fn next_within(ws: &mut Ws, wait: Duration) -> Option<Frame> {
    loop {
        let m = match tokio::time::timeout(wait, ws.next()).await {
            Err(_) => return None,
            Ok(m) => m,
        };
        return Some(match m {
            None | Some(Err(_)) => Frame::Closed(None),
            Some(Ok(Message::Text(t))) => Frame::Json(serde_json::from_str(&t).unwrap()),
            Some(Ok(Message::Binary(b))) => Frame::Bin(b.to_vec()),
            Some(Ok(Message::Close(c))) => Frame::Closed(c.map(|c| u16::from(c.code))),
            Some(Ok(_)) => continue,
        });
    }
}

async fn next(ws: &mut Ws) -> Frame {
    next_within(ws, WAIT).await.expect("a frame within 5 s")
}

async fn closed(ws: &mut Ws) -> Option<u16> {
    loop {
        if let Frame::Closed(c) = next(ws).await {
            return c;
        }
    }
}

async fn hello(ws: &mut Ws, vv: Option<&[u8]>, peer: Option<u64>) {
    let h = json!({
        "type": "hello",
        "protocol": 1,
        "vv": vv.map(|v| STANDARD.encode(v)),
        "peer": peer.map(|p| p.to_string()),
        "client": "diagrove-test",
    });
    ws.send(Message::Text(h.to_string().into())).await.unwrap();
}

/// A live client: its socket, its replica and what it has seen.
struct Client {
    ws: Ws,
    replica: Replica,
    peer: u64,
    welcome: Value,
    seq: u32,
    /// Update frames sent and not yet acked.
    pending: usize,
    /// Log positions this client has: its own acked updates and the broadcasts.
    seen: BTreeSet<i64>,
}

impl Client {
    async fn join(s: &TestServer, path: &str, who: Who<'_>) -> Client {
        let mut ws = open(s, path, who).await.expect("upgrade");
        hello(&mut ws, None, None).await;
        let Frame::Json(welcome) = next(&mut ws).await else {
            panic!("expected welcome");
        };
        assert_eq!(welcome["type"], "welcome", "{welcome}");
        let Frame::Bin(sync) = next(&mut ws).await else {
            panic!("expected the sync frame");
        };
        assert_eq!(sync[0], 0x02);
        let peer = welcome["peer"]
            .as_str()
            .map_or(0, |p| p.parse::<u64>().unwrap());
        let replica = Replica::load(&sync[1..], peer.max(1)).unwrap();
        Client {
            ws,
            replica,
            peer,
            welcome,
            seq: 0,
            pending: 0,
            seen: BTreeSet::new(),
        }
    }

    async fn send_raw(&mut self, bytes: &[u8]) -> u32 {
        self.seq += 1;
        let mut f = vec![0x01];
        f.extend_from_slice(&self.seq.to_be_bytes());
        f.extend_from_slice(bytes);
        self.ws.send(Message::Binary(f.into())).await.unwrap();
        self.pending += 1;
        self.seq
    }

    /// Sends the replica's new updates.
    async fn flush(&mut self) {
        for u in self.replica.take_updates() {
            self.send_raw(&u).await;
        }
    }

    /// Handles one frame: imports broadcasts, records acks; returns other JSON.
    async fn handle(&mut self, f: Frame) -> Option<Value> {
        match f {
            Frame::Bin(b) => {
                assert_eq!(b[0], 0x01, "only update frames after the welcome");
                let log_seq = u64::from_be_bytes(b[1..9].try_into().unwrap()) as i64;
                self.replica.import(&b[9..]).unwrap();
                self.seen.insert(log_seq);
                None
            }
            Frame::Json(v) if v["type"] == "ack" => {
                self.pending -= 1;
                if let Some(n) = v["log_seq"].as_i64() {
                    self.seen.insert(n);
                }
                None
            }
            Frame::Json(v) => Some(v),
            Frame::Closed(c) => panic!("socket closed: {c:?}"),
        }
    }

    /// Handles frames until `done`, failing after 5 s.
    async fn until(&mut self, done: impl Fn(&Client) -> bool) {
        let end = tokio::time::Instant::now() + WAIT;
        while !done(self) {
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            let f = next_within(&mut self.ws, left)
                .await
                .expect("the condition within 5 s");
            if let Some(v) = self.handle(f).await {
                panic!("unexpected frame {v}");
            }
        }
    }

    /// Handles what has already arrived.
    async fn drain(&mut self) {
        while let Some(f) = next_within(&mut self.ws, Duration::from_millis(2)).await {
            if let Some(v) = self.handle(f).await {
                panic!("unexpected frame {v}");
            }
        }
    }

    /// The next ack, importing broadcasts on the way.
    async fn ack(&mut self) -> Value {
        loop {
            match next(&mut self.ws).await {
                Frame::Json(v) if v["type"] == "ack" => {
                    self.pending -= 1;
                    if let Some(n) = v["log_seq"].as_i64() {
                        self.seen.insert(n);
                    }
                    return v;
                }
                f => {
                    if let Some(v) = self.handle(f).await {
                        panic!("unexpected frame {v}");
                    }
                }
            }
        }
    }

    /// The next JSON frame other than an ack, importing broadcasts on the way.
    async fn json(&mut self) -> Value {
        loop {
            let f = next(&mut self.ws).await;
            if let Some(v) = self.handle(f).await {
                return v;
            }
        }
    }
}

fn base_text() -> String {
    diagrove_compat_drawio::export(rc::base().document())
}

/// Moves shape `a` to (x, 5).
fn move_a(r: &mut Replica, x: f64) {
    r.apply(diagrove_replica::Op::Move {
        page: rc::PAGE.into(),
        id: "a".into(),
        to: diagrove_geom::Point::new(x, 5.0),
    })
    .unwrap();
}

async fn storage(s: &TestServer, doc: &str) -> Value {
    let r = s
        .anon(Method::GET, &format!("/api/test/documents/{doc}/storage"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r.json().await.unwrap()
}

async fn get_doc(s: &TestServer, b: &Browser, doc: &str) -> (String, String) {
    let r = s
        .as_browser(b, Method::GET, &format!("/api/documents/{doc}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let etag = r.headers()["etag"].to_str().unwrap().to_owned();
    (etag, r.text().await.unwrap())
}

fn imported(text: &str) -> diagrove_model::Document {
    diagrove_compat_drawio::import(text.as_bytes())
        .unwrap()
        .document
}

macro_rules! require_db {
    () => {
        match std::env::var("DIAGROVE_TEST_DATABASE_URL") {
            Ok(u) if !u.is_empty() => u,
            _ => {
                eprintln!("DIAGROVE_TEST_DATABASE_URL not set: skipping this database test");
                return;
            }
        }
    };
}

/// 08 "Connecting": the checks before the upgrade, in order.
#[tokio::test]
async fn checks_before_the_upgrade() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let other = s.user("other").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let public = s.public.clone();
    // No subprotocol.
    let r = open_with(&s, &path, Who::Browser(&owner), None, Some(&public)).await;
    assert_eq!(r.err(), Some(400));
    // No credentials.
    let r = open_with(&s, &path, Who::Anon, Some("diagrove-sync.1"), None).await;
    assert_eq!(r.err(), Some(401));
    // A session from another origin, and one without Origin.
    let bad = Some("http://evil.example");
    let r = open_with(
        &s,
        &path,
        Who::Browser(&owner),
        Some("diagrove-sync.1"),
        bad,
    )
    .await;
    assert_eq!(r.err(), Some(403));
    let r = open_with(
        &s,
        &path,
        Who::Browser(&owner),
        Some("diagrove-sync.1"),
        None,
    )
    .await;
    assert_eq!(r.err(), Some(403));
    // No access, and no such document.
    assert_eq!(open(&s, &path, Who::Browser(&other)).await.err(), Some(404));
    let r = open(&s, "/api/documents/nope/sync", Who::Browser(&owner)).await;
    assert_eq!(r.err(), Some(404));
    // A view link that does not exist.
    let r = open(&s, "/api/links/nope/sync", Who::Anon).await;
    assert_eq!(r.err(), Some(404));
    assert!(open(&s, &path, Who::Browser(&owner)).await.is_ok());
}

/// 08 "Connecting": the handshake's own close codes.
#[tokio::test]
async fn handshake_close_codes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    // A first frame that is not hello.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    ws.send(Message::Text("{\"type\":\"ping\",\"id\":1}".into()))
        .await
        .unwrap();
    assert_eq!(closed(&mut ws).await, Some(4400));
    // Another protocol version.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    let h = json!({"type": "hello", "protocol": 2, "vv": null, "peer": null});
    ws.send(Message::Text(h.to_string().into())).await.unwrap();
    assert_eq!(closed(&mut ws).await, Some(4426));
    // A peer the server never issued.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    let vv = Replica::new(1).version();
    hello(&mut ws, Some(&vv), Some(12345)).await;
    assert_eq!(closed(&mut ws).await, Some(4409));
}

/// 08 "Updates, acks and nacks", "Peers": edits reach the other client, are acked
/// with log positions, are sealed for HTTP readers and survive a reconnect.
#[tokio::test]
async fn edits_reach_everyone_and_are_sealed() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    let mut b = Client::join(&s, &path, Who::Browser(&ed)).await;
    assert_eq!(a.welcome["role"], "owner");
    assert_eq!(a.welcome["readonly"], false);
    assert_eq!(a.welcome["protocol"], 1);
    assert_eq!(a.welcome["limits"]["update_bytes"], 4194304);
    assert_eq!(b.welcome["participants"].as_array().unwrap().len(), 1);
    assert_ne!(a.peer, b.peer);
    assert!(
        a.replica.page(rc::PAGE).is_some(),
        "page keys survive import"
    );

    move_a(&mut a.replica, 77.0);
    let sent = a.replica.take_updates();
    for u in &sent {
        a.send_raw(u).await;
    }
    a.until(|c| c.pending == 0).await;
    assert_eq!(a.seen.iter().next_back(), Some(&1));
    b.until(|c| c.seen.contains(&1)).await;
    assert!(a.replica.same_state(&b.replica));

    // An update the server already has is acked without a log position.
    let seq = a.send_raw(&sent[0]).await;
    let v = a.ack().await;
    assert_eq!(v, json!({"type": "ack", "seq": seq, "log_seq": null}));

    // HTTP readers get a sealed version whose import is the live document.
    let (etag, text) = get_doc(&s, &owner, &doc).await;
    assert_eq!(etag, "\"2\"");
    assert_eq!(text, diagrove_compat_drawio::export(a.replica.document()));
    let kind: (String,) =
        sqlx::query_as("SELECT kind FROM document_versions WHERE document_id = $1 AND version = 2")
            .bind(&doc)
            .fetch_one(s.state.store.pool())
            .await
            .unwrap();
    assert_eq!(kind.0, "auto");
    // A second read does not seal again.
    assert_eq!(get_doc(&s, &owner, &doc).await.0, "\"2\"");

    // A reconnect with the issued peer and its version gets only what it misses.
    let vv = b.replica.version();
    let peer = b.peer;
    drop(b);
    move_a(&mut a.replica, 88.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    let mut ws = open(&s, &path, Who::Browser(&ed)).await.unwrap();
    hello(&mut ws, Some(&vv), Some(peer)).await;
    let Frame::Json(w) = next(&mut ws).await else {
        panic!()
    };
    assert_eq!(w["peer"], peer.to_string());
    assert_eq!(w["log_seq"], 2);
    let Frame::Bin(sync) = next(&mut ws).await else {
        panic!()
    };
    assert_eq!(sync[0], 0x02);
    let mut b2 = Replica::load(&a.replica.snapshot(), 6).unwrap();
    b2.import(&sync[1..]).unwrap();
    assert!(b2.same_state(&a.replica));
    // Another user may not take that peer.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    hello(&mut ws, Some(&vv), Some(peer)).await;
    assert_eq!(closed(&mut ws).await, Some(4409));
}

/// 08 "Updates, acks and nacks": a gap is nacked; a broken update is rejected, the
/// socket closed with 4409 and the peer retired.
#[tokio::test]
async fn nack_and_reject() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    // Two local changes; only the second is sent.
    move_a(&mut a.replica, 10.0);
    let first = a.replica.take_updates();
    let vv = a.replica.version();
    move_a(&mut a.replica, 20.0);
    let second = a.replica.updates_since(&vv).unwrap();
    let seq = a.send_raw(&second).await;
    let v = a.json().await;
    assert_eq!(v["type"], "nack");
    assert_eq!(v["seq"], seq);
    assert_eq!(v["code"], "gap");
    assert!(STANDARD.decode(v["vv"].as_str().unwrap()).is_ok());
    a.pending -= 1;
    // Resending in order is accepted.
    for u in &first {
        a.send_raw(u).await;
    }
    a.send_raw(&second).await;
    a.until(|c| c.pending == 0).await;
    assert_eq!(a.seen.len(), 2);

    // An update that is not a Loro update.
    let seq = a.send_raw(b"not an update").await;
    let v = a.json().await;
    assert_eq!(v["type"], "reject");
    assert_eq!(v["seq"], seq);
    assert_eq!(v["code"], "invalid");
    assert_eq!(closed(&mut a.ws).await, Some(4409));
    // The peer is retired.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    hello(&mut ws, Some(&a.replica.version()), Some(a.peer)).await;
    assert_eq!(closed(&mut ws).await, Some(4409));

    // An update written under another peer.
    let mut c = Client::join(&s, &path, Who::Browser(&owner)).await;
    let mut other = Replica::load(&c.replica.snapshot(), c.peer + 1).unwrap();
    move_a(&mut other, 30.0);
    let u = other.take_updates().remove(0);
    c.send_raw(&u).await;
    let v = c.json().await;
    assert_eq!(
        (v["type"].as_str(), v["code"].as_str()),
        (Some("reject"), Some("peer"))
    );

    // A frame out of sequence closes 4400.
    let mut c = Client::join(&s, &path, Who::Browser(&owner)).await;
    c.seq = 5;
    c.send_raw(b"x").await;
    assert_eq!(closed(&mut c.ws).await, Some(4400));
}

/// 08 "Roles during a session": read-only sockets, and access changes reaching open
/// sockets within 1 s.
#[tokio::test]
async fn roles_change_on_open_sockets() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let u = s.user("user").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let g = s.grant(&owner, &doc, &u.email, "viewer").await;
    let gid = g["id"].as_str().unwrap().to_owned();
    let path = format!("/api/documents/{doc}/sync");
    let mut v = Client::join(&s, &path, Who::Browser(&u)).await;
    assert_eq!(v.welcome["role"], "viewer");
    assert_eq!(v.welcome["readonly"], true);
    assert_eq!(v.welcome["readonly_reason"], "role");
    // Raised to editor.
    let set = |role: &str| {
        s.as_browser(
            &owner,
            Method::PATCH,
            &format!("/api/documents/{doc}/grants/{gid}"),
        )
        .json(&json!({"role": role}))
    };
    let t = std::time::Instant::now();
    assert_eq!(set("editor").send().await.unwrap().status(), 200);
    let m = v.json().await;
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(
        m,
        json!({"type": "role", "role": "editor", "readonly": false, "readonly_reason": null})
    );
    move_a(&mut v.replica, 1.0);
    v.flush().await;
    v.until(|c| c.pending == 0).await;
    // Lowered to viewer: an update is then refused.
    assert_eq!(set("viewer").send().await.unwrap().status(), 200);
    let m = v.json().await;
    assert_eq!(m["readonly_reason"], "role");
    move_a(&mut v.replica, 2.0);
    v.flush().await;
    let m = v.json().await;
    assert_eq!(
        (m["type"].as_str(), m["code"].as_str()),
        (Some("reject"), Some("forbidden"))
    );
    assert_eq!(closed(&mut v.ws).await, Some(4409));
    // Removed: the socket closes with 4404.
    let mut v = Client::join(&s, &path, Who::Browser(&u)).await;
    let t = std::time::Instant::now();
    let r = s
        .as_browser(
            &owner,
            Method::DELETE,
            &format!("/api/documents/{doc}/grants/{gid}"),
        )
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert_eq!(closed(&mut v.ws).await, Some(4404));
    assert!(t.elapsed() < Duration::from_secs(1));

    // Sign-out closes the session's sockets with 4401.
    let mut o = Client::join(&s, &path, Who::Browser(&owner)).await;
    let r = s
        .as_browser(&owner, Method::POST, "/auth/logout")
        .send()
        .await
        .unwrap();
    assert!(
        r.status().is_success() || r.status().is_redirection(),
        "{}",
        r.status()
    );
    assert_eq!(closed(&mut o.ws).await, Some(4401));
}

/// 08 "Roles during a session": an expiring session, a view link and its revocation.
#[tokio::test]
async fn expiry_and_view_links() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let r = s
        .as_browser(&owner, Method::POST, &format!("/api/documents/{doc}/links"))
        .json(&json!({"role": "viewer"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let link: Value = r.json().await.unwrap();
    let lid = link["id"].as_str().unwrap().to_owned();
    let mut anon = Client::join(&s, &format!("/api/links/{lid}/sync"), Who::Anon).await;
    assert_eq!(anon.welcome["peer"], Value::Null);
    assert_eq!(anon.welcome["readonly"], true);
    let path = format!("/api/documents/{doc}/sync");
    let mut o = Client::join(&s, &path, Who::Browser(&owner)).await;
    move_a(&mut o.replica, 3.0);
    o.flush().await;
    o.until(|c| c.pending == 0).await;
    anon.until(|c| c.seen.contains(&1)).await;
    // A view link may not write: it has no peer.
    anon.send_raw(b"x").await;
    let m = anon.json().await;
    assert_eq!(m["code"], "forbidden");
    // Revoking the link closes its sockets.
    let mut anon = Client::join(&s, &format!("/api/links/{lid}/sync"), Who::Anon).await;
    let r = s
        .as_browser(
            &owner,
            Method::DELETE,
            &format!("/api/documents/{doc}/links/{lid}"),
        )
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert_eq!(closed(&mut anon.ws).await, Some(4404));
    // The session's idle expiry passes on the server's clock.
    s.advance(15 * 24 * 3600).await;
    assert_eq!(closed(&mut o.ws).await, Some(4401));
}

/// 08 "Whole-document saves alongside live sessions".
#[tokio::test]
async fn saves_are_changes_to_the_live_state() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let d = format!("/api/documents/{doc}");
    let path = format!("{d}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    // A save made with the current version reaches the live client.
    let mut edited = rc::base();
    move_a(&mut edited, 400.0);
    let body = diagrove_compat_drawio::export(edited.document());
    let r = s
        .as_browser(&owner, Method::PUT, &d)
        .header("if-match", "\"1\"")
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["etag"], "\"2\"");
    a.until(|c| c.seen.contains(&1)).await;
    rc::same(
        a.replica.document(),
        &imported(&body),
        "the save as seen live",
    );
    // The version's text is the body as sent.
    assert_eq!(
        get_doc(&s, &owner, &d.replace("/api/documents/", ""))
            .await
            .1,
        body
    );
    // A live edit makes a save on version 2 stale.
    move_a(&mut a.replica, 5.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    let r = s
        .as_browser(&owner, Method::PUT, &d)
        .header("if-match", "\"2\"")
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 409);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["current_version"], 3);
    // A body that does not import is refused.
    let r = s
        .as_browser(&owner, Method::PUT, &d)
        .header("if-match", "\"3\"")
        .body("<mxfile><diagram name=\"x\">xx</diagram></mxfile>")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
    // Saving the same text again logs no update but still makes a version.
    let (_, text) = get_doc(&s, &owner, &doc).await;
    let put = |v: i64, t: String| {
        s.as_browser(&owner, Method::PUT, &d)
            .header("if-match", format!("\"{v}\""))
            .body(t)
    };
    assert_eq!(put(3, text.clone()).send().await.unwrap().status(), 200);
    let before = storage(&s, &doc).await["log_seq"].clone();
    assert_eq!(put(4, text).send().await.unwrap().status(), 200);
    assert_eq!(storage(&s, &doc).await["log_seq"], before);
    assert_eq!(get_doc(&s, &owner, &doc).await.0, "\"5\"");
}

/// 08 "Persistence": the update log, compaction, and loading from storage again.
#[tokio::test]
async fn log_compaction_and_reload() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    for i in 0..5 {
        move_a(&mut a.replica, f64::from(i));
        a.flush().await;
    }
    a.until(|c| c.pending == 0).await;
    let st = storage(&s, &doc).await;
    assert_eq!(st["log_seq"], 5);
    assert_eq!(st["log_rows"], 5);
    assert_eq!(st["sockets"], 1);
    assert_eq!(st["unsealed"], true);
    let r = s
        .anon(Method::POST, &format!("/api/test/documents/{doc}/compact"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let st: Value = r.json().await.unwrap();
    assert_eq!(st["log_rows"], 0);
    assert_eq!(st["snapshot_seq"], 5);
    // The last socket leaving seals; a new socket loads the same state.
    drop(a);
    let mut sealed = false;
    for _ in 0..50 {
        let st = storage(&s, &doc).await;
        if st["unsealed"] == false && st["sockets"] == 0 {
            sealed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(sealed);
    let b = Client::join(&s, &path, Who::Browser(&owner)).await;
    assert_eq!(b.welcome["log_seq"], 5);
    assert_eq!(b.welcome["version"], 2);
    let (_, text) = get_doc(&s, &owner, &doc).await;
    assert_eq!(text, diagrove_compat_drawio::export(b.replica.document()));
}

/// 08 "Limits": sockets per user, frame sizes, read-only over the quota.
#[tokio::test]
async fn limits() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut open_ones = Vec::new();
    for _ in 0..20 {
        open_ones.push(open(&s, &path, Who::Browser(&owner)).await.unwrap());
    }
    assert_eq!(open(&s, &path, Who::Browser(&owner)).await.err(), Some(503));
    drop(open_ones);
    tokio::time::sleep(Duration::from_millis(200)).await;
    // An update frame over 4 MiB.
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    a.send_raw(&vec![0u8; (4 << 20) + 1]).await;
    assert_eq!(closed(&mut a.ws).await, Some(4413));
    // A text frame over 64 KiB.
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    let big = json!({"type": "presence", "x": "y".repeat(70_000)}).to_string();
    a.ws.send(Message::Text(big.into())).await.unwrap();
    assert_eq!(closed(&mut a.ws).await, Some(4413));
    // Ping and pong.
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    a.ws.send(Message::Text("{\"type\":\"ping\",\"id\":7}".into()))
        .await
        .unwrap();
    assert_eq!(a.json().await, json!({"type": "pong", "id": 7}));
}

/// 08 "Limits": a document whose owner is over the byte quota is read-only for all;
/// sealed versions count against the quota.
#[tokio::test]
async fn read_only_over_the_quota() {
    let db = require_db!();
    let text = base_text();
    let quota = text.len() * 3 / 2;
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_BYTES".into(), quota.to_string());
    })
    .await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &text).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    assert_eq!(a.welcome["readonly"], false);
    move_a(&mut a.replica, 9.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    // Sealing a second copy puts the owner over the quota.
    get_doc(&s, &owner, &doc).await;
    let m = a.json().await;
    assert_eq!(
        m,
        json!({"type": "role", "role": "owner", "readonly": true, "readonly_reason": "quota_exceeded"})
    );
    move_a(&mut a.replica, 10.0);
    a.flush().await;
    let m = a.json().await;
    assert_eq!(
        (m["type"].as_str(), m["code"].as_str()),
        (Some("reject"), Some("quota_exceeded"))
    );
    let b = Client::join(&s, &path, Who::Browser(&owner)).await;
    assert_eq!(b.welcome["readonly_reason"], "quota_exceeded");
}

/// M3-13: several clients edit at random over real sockets, undo and redo included;
/// everyone converges on the server's state, and the sealed text imports to it.
#[tokio::test]
async fn multi_client_soak() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SYNC".into(), "100000/60".into());
    })
    .await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let path = format!("/api/documents/{doc}/sync");
    let rounds: usize = std::env::var("DIAGROVE_SOAK_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let mut runner = TestRunner::deterministic();
    let steps = proptest::collection::vec((0usize..4, 0u8..8, rc::seed()), 150);
    for round in 0..rounds {
        let mut clients = Vec::new();
        for i in 0..4 {
            let who = if i % 2 == 0 {
                Who::Browser(&owner)
            } else {
                Who::Browser(&ed)
            };
            clients.push(Client::join(&s, &path, who).await);
        }
        let mut counters = [0usize; 4];
        let plan = steps.new_tree(&mut runner).unwrap().current();
        for (who, action, seed) in plan {
            let c = &mut clients[who];
            match action {
                0..=3 => {
                    let op = rc::resolve(
                        &seed,
                        &c.replica,
                        &format!("r{round}c{who}n"),
                        &mut counters[who],
                    );
                    let _ = c.replica.apply(op);
                }
                4 => {
                    if c.replica.can_undo() {
                        c.replica.undo().unwrap();
                    }
                }
                5 => {
                    if c.replica.can_redo() {
                        c.replica.redo().unwrap();
                    }
                }
                6 => c.flush().await,
                _ => c.drain().await,
            }
        }
        for c in &mut clients {
            c.flush().await;
        }
        for c in &mut clients {
            c.until(|c| c.pending == 0).await;
        }
        let last = storage(&s, &doc).await["log_seq"].as_i64().unwrap();
        for c in &mut clients {
            let from = c.welcome["log_seq"].as_i64().unwrap();
            c.until(|c| (from + 1..=last).all(|n| c.seen.contains(&n)))
                .await;
        }
        for c in &clients[1..] {
            assert!(c.replica.same_state(&clients[0].replica), "round {round}");
        }
        let (_, text) = get_doc(&s, &owner, &doc).await;
        assert_eq!(
            text,
            diagrove_compat_drawio::export(clients[0].replica.document())
        );
    }
}

/// 08 "Limits": new sockets count in the `SYNC` bucket, per user.
#[tokio::test]
async fn new_sockets_are_rate_limited() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SYNC".into(), "3/60".into());
    })
    .await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    for _ in 0..3 {
        drop(open(&s, &path, Who::Browser(&owner)).await.unwrap());
    }
    assert_eq!(open(&s, &path, Who::Browser(&owner)).await.err(), Some(429));
    // Another user has their own bucket.
    let other = s.user("other").await;
    s.grant(&owner, &doc, &other.email, "viewer").await;
    assert!(open(&s, &path, Who::Browser(&other)).await.is_ok());
}

/// 08 "Limits": the server stops reading a socket over the update rate; a frame that
/// has waited more than 10 s (counted from when the backlog began, not from when the
/// server reads it) closes 4429.
#[tokio::test]
async fn a_backlog_over_the_rate_closes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    move_a(&mut a.replica, 1.0);
    let u = a.replica.take_updates().remove(0);
    // 480 frames at once: the last of them waits (480 - 120) / 30 = 12 s.
    for _ in 0..480 {
        a.send_raw(&u).await;
    }
    let t = std::time::Instant::now();
    let code = loop {
        match next_within(&mut a.ws, Duration::from_secs(20)).await {
            Some(Frame::Closed(c)) => break c,
            Some(_) => {}
            None => panic!("no close within 20 s"),
        }
    };
    assert_eq!(code, Some(4429));
    assert!(t.elapsed() < Duration::from_secs(12), "{:?}", t.elapsed());
}

/// 08 "Limits": a client that spends its burst and then keeps under the rate is held
/// back but never closed.
#[tokio::test]
async fn keeping_under_the_rate_is_not_closed() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    move_a(&mut a.replica, 1.0);
    let u = a.replica.take_updates().remove(0);
    for _ in 0..120 {
        a.send_raw(&u).await;
    }
    // 12 s at 28 frames per second.
    let mut tick = tokio::time::interval(Duration::from_millis(1000 / 28));
    for _ in 0..(12 * 28) {
        tick.tick().await;
        a.send_raw(&u).await;
        a.drain().await;
    }
    a.until(|c| c.pending == 0).await;
}
