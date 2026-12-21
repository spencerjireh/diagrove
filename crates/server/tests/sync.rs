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
    /// `join`, `leave` and `presence` messages received, oldest first.
    events: Vec<Value>,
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
            events: Vec::new(),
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
            Frame::Json(v) if matches!(v["type"].as_str(), Some("join" | "leave" | "presence")) => {
                self.events.push(v);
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

    /// The first recorded event of type `ty`, waiting up to `wait` for it.
    async fn event_within(&mut self, ty: &str, wait: Duration) -> Option<Value> {
        let end = tokio::time::Instant::now() + wait;
        loop {
            if let Some(i) = self.events.iter().position(|e| e["type"] == ty) {
                return Some(self.events.remove(i));
            }
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            let f = next_within(&mut self.ws, left).await?;
            if let Some(v) = self.handle(f).await {
                panic!("unexpected frame {v}");
            }
        }
    }

    async fn event(&mut self, ty: &str) -> Value {
        self.event_within(ty, WAIT)
            .await
            .unwrap_or_else(|| panic!("no {ty} within 5 s"))
    }

    async fn send_json(&mut self, v: Value) {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .unwrap();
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

/// 08 "Presence": join, presence with coalescing, the field checks, anonymous
/// readers, leave.
#[tokio::test]
async fn presence() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    let mut b = Client::join(&s, &path, Who::Browser(&ed)).await;
    // `a` hears of `b`; `b`'s welcome lists `a`.
    let j = a.event("join").await;
    let p = &j["participant"];
    assert_eq!(p["session"], b.welcome["session"]);
    assert_eq!(p["kind"], "person");
    assert_eq!(p["role"], "editor");
    assert_eq!(p["user"]["id"], ed.id);
    assert_eq!(p["token"], Value::Null);
    assert_eq!(p["presence"], Value::Null);
    let colours = [
        "#d1495b", "#edae49", "#00798c", "#30638e", "#6a4c93", "#2a9d8f", "#e76f51", "#8ab17d",
        "#b5838d", "#3d5a80", "#9b5de5", "#f15bb5",
    ];
    assert!(colours.contains(&p["colour"].as_str().unwrap()));
    assert_eq!(
        b.welcome["participants"][0]["session"],
        a.welcome["session"]
    );
    assert_eq!(
        b.welcome["me"]["colour"], p["colour"],
        "the colour is stable"
    );

    // A presence message reaches the other within 1 s, with the whole presence.
    let t = std::time::Instant::now();
    a.send_json(json!({"type": "presence", "cursor": {"page": "p", "x": 1.5, "y": 2}}))
        .await;
    let m = b.event("presence").await;
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(m["session"], a.welcome["session"]);
    assert_eq!(
        m["presence"],
        json!({"cursor": {"page": "p", "x": 1.5, "y": 2}})
    );
    a.send_json(json!({"type": "presence", "selection": {"page": "p", "ids": ["a", "b"]}}))
        .await;
    let m = b.event("presence").await;
    assert_eq!(
        m["presence"]["cursor"]["x"], 1.5,
        "absent fields are unchanged"
    );
    assert_eq!(m["presence"]["selection"]["ids"], json!(["a", "b"]));
    a.send_json(json!({"type": "presence", "cursor": null}))
        .await;
    let m = b.event("presence").await;
    assert_eq!(m["presence"]["cursor"], Value::Null);

    // Twenty quick changes arrive coalesced, the latest last.
    for i in 0..20 {
        a.send_json(json!({"type": "presence", "viewport": {"page": "p", "x": i, "y": 0, "width": 10, "height": 10}}))
            .await;
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    let mut got = Vec::new();
    while let Some(m) = b.event_within("presence", Duration::from_millis(300)).await {
        got.push(m["presence"]["viewport"]["x"].as_i64().unwrap());
    }
    assert!(got.len() < 20, "{got:?}");
    assert_eq!(got.last(), Some(&19));

    // An anonymous view-link reader sees presence but is not a participant.
    let r = s
        .as_browser(&owner, Method::POST, &format!("/api/documents/{doc}/links"))
        .json(&json!({"role": "viewer"}))
        .send()
        .await
        .unwrap();
    let lid = r.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut anon = Client::join(&s, &format!("/api/links/{lid}/sync"), Who::Anon).await;
    assert_eq!(anon.welcome["participants"].as_array().unwrap().len(), 2);
    anon.send_json(json!({"type": "presence", "cursor": {"page": "p", "x": 0, "y": 0}}))
        .await;
    a.send_json(json!({"type": "presence", "following": b.welcome["session"]}))
        .await;
    let m = anon.event("presence").await;
    assert_eq!(m["presence"]["following"], b.welcome["session"]);
    let m = b.event("presence").await;
    assert_eq!(
        m["session"], a.welcome["session"],
        "nothing from the anonymous reader"
    );
    assert!(a
        .event_within("join", Duration::from_millis(300))
        .await
        .is_none());

    // Leaving is announced within 1 s.
    let session = b.welcome["session"].clone();
    let t = std::time::Instant::now();
    drop(b);
    let m = a.event("leave").await;
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(m["session"], session);

    // Fields that break the rules close 4400.
    for bad in [
        json!({"type": "presence", "cursor": {"page": "p", "x": "1", "y": 0}}),
        json!({"type": "presence", "cursor": {"page": "p", "x": 1}}),
        json!({"type": "presence", "selection": {"page": "p", "ids": vec!["x"; 1001]}}),
        json!({"type": "presence", "following": "x".repeat(1025)}),
        json!({"type": "presence", "viewport": 3}),
    ] {
        let mut c = Client::join(&s, &path, Who::Browser(&ed)).await;
        c.send_json(bad).await;
        assert_eq!(closed(&mut c.ws).await, Some(4400));
    }
}

async fn versions(s: &TestServer, b: &Browser, doc: &str, query: &str) -> Value {
    let r = s
        .as_browser(
            b,
            Method::GET,
            &format!("/api/documents/{doc}/versions{query}"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r.json().await.unwrap()
}

fn numbers(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_i64().unwrap())
        .collect()
}

/// 08 "Version history": listing, reading, naming, who may.
#[tokio::test]
async fn history_routes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let viewer = s.user("viewer").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    s.grant(&owner, &doc, &viewer.email, "viewer").await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&ed)).await;
    move_a(&mut a.replica, 50.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    // Listing seals live edits first.
    let list = versions(&s, &owner, &doc, "").await;
    assert_eq!(numbers(&list), vec![2, 1]);
    let v2 = &list[0];
    assert_eq!(v2["kind"], "auto");
    assert_eq!(v2["name"], Value::Null);
    assert_eq!(v2["restored_from"], Value::Null);
    assert!(v2["created_at"].is_string());
    assert!(v2["size"].as_i64().unwrap() > 0);
    let me: Value = s
        .as_browser(&ed, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        v2["authors"],
        json!([{"user": {"id": ed.id, "name": me["name"]}, "token": null, "agent": false}])
    );
    assert_eq!(list[1]["kind"], "create");
    assert_eq!(list[1]["authors"][0]["user"]["id"], owner.id);
    assert_eq!(
        numbers(&versions(&s, &owner, &doc, "?before=2").await),
        vec![1]
    );
    assert_eq!(
        numbers(&versions(&s, &owner, &doc, "?limit=1").await),
        vec![2]
    );
    let r = s
        .as_browser(
            &owner,
            Method::GET,
            &format!("/api/documents/{doc}/versions?limit=0"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    // Reading a version.
    let r = s
        .as_browser(
            &ed,
            Method::GET,
            &format!("/api/documents/{doc}/versions/1"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["etag"], "\"1\"");
    assert_eq!(
        r.headers()["content-disposition"],
        "attachment; filename=\"document.drawio\""
    );
    assert_eq!(r.text().await.unwrap(), base_text());
    let r = s
        .as_browser(
            &ed,
            Method::GET,
            &format!("/api/documents/{doc}/versions/9"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
    // Viewers are refused.
    let r = s
        .as_browser(
            &viewer,
            Method::GET,
            &format!("/api/documents/{doc}/versions"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    // Naming with nothing unsealed names the latest: 200.
    let name = |b: &Browser, body: Value| {
        s.as_browser(b, Method::POST, &format!("/api/documents/{doc}/versions"))
            .json(&body)
    };
    let r = name(&ed, json!({"name": "  first  "}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        (v["version"].as_i64(), v["name"].as_str()),
        (Some(2), Some("first"))
    );
    // With live edits it seals first: 201.
    move_a(&mut a.replica, 60.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    let r = name(&ed, json!({"name": "second"})).send().await.unwrap();
    assert_eq!(r.status(), 201);
    assert_eq!(r.json::<Value>().await.unwrap()["version"], 3);
    for bad in [
        json!({"name": "   "}),
        json!({"name": "x".repeat(201)}),
        json!({}),
    ] {
        assert_eq!(name(&ed, bad).send().await.unwrap().status(), 422);
    }
    assert_eq!(
        name(&viewer, json!({"name": "x"}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    // Renaming and removing a name.
    let patch = |v: i64, body: Value| {
        s.as_browser(
            &ed,
            Method::PATCH,
            &format!("/api/documents/{doc}/versions/{v}"),
        )
        .json(&body)
    };
    let r = patch(3, json!({"name": null})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.json::<Value>().await.unwrap()["name"], Value::Null);
    assert_eq!(patch(3, json!({})).send().await.unwrap().status(), 422);
    assert_eq!(
        patch(99, json!({"name": "x"}))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );

    // Tokens: any token of an editor reads history, only an edit token changes it.
    let token = |scope: &str| {
        s.as_browser(&ed, Method::POST, "/api/tokens")
            .json(&json!({"name": scope, "scope": scope}))
    };
    let read: Value = token("read").send().await.unwrap().json().await.unwrap();
    let read = read["token"].as_str().unwrap().to_owned();
    let edit: Value = token("edit").send().await.unwrap().json().await.unwrap();
    let edit = edit["token"].as_str().unwrap().to_owned();
    let list_path = format!("/api/documents/{doc}/versions");
    let r = s
        .as_token(&read, Method::GET, &list_path)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = s
        .as_token(&read, Method::POST, &list_path)
        .json(&json!({"name": "x"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let r = s
        .as_token(&edit, Method::POST, &list_path)
        .json(&json!({"name": "by agent"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // Changes made with a token are marked as an agent's.
    let mut r = rc::base();
    move_a(&mut r, 70.0);
    let resp = s
        .as_token(&edit, Method::PUT, &format!("/api/documents/{doc}"))
        .header("if-match", "\"3\"")
        .body(diagrove_compat_drawio::export(r.document()))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let list = versions(&s, &owner, &doc, "?limit=1").await;
    let author = &list[0]["authors"][0];
    assert_eq!(author["agent"], true);
    assert_eq!(author["token"]["name"], "edit");
    assert_eq!(author["user"]["id"], ed.id);
}

/// 08 "Restore": a change to the live state, sealed as `restore`, audited.
#[tokio::test]
async fn restore_is_a_live_change() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    move_a(&mut a.replica, 300.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    let r = s
        .as_browser(
            &owner,
            Method::POST,
            &format!("/api/documents/{doc}/versions/1/restore"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let v = r.json::<Value>().await.unwrap()["version"]
        .as_i64()
        .unwrap();
    assert_eq!(v, 3, "version 2 seals the live edit, 3 is the restore");
    // The live client receives it as an update.
    let last = storage(&s, &doc).await["log_seq"].as_i64().unwrap();
    a.until(|c| c.seen.contains(&last)).await;
    let (etag, text) = get_doc(&s, &owner, &doc).await;
    assert_eq!(etag, "\"3\"");
    assert_eq!(text, diagrove_compat_drawio::export(a.replica.document()));
    rc::same(
        a.replica.document(),
        &imported(&base_text()),
        "restored content",
    );
    let list = versions(&s, &owner, &doc, "").await;
    assert_eq!(numbers(&list), vec![3, 2, 1]);
    assert_eq!(list[0]["kind"], "restore");
    assert_eq!(list[0]["restored_from"], 1);
    assert_eq!(list[0]["authors"][0]["user"]["id"], owner.id);
    // Version 1 and 2 stay as they were.
    let r = s
        .as_browser(
            &owner,
            Method::GET,
            &format!("/api/documents/{doc}/versions/1"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.text().await.unwrap(), base_text());
    let audit = s.audit_actions().await;
    let row = audit
        .iter()
        .find(|r| r["action"] == "version_restored")
        .expect("audited");
    assert_eq!(row["target"], doc);
    assert_eq!(row["detail"], json!({"from": 1, "version": 3}));
    let r = s
        .as_browser(
            &owner,
            Method::POST,
            &format!("/api/documents/{doc}/versions/42/restore"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
}

/// 08 "Retention" (A12): the hourly thinning on the server's clock.
#[tokio::test]
async fn retention_thins_history() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let d = format!("/api/documents/{doc}");
    let save = |b: &Browser, v: i64, x: f64| {
        let mut r = rc::base();
        move_a(&mut r, x);
        s.as_browser(b, Method::PUT, &d)
            .header("if-match", format!("\"{v}\""))
            .body(diagrove_compat_drawio::export(r.document()))
    };
    // Versions 2 (by the editor) and 3 in one hour, 4 and 5 two hours later.
    assert_eq!(save(&ed, 1, 1.0).send().await.unwrap().status(), 200);
    assert_eq!(save(&owner, 2, 2.0).send().await.unwrap().status(), 200);
    s.advance(2 * 3600).await;
    assert_eq!(save(&owner, 3, 3.0).send().await.unwrap().status(), 200);
    assert_eq!(save(&owner, 4, 4.0).send().await.unwrap().status(), 200);
    let r = s
        .as_browser(&owner, Method::PATCH, &format!("{d}/versions/4"))
        .json(&json!({"name": "kept"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // Within 24 hours everything is kept.
    s.advance(3600).await;
    assert_eq!(
        numbers(&versions(&s, &owner, &doc, "").await),
        vec![5, 4, 3, 2, 1]
    );
    // Three days on: one per hour, named, create and latest kept.
    s.advance(3 * 86_400).await;
    let list = versions(&s, &owner, &doc, "").await;
    assert_eq!(numbers(&list), vec![5, 4, 3, 1]);
    // Version 2's author moved into version 3.
    let ids: Vec<&str> = list[2]["authors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["user"]["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains(&ed.id.as_str()) && ids.contains(&owner.id.as_str()),
        "{ids:?}"
    );
    let r = s
        .as_browser(&owner, Method::GET, &format!("{d}/versions/2"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
}

/// 08 "Persistence": the compact test route runs the history trim when its size
/// conditions hold, open sockets included; a client with an older `vv` is then reset,
/// and the trimmed state loads again.
#[tokio::test]
async fn the_history_trim() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    let old_vv = a.replica.version();
    let old_peer = a.peer;
    // Ten labels of 900 KB, each replacing the last: a long history, a small state.
    let mut len = 1;
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..10 {
        // Pseudo-random letters, so the snapshot does not compress them away.
        let insert: String = (0..900_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                char::from(b'a' + (seed % 26) as u8)
            })
            .collect();
        a.replica
            .apply(diagrove_replica::Op::SpliceLabel {
                page: rc::PAGE.into(),
                id: "a".into(),
                at: 0,
                delete: len,
                insert,
            })
            .unwrap();
        len = 900_000;
        a.flush().await;
        a.until(|c| c.pending == 0).await;
    }
    let r = s
        .anon(Method::POST, &format!("/api/test/documents/{doc}/compact"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let st: Value = r.json().await.unwrap();
    assert_eq!(st["trimmed"], true, "{st}");
    assert_eq!(st["sockets"], 1);
    assert!(st["snapshot_bytes"].as_i64().unwrap() < 4 << 20, "{st}");
    // The open socket keeps working.
    move_a(&mut a.replica, 5.0);
    a.flush().await;
    a.until(|c| c.pending == 0).await;
    // An older vv is reset.
    let mut ws = open(&s, &path, Who::Browser(&owner)).await.unwrap();
    hello(&mut ws, Some(&old_vv), Some(old_peer)).await;
    assert_eq!(closed(&mut ws).await, Some(4409));
    // The state loads again after the task stops, and equals the client's.
    drop(a);
    for _ in 0..50 {
        if storage(&s, &doc).await["sockets"] == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let b = Client::join(&s, &path, Who::Browser(&owner)).await;
    let (_, text) = get_doc(&s, &owner, &doc).await;
    assert_eq!(text, diagrove_compat_drawio::export(b.replica.document()));
    assert_eq!(storage(&s, &doc).await["trimmed"], true);
}

/// 08 "Presence": a sender at 100 presence messages a second reaches others at most
/// 10 times a second (one of margin for delivery, as EV-19 C9 allows).
#[tokio::test]
async fn presence_is_coalesced_to_ten_a_second() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let path = format!("/api/documents/{doc}/sync");
    let mut a = Client::join(&s, &path, Who::Browser(&owner)).await;
    let mut b = Client::join(&s, &path, Who::Browser(&ed)).await;
    a.event("join").await;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let reader = tokio::spawn(async move {
        while let Some(m) = b.event_within("presence", Duration::from_secs(1)).await {
            let _ = tx.send((std::time::Instant::now(), m));
        }
    });
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    for i in 0..200 {
        tick.tick().await;
        a.send_json(json!({"type": "presence", "cursor": {"page": "p", "x": i, "y": 0}}))
            .await;
        a.drain().await;
    }
    // Over 20 a second the excess is dropped; a later change still arrives.
    tokio::time::sleep(Duration::from_millis(300)).await;
    a.send_json(json!({"type": "presence", "cursor": {"page": "p", "x": 999, "y": 0}}))
        .await;
    reader.await.unwrap();
    let mut got = Vec::new();
    while let Ok(m) = rx.try_recv() {
        got.push(m);
    }
    assert!(got.len() >= 10, "{}", got.len());
    for (i, (t, _)) in got.iter().enumerate() {
        let within = got[i..]
            .iter()
            .take_while(|(u, _)| u.duration_since(*t) < Duration::from_secs(1))
            .count();
        assert!(within <= 11, "{within} presence messages within one second");
    }
    assert_eq!(got.last().unwrap().1["presence"]["cursor"]["x"], 999);
}

/// 08 "Images (M3-10)", seventh amendment: an image named in live edits joins the set
/// when the edits are sealed, and only if one of the editors since the last version
/// could read it.
#[tokio::test]
async fn live_edits_bring_in_only_images_their_editors_could_read() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let owner = s.user("owner").await;
    let ed = s.user("editor").await;
    let alice = s.user("alice").await;
    let a = s.create_doc(&alice, "A", &base_text()).await;
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&rand_bytes(16));
    let r = s
        .as_browser(&alice, Method::POST, &format!("/api/documents/{a}/images"))
        .body(png)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let hash = r.json::<Value>().await.unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_owned();
    let doc = s.create_doc(&owner, "D", &base_text()).await;
    s.grant(&owner, &doc, &ed.email, "editor").await;
    let path = format!("/api/documents/{doc}/sync");
    let mut c = Client::join(&s, &path, Who::Browser(&ed)).await;
    let style = |c: &mut Client, extra: &str| {
        c.replica
            .apply(diagrove_replica::Op::ReplaceStyle {
                page: rc::PAGE.into(),
                id: "a".into(),
                style: format!("shape=image;image=/api/images/{hash};{extra}"),
            })
            .unwrap();
    };
    style(&mut c, "");
    c.flush().await;
    c.until(|c| c.pending == 0).await;
    // Not in the set before sealing, nor after: the editor could not read it.
    assert!(s
        .state
        .store
        .document_image(&doc, &hash)
        .await
        .unwrap()
        .is_none());
    let (etag, text) = get_doc(&s, &owner, &doc).await;
    assert_eq!(etag, "\"2\"");
    assert!(text.contains(&hash), "the reference stays in the text");
    assert!(s
        .state
        .store
        .document_image(&doc, &hash)
        .await
        .unwrap()
        .is_none());
    // Once the editor may view A, the next sealed edit brings it in.
    s.grant(&alice, &a, &ed.email, "viewer").await;
    style(&mut c, "opacity=50;");
    c.flush().await;
    c.until(|c| c.pending == 0).await;
    assert!(s
        .state
        .store
        .document_image(&doc, &hash)
        .await
        .unwrap()
        .is_none());
    assert_eq!(get_doc(&s, &owner, &doc).await.0, "\"3\"");
    assert!(s
        .state
        .store
        .document_image(&doc, &hash)
        .await
        .unwrap()
        .is_some());
}
