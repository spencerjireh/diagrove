//! The scripted server: the HTTP routes the editor needs and the sync socket of
//! 08 ("Sync protocol contract", "Presence", "Version history"), for one
//! document, with control routes under `/judge/` that the browser runner uses to
//! script each case and read what the editor sent.
//!
//! It is honest by default (acks every valid update, welcomes every hello) and
//! scripted by the mode set through `/judge/mode`: hold acks, delay the welcome,
//! drop or refuse connections, nack or reject the next update, change the role.
//! Every request, upgrade, frame and answer is logged with a time in
//! milliseconds; the runner judges the editor from that log and from the page.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufReader};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use diagrove_geom::Point;
use diagrove_replica::{Op, Replica};
use loro::{EncodedBlobMode, LoroDoc, VersionVector};
use serde_json::{json, Value};

use crate::http::{content_type, read_request, Request, Response};
use crate::reference;
use crate::ws::{self, Message};

/// The one document the server holds.
pub const DOC: &str = "d1";
/// The session cookie value the runner sets in the browser.
pub const SESSION: &str = "judge-session";
pub const SUBPROTOCOL: &str = "diagrove-sync.1";
/// The element the cases move.
pub const ELEMENT: &str = "a";

/// The document every case starts from: element `a` at (80, 80).
pub const FIXTURE: &str = concat!(
    r#"<mxfile><diagram id="p1" name="Page-1"><mxGraphModel><root><mxCell id="0"/>"#,
    r#"<mxCell id="1" parent="0"/><mxCell id="a" value="Plan" style="rounded=1;whiteSpace=wrap;" "#,
    r#"vertex="1" parent="1"><mxGeometry x="80" y="80" width="160" height="80" as="geometry"/></mxCell>"#,
    r#"<mxCell id="b" value="Next" style="ellipse;" vertex="1" parent="1"><mxGeometry x="320" y="80" "#,
    r#"width="120" height="80" as="geometry"/></mxCell><mxCell id="e" style="endArrow=classic;" edge="1" "#,
    r#"parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell></root>"#,
    r#"</mxGraphModel></diagram></mxfile>"#
);

const COLOURS: [&str; 12] = [
    "#d1495b", "#edae49", "#00798c", "#30638e", "#6a4c93", "#2a9d8f", "#e76f51", "#8ab17d",
    "#b5838d", "#3d5a80", "#9b5de5", "#f15bb5",
];

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

pub fn random_peer() -> u64 {
    loop {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).expect("random bytes");
        let p = u64::from_be_bytes(b) >> 12; // keep it well inside JSON's safe range too
        if p != 0 {
            return p;
        }
    }
}

pub struct Config {
    /// The built editor; `None` serves the reference page instead.
    pub static_dir: Option<PathBuf>,
}

/// What the script asks of the server for the case at hand.
#[derive(Clone, Debug)]
struct Mode {
    hold_acks: bool,
    welcome_delay_ms: u64,
    /// Upgrades to accept and then drop (no close frame) once their hello arrives.
    drop_after_hello: u32,
    /// Answer upgrades with this HTTP status instead of upgrading.
    refuse_status: Option<u16>,
    /// Answer `GET .../meta` with this status.
    meta_status: Option<u16>,
    nack_next: bool,
    /// Reject the next update after this many milliseconds.
    reject_next: Option<u64>,
    role: String,
    readonly: bool,
    readonly_reason: Option<String>,
    answer_pings: bool,
    /// `welcome.schema`; above 1 the editor must stop and ask for a reload (08).
    schema: u64,
}

impl Default for Mode {
    fn default() -> Self {
        Self {
            hold_acks: false,
            welcome_delay_ms: 0,
            drop_after_hello: 0,
            refuse_status: None,
            meta_status: None,
            nack_next: false,
            reject_next: None,
            role: "owner".into(),
            readonly: false,
            readonly_reason: None,
            answer_pings: true,
            schema: 1,
        }
    }
}

struct Sock {
    id: u64,
    out: Arc<Mutex<TcpStream>>,
    hello: bool,
    welcomed: bool,
    peer: Option<u64>,
    next_seq: u32,
    /// After a reject: no further frame is processed.
    rejecting: bool,
    open: bool,
}

struct Version {
    n: u64,
    kind: &'static str,
    text: String,
    restored_from: Option<u64>,
    log_seq: u64,
}

struct State {
    replica: Replica,
    page: String,
    log_seq: u64,
    versions: Vec<Version>,
    /// Issued peers and whether each is retired.
    peers: HashMap<u64, bool>,
    socks: Vec<Sock>,
    mode: Mode,
    held: Vec<(u64, Value)>,
    log: Vec<Value>,
    refs: HashMap<u64, Replica>,
}

pub struct Server {
    start: Instant,
    config: Config,
    state: Mutex<State>,
    next_id: Mutex<u64>,
}

fn fresh_state() -> State {
    let doc = diagrove_compat_drawio::import_str(FIXTURE)
        .expect("fixture imports")
        .document;
    let server_peer = random_peer();
    let replica = Replica::from_document(&doc, server_peer).expect("fixture replica");
    let page = replica.page_keys().next().expect("a page").to_owned();
    let mut peers = HashMap::new();
    peers.insert(server_peer, false);
    State {
        replica,
        page,
        log_seq: 0,
        versions: vec![Version {
            n: 1,
            kind: "create",
            text: FIXTURE.to_owned(),
            restored_from: None,
            log_seq: 0,
        }],
        peers,
        socks: Vec::new(),
        mode: Mode::default(),
        held: Vec::new(),
        log: Vec::new(),
        refs: HashMap::new(),
    }
}

/// Starts the server on `addr` (port 0 for any) and serves in the background.
pub fn start(config: Config, addr: &str) -> io::Result<(SocketAddr, Arc<Server>)> {
    let listener = TcpListener::bind(addr)?;
    let local = listener.local_addr()?;
    let server = Arc::new(Server {
        start: Instant::now(),
        config,
        state: Mutex::new(fresh_state()),
        next_id: Mutex::new(0),
    });
    let s = server.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let s = s.clone();
            thread::spawn(move || {
                let _ = s.connection(stream);
            });
        }
    });
    Ok((local, server))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn send(out: &Arc<Mutex<TcpStream>>, opcode: u8, payload: &[u8]) {
    let _ = ws::write_frame(&mut lock(out), opcode, payload, false);
}

fn send_json(out: &Arc<Mutex<TcpStream>>, value: &Value) {
    send(out, ws::TEXT, value.to_string().as_bytes());
}

fn close_name(code: u16) -> &'static str {
    match code {
        1000 => "normal",
        1001 => "going_away",
        4400 => "invalid",
        4401 => "unauthenticated",
        4403 => "disabled",
        4404 => "not_found",
        4408 => "timeout",
        4409 => "reset",
        4413 => "too_large",
        4426 => "protocol",
        4429 => "rate_limited",
        4503 => "busy",
        _ => "",
    }
}

impl State {
    fn x(&self) -> Option<f64> {
        let page = self.replica.page(&self.page)?;
        page.get(ELEMENT)?.geometry.as_ref().map(|g| g.x)
    }

    fn vv(&self) -> VersionVector {
        VersionVector::decode(&self.replica.version()).unwrap_or_default()
    }

    fn sock(&mut self, id: u64) -> Option<&mut Sock> {
        self.socks.iter_mut().find(|s| s.id == id)
    }

    /// Writes as the server (a remote participant's edit, a restore), logs and
    /// broadcasts it to every welcomed socket.
    fn server_write(&mut self, op: Op) -> Result<(), String> {
        self.replica.apply(op).map_err(|e| e.to_string())?;
        for update in self.replica.take_updates() {
            self.log_seq += 1;
            let mut frame = vec![0x01];
            frame.extend_from_slice(&self.log_seq.to_be_bytes());
            frame.extend_from_slice(&update);
            for s in self.socks.iter().filter(|s| s.open && s.welcomed) {
                send(&s.out, ws::BINARY, &frame);
            }
        }
        Ok(())
    }

    fn version(&self) -> u64 {
        self.versions.last().map(|v| v.n).unwrap_or(1)
    }

    /// Seals live edits into an `auto` version, as content reads do (08).
    fn seal(&mut self) {
        let last = self.versions.last().map(|v| v.log_seq).unwrap_or(0);
        if self.log_seq > last {
            let text = diagrove_compat_drawio::export(self.replica.document());
            let n = self.version() + 1;
            self.versions.push(Version {
                n,
                kind: "auto",
                text,
                restored_from: None,
                log_seq: self.log_seq,
            });
        }
    }

    fn meta(&self) -> Value {
        json!({"id": DOC, "title": "Judge document", "owner": {"id": "u1", "name": "Judge One"},
               "role": self.mode.role, "version": self.version(),
               "updated_at": "2026-12-21T10:00:00Z", "size": FIXTURE.len()})
    }
}

impl Server {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn log(&self, state: &mut State, kind: &str, mut entry: Value) {
        if let Value::Object(map) = &mut entry {
            map.insert("t".into(), json!(self.now()));
            map.insert("kind".into(), json!(kind));
        }
        state.log.push(entry);
    }

    fn connection(self: Arc<Self>, stream: TcpStream) -> io::Result<()> {
        let mut out = stream.try_clone()?;
        let mut reader = BufReader::new(stream);
        let Some(request) = read_request(&mut reader)? else {
            return Ok(());
        };
        let path = request.path().to_owned();
        let upgrade = request
            .header("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if path.ends_with("/sync") && path.starts_with("/api/") {
            return self.upgrade(request, reader, out, upgrade);
        }
        let response = if let Some(rest) = path.strip_prefix("/judge/") {
            self.control(rest, &request)
        } else if let Some(rest) = path.strip_prefix("/ref/") {
            let mut state = lock(&self.state);
            let page = state.page.clone();
            reference::route(&mut state.refs, &page, rest, &request)
        } else if path.starts_with("/api/") || path.starts_with("/auth/") {
            self.api(&request)
        } else {
            self.static_file(&path)
        };
        response.write(&mut out)
    }

    fn static_file(&self, path: &str) -> Response {
        let Some(dir) = &self.config.static_dir else {
            return match path {
                "/reference.js" => Response::new(200, "text/javascript", reference::SCRIPT),
                _ => Response::new(200, "text/html; charset=utf-8", reference::PAGE),
            };
        };
        if path.split('/').any(|p| p == "..") {
            return Response::error(404, "not_found");
        }
        let rel = path.trim_start_matches('/');
        let file = dir.join(rel);
        let file = if rel.is_empty() || !Path::new(rel).extension().is_some() || file.is_dir() {
            dir.join("index.html")
        } else {
            file
        };
        match std::fs::read(&file) {
            Ok(bytes) => Response::new(200, content_type(&file.to_string_lossy()), bytes),
            Err(_) => Response::error(404, "not_found"),
        }
    }

    // ---- the HTTP routes the editor needs ----------------------------------------

    fn api(&self, request: &Request) -> Response {
        let mut state = lock(&self.state);
        let method = request.method.as_str();
        let path = request.path().to_owned();
        self.log(
            &mut state,
            "http",
            json!({"method": method, "path": path, "if_match": request.header("if-match")}),
        );
        let signed_in = request.cookie("diagrove_session").as_deref() == Some(SESSION);
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        match (method, parts.as_slice()) {
            ("GET", ["auth", "providers"]) => {
                return Response::json(200, &json!([{"id": "judge", "name": "Judge"}]))
            }
            ("GET", ["auth", "judge", "start"]) => {
                let back = request.param("return_to").unwrap_or_else(|| "/".into());
                let back = if back.starts_with("%2F") || back.starts_with('/') {
                    back.replace("%2F", "/")
                        .replace("%3F", "?")
                        .replace("%3D", "=")
                } else {
                    "/".into()
                };
                return Response::empty(302).with("Location", &back).with(
                    "Set-Cookie",
                    &format!("diagrove_session={SESSION}; HttpOnly; SameSite=Lax; Path=/"),
                );
            }
            _ => {}
        }
        if !signed_in {
            return Response::error(401, "unauthenticated");
        }
        match (method, parts.as_slice()) {
            ("GET", ["api", "me"]) => Response::json(
                200,
                &json!({"id": "u1", "email": "judge@example.com", "name": "Judge One",
                        "avatar_url": null, "admin": false, "csrf": "judge-csrf",
                        "identities": [{"provider": "judge", "email": "judge@example.com"}],
                        "usage": {"documents": 1, "bytes": FIXTURE.len()},
                        "quota": {"documents": 200, "bytes": 500_000_000}}),
            ),
            ("POST", ["auth", "logout"]) => Response::empty(204),
            ("GET", ["api", "documents"]) => {
                let owned = request.param("scope").as_deref() != Some("shared");
                let list = if owned {
                    json!([state.meta()])
                } else {
                    json!([])
                };
                Response::json(200, &list)
            }
            ("GET", ["api", "documents", DOC]) => {
                state.seal();
                let text = diagrove_compat_drawio::export(state.replica.document());
                Response::new(200, "application/xml", text)
                    .with("ETag", &format!("\"{}\"", state.version()))
                    .with("X-Diagrove-Role", &state.mode.role.clone())
                    .with("X-Diagrove-Title", "Judge document")
            }
            ("GET", ["api", "documents", DOC, "meta"]) => {
                if let Some(status) = state.mode.meta_status {
                    let code = match status {
                        401 => "unauthenticated",
                        403 => "forbidden",
                        _ => "not_found",
                    };
                    return Response::error(status, code);
                }
                state.seal();
                Response::json(200, &state.meta())
            }
            ("PUT", ["api", "documents", DOC]) => {
                state.seal();
                let n = state.version() + 1;
                let ls = state.log_seq;
                state.versions.push(Version {
                    n,
                    kind: "save",
                    text: String::from_utf8_lossy(&request.body).into_owned(),
                    restored_from: None,
                    log_seq: ls,
                });
                Response::json(200, &json!({"version": n}))
            }
            ("GET", ["api", "documents", DOC, "versions"]) => {
                state.seal();
                let list: Vec<Value> = state
                    .versions
                    .iter()
                    .rev()
                    .map(|v| version_json(v, v.text.len()))
                    .collect();
                Response::json(200, &json!(list))
            }
            ("GET", ["api", "documents", DOC, "versions", n]) => {
                match state.versions.iter().find(|v| v.n.to_string() == *n) {
                    Some(v) => Response::new(200, "application/xml", v.text.clone())
                        .with("ETag", &format!("\"{}\"", v.n)),
                    None => Response::error(404, "not_found"),
                }
            }
            ("POST", ["api", "documents", DOC, "versions", n, "restore"]) => {
                match n.parse::<u64>() {
                    Ok(n) if state.versions.iter().any(|v| v.n == n) => {
                        match self.restore(&mut state, n) {
                            Ok(v) => Response::json(201, &json!({"version": v})),
                            Err(e) => Response::error(400, &e),
                        }
                    }
                    _ => Response::error(404, "not_found"),
                }
            }
            ("GET" | "PATCH" | "PUT" | "DELETE" | "POST", ["api", "documents", ..]) => {
                Response::error(404, "not_found")
            }
            _ => Response::error(404, "not_found"),
        }
    }

    /// Restores version `n` by writing its position of the element back, as the
    /// difference a real restore writes (08 "Restore"), and seals a `restore`.
    fn restore(&self, state: &mut State, n: u64) -> Result<u64, String> {
        let text = state
            .versions
            .iter()
            .find(|v| v.n == n)
            .map(|v| v.text.clone())
            .ok_or("no such version")?;
        let doc = diagrove_compat_drawio::import_str(&text)
            .map_err(|e| e.to_string())?
            .document;
        let g = doc
            .pages
            .first()
            .and_then(|p| p.get(ELEMENT))
            .and_then(|e| e.geometry.clone())
            .ok_or("no element")?;
        state.seal();
        let page = state.page.clone();
        state.server_write(Op::Move {
            page,
            id: ELEMENT.into(),
            to: Point { x: g.x, y: g.y },
        })?;
        let v = state.version() + 1;
        let ls = state.log_seq;
        state.versions.push(Version {
            n: v,
            kind: "restore",
            text: diagrove_compat_drawio::export(state.replica.document()),
            restored_from: Some(n),
            log_seq: ls,
        });
        self.log(state, "restore", json!({"from": n, "version": v}));
        Ok(v)
    }

    // ---- control routes for the runner -------------------------------------------

    fn control(&self, route: &str, request: &Request) -> Response {
        let body = request.json();
        let mut state = lock(&self.state);
        match route {
            "reset" => {
                for s in &state.socks {
                    let _ = lock(&s.out).shutdown(Shutdown::Both);
                }
                let log = std::mem::take(&mut state.log);
                *state = fresh_state();
                // Keep the log's length so `after` indexes stay valid across cases.
                state.log = log;
                self.log(&mut state, "reset", json!({}));
                Response::json(200, &json!({"log": state.log.len()}))
            }
            "log" => {
                let after = request
                    .param("after")
                    .and_then(|a| a.parse::<usize>().ok())
                    .unwrap_or(0);
                let entries: Vec<Value> = state.log.iter().skip(after).cloned().collect();
                Response::json(
                    200,
                    &json!({"now": self.now(), "next": state.log.len(), "entries": entries}),
                )
            }
            "doc" => Response::json(
                200,
                &json!({"x": state.x(), "log_seq": state.log_seq, "version": state.version(),
                        "open": state.socks.iter().filter(|s| s.open).count(),
                        "retired": state.peers.iter().filter(|(_, r)| **r).map(|(p, _)| p.to_string()).collect::<Vec<_>>()}),
            ),
            "mode" => {
                let m = &mut state.mode;
                if let Some(v) = body.get("hold_acks").and_then(Value::as_bool) {
                    m.hold_acks = v;
                }
                if let Some(v) = body.get("welcome_delay_ms").and_then(Value::as_u64) {
                    m.welcome_delay_ms = v;
                }
                if let Some(v) = body.get("drop_after_hello").and_then(Value::as_u64) {
                    m.drop_after_hello = v as u32;
                }
                if let Some(v) = body.get("refuse_status") {
                    m.refuse_status = v.as_u64().map(|s| s as u16);
                }
                if let Some(v) = body.get("meta_status") {
                    m.meta_status = v.as_u64().map(|s| s as u16);
                }
                if let Some(v) = body.get("nack_next").and_then(Value::as_bool) {
                    m.nack_next = v;
                }
                if let Some(v) = body.get("reject_next") {
                    m.reject_next = v.as_u64();
                }
                if let Some(v) = body.get("answer_pings").and_then(Value::as_bool) {
                    m.answer_pings = v;
                }
                if let Some(v) = body.get("schema").and_then(Value::as_u64) {
                    m.schema = v;
                }
                Response::json(200, &json!({}))
            }
            "release" => {
                let held = std::mem::take(&mut state.held);
                state.mode.hold_acks = false;
                for (id, ack) in held {
                    if let Some(s) = state.sock(id) {
                        send_json(&s.out, &ack);
                    }
                }
                self.log(&mut state, "released", json!({}));
                Response::json(200, &json!({}))
            }
            "move" => {
                let x = body.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                let y = body.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                let page = state.page.clone();
                let r = state.server_write(Op::Move {
                    page,
                    id: ELEMENT.into(),
                    to: Point { x, y },
                });
                self.log(&mut state, "remote_move", json!({"x": x, "y": y}));
                match r {
                    Ok(()) => Response::json(200, &json!({"log_seq": state.log_seq})),
                    Err(e) => Response::error(400, &e),
                }
            }
            "restore" => {
                let n = body.get("version").and_then(Value::as_u64).unwrap_or(1);
                match self.restore(&mut state, n) {
                    Ok(v) => Response::json(200, &json!({"version": v})),
                    Err(e) => Response::error(400, &e),
                }
            }
            "role" => {
                let role = body
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("editor")
                    .to_owned();
                let readonly = role != "owner" && role != "editor";
                let reason = readonly.then(|| "role".to_owned());
                state.mode.role = role.clone();
                state.mode.readonly = readonly;
                state.mode.readonly_reason = reason.clone();
                let msg = json!({"type": "role", "role": role, "readonly": readonly,
                                 "readonly_reason": reason});
                for s in state.socks.iter().filter(|s| s.open && s.welcomed) {
                    send_json(&s.out, &msg);
                }
                self.log(&mut state, "role_sent", json!({"role": role}));
                Response::json(200, &json!({}))
            }
            "send" => {
                let frame = body.get("frame").cloned().unwrap_or(Value::Null);
                for s in state.socks.iter().filter(|s| s.open && s.welcomed) {
                    send_json(&s.out, &frame);
                }
                Response::json(200, &json!({}))
            }
            "close" => {
                let code = body.get("code").and_then(Value::as_u64).unwrap_or(1001) as u16;
                let ids: Vec<u64> = state
                    .socks
                    .iter()
                    .filter(|s| s.open)
                    .map(|s| s.id)
                    .collect();
                for id in ids {
                    self.close(&mut state, id, code);
                }
                Response::json(200, &json!({}))
            }
            _ => Response::error(404, "not_found"),
        }
    }

    /// Closes a socket with `code`; 1006 drops the connection with no close frame.
    fn close(&self, state: &mut State, id: u64, code: u16) {
        let Some(s) = state.sock(id) else { return };
        if !s.open {
            return;
        }
        s.open = false;
        let out = s.out.clone();
        if code != 1006 {
            send(&out, ws::CLOSE, &ws::close_payload(code, close_name(code)));
        }
        self.log(state, "server_close", json!({"sock": id, "code": code}));
        let delay = if code == 1006 { 0 } else { 500 };
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(delay));
            let _ = lock(&out).shutdown(Shutdown::Both);
        });
    }

    // ---- the sync socket ----------------------------------------------------------

    fn upgrade(
        self: Arc<Self>,
        request: Request,
        mut reader: BufReader<TcpStream>,
        mut out: TcpStream,
        is_upgrade: bool,
    ) -> io::Result<()> {
        let protocols: Vec<String> = request
            .header("sec-websocket-protocol")
            .unwrap_or("")
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        let origin = request.header("origin").map(str::to_owned);
        let host = request.header("host").unwrap_or("").to_owned();
        let expected_origin = format!("http://{host}");
        let signed_in = request.cookie("diagrove_session").as_deref() == Some(SESSION);
        let path = request.path().to_owned();
        if !is_upgrade {
            // A plain request to the sync route (a client checking whether the server
            // has sync): not an upgrade attempt, answered 400 `invalid` as 08 says.
            let mut state = lock(&self.state);
            self.log(
                &mut state,
                "probe",
                json!({"method": request.method, "path": path}),
            );
            drop(state);
            return Response::error(400, "invalid").write(&mut out);
        }
        let refusal = {
            let mut state = lock(&self.state);
            self.log(
                &mut state,
                "upgrade",
                json!({"path": path, "origin": origin, "expected_origin": expected_origin,
                       "protocols": protocols, "websocket": is_upgrade, "signed_in": signed_in}),
            );
            // The order of 08 "Route and authentication".
            if !is_upgrade || !protocols.iter().any(|p| p == SUBPROTOCOL) {
                Some((400, "invalid"))
            } else if !signed_in {
                Some((401, "unauthenticated"))
            } else if origin.as_deref() != Some(expected_origin.as_str()) {
                Some((403, "csrf"))
            } else if path != format!("/api/documents/{DOC}/sync") {
                Some((404, "not_found"))
            } else {
                state.mode.refuse_status.map(|s| {
                    (
                        s,
                        match s {
                            401 => "unauthenticated",
                            403 => "disabled",
                            404 => "not_found",
                            429 => "rate_limited",
                            _ => "busy",
                        },
                    )
                })
            }
        };
        if let Some((status, code)) = refusal {
            let mut state = lock(&self.state);
            self.log(
                &mut state,
                "refused",
                json!({"status": status, "code": code}),
            );
            drop(state);
            let mut r = Response::error(status, code);
            if status == 429 || status == 503 {
                r = r.with("Retry-After", "5");
            }
            return r.write(&mut out);
        }
        let key = request.header("sec-websocket-key").unwrap_or("").to_owned();
        let head = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {}\r\nSec-WebSocket-Protocol: {SUBPROTOCOL}\r\n\r\n",
            ws::accept_key(&key)
        );
        io::Write::write_all(&mut out, head.as_bytes())?;
        let id = {
            let mut n = lock(&self.next_id);
            *n += 1;
            *n
        };
        let out = Arc::new(Mutex::new(out));
        {
            let mut state = lock(&self.state);
            state.socks.push(Sock {
                id,
                out: out.clone(),
                hello: false,
                welcomed: false,
                peer: None,
                next_seq: 1,
                rejecting: false,
                open: true,
            });
            self.log(&mut state, "open", json!({"sock": id}));
        }
        loop {
            let message = ws::read_message(&mut reader);
            let mut state = lock(&self.state);
            let open = state.sock(id).is_some_and(|s| s.open);
            match message {
                Err(_) => {
                    if let Some(s) = state.sock(id) {
                        s.open = false;
                    }
                    self.log(
                        &mut state,
                        "dropped",
                        json!({"sock": id, "by_server": !open}),
                    );
                    break;
                }
                Ok(Message::Close(code)) => {
                    if let Some(s) = state.sock(id) {
                        s.open = false;
                    }
                    self.log(
                        &mut state,
                        "client_close",
                        json!({"sock": id, "code": code}),
                    );
                    if open {
                        send(&out, ws::CLOSE, &code.to_be_bytes());
                    }
                    let _ = lock(&out).shutdown(Shutdown::Both);
                    break;
                }
                Ok(_) if !open => {}
                Ok(Message::Ping(p)) => send(&out, ws::PONG, &p),
                Ok(Message::Pong) => {}
                Ok(Message::TooLarge(n)) => {
                    self.log(&mut state, "too_large", json!({"sock": id, "bytes": n}));
                    self.close(&mut state, id, 4413);
                }
                Ok(Message::Text(text)) => self.text(&mut state, id, &text),
                Ok(Message::Binary(bytes)) => self.binary(&mut state, id, &bytes),
            }
        }
        Ok(())
    }

    fn violation(&self, state: &mut State, id: u64, what: &str, detail: Value) {
        self.log(
            state,
            "violation",
            json!({"sock": id, "what": what, "detail": detail}),
        );
        self.close(state, id, 4400);
    }

    fn text(self: &Arc<Self>, state: &mut State, id: u64, text: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(text) else {
            return self.violation(state, id, "invalid_json", json!(text));
        };
        let kind = msg.get("type").and_then(Value::as_str).unwrap_or("");
        let (hello_seen, welcomed) = state
            .sock(id)
            .map(|s| (s.hello, s.welcomed))
            .unwrap_or_default();
        if kind != "hello" && !welcomed {
            return self.violation(state, id, "before_welcome", msg);
        }
        match kind {
            "hello" if !hello_seen => self.hello(state, id, msg),
            "presence" => {
                let ok = presence_ok(&msg);
                self.log(
                    state,
                    "presence",
                    json!({"sock": id, "ok": ok, "message": msg}),
                );
                if !ok {
                    self.close(state, id, 4400);
                }
            }
            "ping" => {
                self.log(state, "ping", json!({"sock": id}));
                if state.mode.answer_pings {
                    if let Some(s) = state.sock(id) {
                        let pong = json!({"type": "pong", "id": msg.get("id")});
                        send_json(&s.out, &pong);
                    }
                }
            }
            _ => self.violation(state, id, "unexpected", msg),
        }
    }

    fn hello(self: &Arc<Self>, state: &mut State, id: u64, msg: Value) {
        let vv = msg.get("vv").cloned().unwrap_or(Value::Null);
        let peer = msg.get("peer").cloned().unwrap_or(Value::Null);
        let protocol = msg.get("protocol").and_then(Value::as_u64);
        let client = msg.get("client").and_then(Value::as_str).unwrap_or("");
        let vv_bytes = vv.as_str().and_then(unb64);
        let vv_ok = vv.is_null()
            || vv_bytes
                .as_deref()
                .is_some_and(|b| VersionVector::decode(b).is_ok());
        let peer_num = peer.as_str().and_then(|p| p.parse::<u64>().ok());
        let peer_ok = peer.is_null() || peer_num.is_some();
        let known = peer_num.and_then(|p| state.peers.get(&p).copied());
        self.log(
            state,
            "hello",
            json!({"sock": id, "message": msg, "vv_ok": vv_ok, "peer_ok": peer_ok,
                   "peer_known": known.is_some(), "peer_retired": known == Some(true)}),
        );
        if let Some(s) = state.sock(id) {
            s.hello = true;
        }
        if protocol != Some(1) {
            return self.close(state, id, 4426);
        }
        if !vv_ok || !peer_ok || vv.is_null() != peer.is_null() || client.chars().count() > 100 {
            return self.close(state, id, 4400);
        }
        if state.mode.drop_after_hello > 0 {
            state.mode.drop_after_hello -= 1;
            return self.close(state, id, 1006);
        }
        if peer_num.is_some() && known != Some(false) {
            return self.close(state, id, 4409);
        }
        let delay = state.mode.welcome_delay_ms;
        let server = self.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(delay));
            let mut state = lock(&server.state);
            server.welcome(&mut state, id, peer_num, vv_bytes);
        });
    }

    fn welcome(&self, state: &mut State, id: u64, peer: Option<u64>, vv: Option<Vec<u8>>) {
        if !state.sock(id).is_some_and(|s| s.open) {
            return;
        }
        let peer = peer.unwrap_or_else(|| {
            let p = random_peer();
            state.peers.insert(p, false);
            p
        });
        let sync = match &vv {
            None => state.replica.snapshot(),
            Some(v) => match state.replica.updates_since(v) {
                Ok(bytes) => bytes,
                Err(_) => return self.close(state, id, 4400),
            },
        };
        let colour = COLOURS[0];
        let me = json!({"session": format!("s{id}"), "kind": "person",
                        "user": {"id": "u1", "name": "Judge One"}, "token": null,
                        "colour": colour, "role": state.mode.role, "presence": null});
        let welcome = json!({
            "type": "welcome", "protocol": 1, "crdt": "loro-1", "schema": state.mode.schema,
            "session": format!("s{id}"), "peer": peer.to_string(),
            "role": state.mode.role, "readonly": state.mode.readonly,
            "readonly_reason": state.mode.readonly_reason,
            "version": state.version(), "log_seq": state.log_seq,
            "vv": b64(&state.replica.version()), "me": me, "participants": [],
            "limits": {"update_bytes": 4_194_304, "text_bytes": 65_536, "updates_per_second": 30,
                       "presence_per_second": 20, "elements": 50_000, "grace_seconds": 10}
        });
        let Some(s) = state.sock(id) else { return };
        s.peer = Some(peer);
        s.welcomed = true;
        let out = s.out.clone();
        send_json(&out, &welcome);
        let mut frame = vec![0x02];
        frame.extend_from_slice(&sync);
        send(&out, ws::BINARY, &frame);
        self.log(
            state,
            "welcome",
            json!({"sock": id, "peer": peer.to_string(), "snapshot": vv.is_none()}),
        );
    }

    fn reject(&self, state: &mut State, id: u64, seq: u32, code: &str, message: &str) {
        let Some(s) = state.sock(id) else { return };
        s.rejecting = true;
        let peer = s.peer;
        send_json(
            &s.out,
            &json!({"type": "reject", "seq": seq, "code": code, "message": message}),
        );
        if let Some(p) = peer {
            state.peers.insert(p, true);
        }
        self.log(
            state,
            "rejected",
            json!({"sock": id, "seq": seq, "code": code}),
        );
        self.close(state, id, 4409);
    }

    fn binary(self: &Arc<Self>, state: &mut State, id: u64, frame: &[u8]) {
        let Some(s) = state.sock(id) else { return };
        let (welcomed, rejecting, peer, expected) = (s.welcomed, s.rejecting, s.peer, s.next_seq);
        if !welcomed {
            return self.violation(state, id, "before_welcome", json!({"binary": frame.len()}));
        }
        if frame.len() < 5 || frame[0] != 0x01 {
            return self.violation(state, id, "bad_binary", json!({"len": frame.len()}));
        }
        let seq = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]);
        let bytes = &frame[5..];
        if let Some(s) = state.sock(id) {
            s.next_seq = seq.wrapping_add(1);
        }
        let meta = LoroDoc::decode_import_blob_meta(bytes, true).ok();
        let is_update = meta
            .as_ref()
            .is_some_and(|m| matches!(m.mode, EncodedBlobMode::Updates));
        let authors: HashSet<u64> = meta
            .as_ref()
            .map(|m| {
                m.partial_end_vv
                    .iter()
                    .filter(|(p, end)| m.partial_start_vv.get(*p).copied().unwrap_or(0) < **end)
                    .map(|(p, _)| *p)
                    .collect()
            })
            .unwrap_or_default();
        let peer_ok = peer.is_some_and(|p| authors.iter().all(|a| *a == p)) && !authors.is_empty();
        let mut entry = json!({"sock": id, "seq": seq, "expected_seq": expected,
                               "bytes": bytes.len(), "update": is_update, "peer_ok": peer_ok,
                               "authors": authors.iter().map(u64::to_string).collect::<Vec<_>>()});
        let result = if rejecting {
            "ignored_after_reject"
        } else if state.mode.readonly {
            self.reject(state, id, seq, "forbidden", "read-only socket");
            "reject_forbidden"
        } else if !is_update {
            self.reject(state, id, seq, "invalid", "not a Loro update");
            "reject_invalid"
        } else if !peer_ok {
            self.reject(state, id, seq, "peer", "a change under another peer");
            "reject_peer"
        } else if state.mode.nack_next || gap(meta.as_ref(), &state.vv()) {
            state.mode.nack_next = false;
            let nack = json!({"type": "nack", "seq": seq, "code": "gap",
                              "vv": b64(&state.replica.version())});
            if let Some(s) = state.sock(id) {
                send_json(&s.out, &nack);
            }
            "nack"
        } else if let Some(delay) = state.mode.reject_next.take() {
            if let Some(s) = state.sock(id) {
                s.rejecting = true;
            }
            let server = self.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(delay));
                let mut state = lock(&server.state);
                server.reject(&mut state, id, seq, "invalid", "scripted refusal");
            });
            "reject_scheduled"
        } else {
            let before = state.replica.version();
            if state.replica.import(bytes).is_err() {
                self.reject(state, id, seq, "invalid", "import failed");
                "reject_invalid"
            } else {
                let added = state.replica.version() != before;
                let log_seq = if added {
                    state.log_seq += 1;
                    Some(state.log_seq)
                } else {
                    None
                };
                let ack = json!({"type": "ack", "seq": seq, "log_seq": log_seq});
                if state.mode.hold_acks {
                    state.held.push((id, ack));
                } else if let Some(s) = state.sock(id) {
                    send_json(&s.out, &ack);
                }
                if let Some(ls) = log_seq {
                    let mut out = vec![0x01];
                    out.extend_from_slice(&ls.to_be_bytes());
                    out.extend_from_slice(bytes);
                    for s in state
                        .socks
                        .iter()
                        .filter(|s| s.id != id && s.open && s.welcomed)
                    {
                        send(&s.out, ws::BINARY, &out);
                    }
                }
                if state.mode.hold_acks {
                    "held"
                } else {
                    "ack"
                }
            }
        };
        entry["result"] = json!(result);
        entry["x_after"] = json!(state.x());
        self.log(state, "update", entry);
    }
}

/// True when the update depends on changes the server lacks (08: `nack` `gap`).
fn gap(meta: Option<&loro::ImportBlobMetadata>, server: &VersionVector) -> bool {
    let Some(m) = meta else { return false };
    let starts = m
        .partial_start_vv
        .iter()
        .any(|(p, c)| server.get(p).copied().unwrap_or(0) < *c);
    let deps = m
        .start_frontiers
        .iter()
        .any(|id| server.get(&id.peer).copied().unwrap_or(0) <= id.counter);
    starts || deps
}

fn version_json(v: &Version, size: usize) -> Value {
    json!({"version": v.n, "kind": v.kind, "name": null, "restored_from": v.restored_from,
           "created_at": "2026-12-21T10:00:00Z", "size": size,
           "authors": [{"user": {"id": "u1", "name": "Judge One"}, "token": null, "agent": false}]})
}

/// The shape rules of 08 "Presence" for a client's `presence` message.
pub fn presence_ok(msg: &Value) -> bool {
    fn finite(v: Option<&Value>) -> bool {
        v.and_then(Value::as_f64).is_some_and(f64::is_finite)
    }
    fn short(v: Option<&Value>) -> bool {
        v.and_then(Value::as_str).is_some_and(|s| s.len() <= 1024)
    }
    let field = |name: &str| msg.get(name).filter(|v| !v.is_null());
    if let Some(c) = field("cursor") {
        if !(short(c.get("page")) && finite(c.get("x")) && finite(c.get("y"))) {
            return false;
        }
    }
    if let Some(s) = field("selection") {
        let ids_ok = s
            .get("ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.len() <= 1000 && ids.iter().all(|i| short(Some(i))));
        if !(short(s.get("page")) && ids_ok) {
            return false;
        }
    }
    if let Some(v) = field("viewport") {
        let nums = ["x", "y", "width", "height"]
            .iter()
            .all(|k| finite(v.get(*k)));
        if !(short(v.get("page")) && nums) {
            return false;
        }
    }
    if let Some(f) = field("following") {
        if !short(Some(f)) {
            return false;
        }
    }
    true
}
