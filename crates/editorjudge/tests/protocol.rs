//! The scripted server's own tests: a client over a real socket checks that the
//! server speaks 08 as the runner relies on, and that each control route scripts
//! what it says.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use diagrove_editorjudge::server::{start, unb64, Config, SESSION};
use diagrove_editorjudge::ws::{self, Message};
use diagrove_geom::Point;
use diagrove_replica::{Op, Replica};
use serde_json::{json, Value};

fn server() -> SocketAddr {
    start(Config { static_dir: None }, "127.0.0.1:0").unwrap().0
}

fn http(addr: SocketAddr, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap();
    let text = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nCookie: diagrove_session={SESSION}\r\n\
         Content-Length: {}\r\n\r\n{text}",
        text.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out[9..12].parse().unwrap();
    let body = out.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn control(addr: SocketAddr, route: &str, body: Value) -> Value {
    http(addr, "POST", &format!("/judge/{route}"), &body).1
}

struct Client {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

fn connect(addr: SocketAddr, protocol: &str, origin: Option<&str>) -> Result<Client, u16> {
    let stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut w = stream.try_clone().unwrap();
    let origin = origin
        .map(|o| format!("Origin: {o}\r\n"))
        .unwrap_or_default();
    write!(
        w,
        "GET /api/documents/d1/sync HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: {protocol}\r\n{origin}\
         Cookie: diagrove_session={SESSION}\r\n\r\n"
    )
    .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut status = String::new();
    reader.read_line(&mut status).unwrap();
    let code: u16 = status[9..12].parse().unwrap();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).unwrap();
        if h.trim().is_empty() {
            break;
        }
        if h.to_ascii_lowercase().starts_with("sec-websocket-accept") {
            assert_eq!(
                h.split(':').nth(1).unwrap().trim(),
                "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
            );
        }
    }
    if code != 101 {
        return Err(code);
    }
    Ok(Client { stream, reader })
}

impl Client {
    fn text(&mut self, v: Value) {
        ws::write_frame(&mut self.stream, ws::TEXT, v.to_string().as_bytes(), true).unwrap();
    }
    fn update(&mut self, seq: u32, bytes: &[u8]) {
        let mut f = vec![0x01];
        f.extend_from_slice(&seq.to_be_bytes());
        f.extend_from_slice(bytes);
        ws::write_frame(&mut self.stream, ws::BINARY, &f, true).unwrap();
    }
    fn next(&mut self) -> Message {
        ws::read_message(&mut self.reader).unwrap()
    }
    fn json(&mut self) -> Value {
        match self.next() {
            Message::Text(t) => serde_json::from_str(&t).unwrap(),
            other => panic!("expected text, got {other:?}"),
        }
    }
    fn binary(&mut self) -> Vec<u8> {
        match self.next() {
            Message::Binary(b) => b,
            other => panic!("expected binary, got {other:?}"),
        }
    }
    fn close_code(&mut self) -> u16 {
        loop {
            match ws::read_message(&mut self.reader) {
                Ok(Message::Close(c)) => return c,
                Ok(_) => {}
                Err(_) => return 1006,
            }
        }
    }
    /// hello with a fresh replica; returns the welcome and a replica holding the sync.
    fn join(&mut self) -> (Value, Replica) {
        self.text(
            json!({"type": "hello", "protocol": 1, "vv": null, "peer": null, "client": "test/1"}),
        );
        let welcome = self.json();
        assert_eq!(welcome["type"], "welcome");
        let peer: u64 = welcome["peer"].as_str().unwrap().parse().unwrap();
        let sync = self.binary();
        assert_eq!(sync[0], 0x02);
        let mut r = Replica::new(peer);
        r.import(&sync[1..]).unwrap();
        (welcome, r)
    }
}

fn origin(addr: SocketAddr) -> String {
    format!("http://{addr}")
}

fn move_a(r: &mut Replica, x: f64) -> Vec<u8> {
    let page = r.page_keys().next().unwrap().to_owned();
    r.apply(Op::Move {
        page,
        id: "a".into(),
        to: Point { x, y: 80.0 },
    })
    .unwrap();
    let mut u = r.take_updates();
    assert_eq!(u.len(), 1);
    u.remove(0)
}

fn log(addr: SocketAddr) -> Vec<Value> {
    http(addr, "GET", "/judge/log", &Value::Null).1["entries"]
        .as_array()
        .unwrap()
        .clone()
}

fn x(addr: SocketAddr) -> f64 {
    http(addr, "GET", "/judge/doc", &Value::Null).1["x"]
        .as_f64()
        .unwrap()
}

#[test]
fn refusals_before_the_upgrade() {
    let addr = server();
    assert_eq!(connect(addr, "other", Some(&origin(addr))).err(), Some(400));
    assert_eq!(connect(addr, "diagrove-sync.1", None).err(), Some(403));
    assert_eq!(
        connect(addr, "diagrove-sync.1", Some("http://evil.example")).err(),
        Some(403)
    );
    control(addr, "mode", json!({"refuse_status": 404}));
    assert_eq!(
        connect(addr, "diagrove-sync.1", Some(&origin(addr))).err(),
        Some(404)
    );
    control(
        addr,
        "mode",
        json!({"refuse_status": null, "meta_status": 404}),
    );
    assert_eq!(
        http(addr, "GET", "/api/documents/d1/meta", &Value::Null).0,
        404
    );
    let upgrades: Vec<Value> = log(addr)
        .into_iter()
        .filter(|e| e["kind"] == "upgrade")
        .collect();
    assert_eq!(upgrades.len(), 4);
    assert!(upgrades[0]["protocols"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p != "diagrove-sync.1"));
}

#[test]
fn welcome_sync_ack_and_broadcast() {
    let addr = server();
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (welcome, mut r) = c.join();
    assert_eq!(welcome["limits"]["grace_seconds"], 10);
    assert_eq!(welcome["readonly"], false);
    // The snapshot holds the fixture.
    let a = r
        .page(r.page_keys().next().unwrap())
        .unwrap()
        .get("a")
        .unwrap()
        .geometry
        .clone()
        .unwrap();
    assert_eq!(a.x, 80.0);
    let u = move_a(&mut r, 90.0);
    c.update(1, &u);
    let ack = c.json();
    assert_eq!(ack, json!({"type": "ack", "seq": 1, "log_seq": 1}));
    assert_eq!(x(addr), 90.0);
    // A duplicate adds nothing: log_seq null.
    c.update(2, &u);
    assert_eq!(c.json(), json!({"type": "ack", "seq": 2, "log_seq": null}));
    // A second client sees the first one's update; the first sees a remote move.
    let mut d = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (_, mut rd) = d.join();
    let u2 = move_a(&mut rd, 120.0);
    d.update(1, &u2);
    assert_eq!(d.json()["type"], "ack");
    let frame = c.binary();
    assert_eq!(frame[0], 0x01);
    assert_eq!(u64::from_be_bytes(frame[1..9].try_into().unwrap()), 2);
    r.import(&frame[9..]).unwrap();
    control(addr, "move", json!({"x": 300, "y": 200}));
    let frame = c.binary();
    r.import(&frame[9..]).unwrap();
    let a = r
        .page(r.page_keys().next().unwrap())
        .unwrap()
        .get("a")
        .unwrap()
        .geometry
        .clone()
        .unwrap();
    assert_eq!((a.x, a.y), (300.0, 200.0));
    let updates: Vec<Value> = log(addr)
        .into_iter()
        .filter(|e| e["kind"] == "update")
        .collect();
    assert!(updates
        .iter()
        .all(|u| u["peer_ok"] == true && u["update"] == true));
    assert_eq!(updates[1]["expected_seq"], 2);
}

#[test]
fn reconnect_with_vv_and_peer_gets_the_missing_updates() {
    let addr = server();
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (welcome, mut r) = c.join();
    let vv = r.version();
    control(addr, "close", json!({"code": 1006}));
    assert_eq!(c.close_code(), 1006);
    control(addr, "move", json!({"x": 10, "y": 10}));
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let b64 = diagrove_editorjudge::server::b64(&vv);
    c.text(
        json!({"type": "hello", "protocol": 1, "vv": b64, "peer": welcome["peer"], "client": "t"}),
    );
    let w = c.json();
    assert_eq!(w["peer"], welcome["peer"]);
    let sync = c.binary();
    r.import(&sync[1..]).unwrap();
    assert_eq!(r.version(), unb64(w["vv"].as_str().unwrap()).unwrap());
    // An unknown peer is closed 4409.
    let mut e = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    e.text(json!({"type": "hello", "protocol": 1, "vv": b64, "peer": "12345", "client": "t"}));
    assert_eq!(e.close_code(), 4409);
}

#[test]
fn frames_before_welcome_and_bad_hello_close() {
    let addr = server();
    control(addr, "mode", json!({"welcome_delay_ms": 500}));
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    c.text(json!({"type": "hello", "protocol": 1, "vv": null, "peer": null, "client": "t"}));
    c.text(json!({"type": "presence", "cursor": {"page": "p", "x": 1, "y": 2}}));
    assert_eq!(c.close_code(), 4400);
    let v = log(addr);
    assert!(v
        .iter()
        .any(|e| e["kind"] == "violation" && e["what"] == "before_welcome"));
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    c.text(json!({"type": "hello", "protocol": 2, "vv": null, "peer": null, "client": "t"}));
    assert_eq!(c.close_code(), 4426);
}

#[test]
fn hold_nack_reject_and_role() {
    let addr = server();
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (_, mut r) = c.join();
    // Held acks arrive on release, in order.
    control(addr, "mode", json!({"hold_acks": true}));
    let u1 = move_a(&mut r, 81.0);
    let u2 = move_a(&mut r, 82.0);
    c.update(1, &u1);
    c.update(2, &u2);
    std::thread::sleep(Duration::from_millis(200));
    control(addr, "release", json!({}));
    assert_eq!(c.json()["seq"], 1);
    assert_eq!(c.json()["seq"], 2);
    // A scripted nack carries the server's vv; resending what it lacks is acked.
    control(addr, "mode", json!({"nack_next": true}));
    let u3 = move_a(&mut r, 83.0);
    c.update(3, &u3);
    let nack = c.json();
    assert_eq!(nack["code"], "gap");
    let since = r
        .updates_since(&unb64(nack["vv"].as_str().unwrap()).unwrap())
        .unwrap();
    c.update(4, &since);
    assert_eq!(c.json()["seq"], 4);
    assert_eq!(x(addr), 83.0);
    // A real gap: an update whose predecessor never arrived.
    let _lost = move_a(&mut r, 84.0);
    let u5 = move_a(&mut r, 85.0);
    c.update(5, &u5);
    assert_eq!(c.json()["type"], "nack");
    // Role lowered: a role message, then an update is rejected forbidden and closed 4409.
    control(addr, "role", json!({"role": "viewer"}));
    let role = c.json();
    assert_eq!(
        role,
        json!({"type": "role", "role": "viewer", "readonly": true, "readonly_reason": "role"})
    );
    let u6 = r
        .updates_since(&unb64(nack["vv"].as_str().unwrap()).unwrap())
        .unwrap();
    c.update(6, &u6);
    assert_eq!(c.json()["code"], "forbidden");
    assert_eq!(c.close_code(), 4409);
    assert_eq!(x(addr), 83.0);
}

#[test]
fn scripted_reject_is_late_and_nothing_lands() {
    let addr = server();
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (welcome, mut r) = c.join();
    control(addr, "mode", json!({"reject_next": 300}));
    let u1 = move_a(&mut r, 99.0);
    c.update(1, &u1);
    let u2 = move_a(&mut r, 100.0);
    c.update(2, &u2);
    let reject = c.json();
    assert_eq!(
        (reject["type"].as_str(), reject["seq"].as_u64()),
        (Some("reject"), Some(1))
    );
    assert_eq!(c.close_code(), 4409);
    assert_eq!(x(addr), 80.0);
    let doc = http(addr, "GET", "/judge/doc", &Value::Null).1;
    assert!(doc["retired"]
        .as_array()
        .unwrap()
        .contains(&welcome["peer"]));
    let v = log(addr);
    assert!(v
        .iter()
        .any(|e| e["kind"] == "update" && e["result"] == "ignored_after_reject"));
}

#[test]
fn drop_after_hello_and_close_codes() {
    let addr = server();
    control(addr, "mode", json!({"drop_after_hello": 1}));
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    c.text(json!({"type": "hello", "protocol": 1, "vv": null, "peer": null, "client": "t"}));
    assert_eq!(c.close_code(), 1006);
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    c.join();
    control(addr, "close", json!({"code": 4404}));
    assert_eq!(c.close_code(), 4404);
}

#[test]
fn history_routes_and_restore_reach_the_socket() {
    let addr = server();
    let mut c = connect(addr, "diagrove-sync.1", Some(&origin(addr))).unwrap();
    let (_, mut r) = c.join();
    let u = move_a(&mut r, 150.0);
    c.update(1, &u);
    c.json();
    let (status, list) = http(addr, "GET", "/api/documents/d1/versions", &Value::Null);
    assert_eq!(status, 200);
    assert_eq!(list[0]["kind"], "auto");
    let (status, v) = http(
        addr,
        "POST",
        "/api/documents/d1/versions/1/restore",
        &Value::Null,
    );
    assert_eq!((status, v["version"].as_u64()), (201, Some(3)));
    let frame = c.binary();
    r.import(&frame[9..]).unwrap();
    assert_eq!(x(addr), 80.0);
}

#[test]
fn reference_page_and_replica_routes() {
    let addr = server();
    let mut s = TcpStream::connect(addr).unwrap();
    write!(s, "GET /?doc=d1 HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut page = String::new();
    s.read_to_string(&mut page).unwrap();
    assert!(page.contains("reference.js"));
    let id = control(addr, "../ref/new", json!({}));
    assert!(id.get("error").is_some());
    let (_, created) = http(addr, "POST", "/ref/new", &json!({"peer": "77"}));
    assert_eq!(created["id"], 1);
}

#[test]
fn a_plain_get_on_the_sync_route_is_a_probe_not_an_upgrade() {
    let addr = server();
    let (status, body) = http(addr, "GET", "/api/documents/d1/sync", &Value::Null);
    assert_eq!((status, body["error"].as_str()), (400, Some("invalid")));
    let v = log(addr);
    assert!(v
        .iter()
        .any(|e| e["kind"] == "probe" && e["method"] == "GET"));
    assert!(!v
        .iter()
        .any(|e| e["kind"] == "upgrade" || e["kind"] == "refused"));
}
