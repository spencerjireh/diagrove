//! The sync client against a scripted stand-in server written from 08 ("Sync
//! protocol contract", "Presence", "Version history"), in memory: no network, and
//! not the real server (which is built separately). The stand-in keeps the
//! authoritative replica, issues and retires peers, answers every update frame
//! with `ack`, `nack` or `reject` in `seq` order, broadcasts accepted updates,
//! sends presence, role changes and closes, and serves the history routes. Faults
//! are switched on per test: down, paused, lost acks, a forced nack or reject, a
//! trimmed history, a server without the sync route.

use std::collections::{HashMap, VecDeque};

use diagrove_replica::{Op, Replica};
use loro::{LoroDoc, VersionVector};

use super::protocol::{self, close, decode_b64, encode_b64};
use super::*;
use crate::account::api::{Method, Request, Response, Role};
use crate::account::Opened;
use crate::editor::Command;
use crate::shell::Shell;

const SAMPLE: &str = r#"<mxfile><diagram id="p1" name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" style="rounded=0;" vertex="1" parent="1"><mxGeometry x="40" y="40" width="120" height="60" as="geometry"/></mxCell><mxCell id="b" value="B" style="ellipse;" vertex="1" parent="1"><mxGeometry x="300" y="40" width="120" height="60" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

const SERVER_PEER: u64 = 7;
const DOC: &str = "d1";

fn error(status: u16, code: &str) -> Response {
    Response::new(
        status,
        serde_json::json!({"error": code, "message": code}).to_string(),
    )
}

fn json(status: u16, value: serde_json::Value) -> Response {
    Response::new(status, value.to_string()).with_header("Content-Type", "application/json")
}

enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16),
}

struct Conn {
    client: usize,
    user: Option<String>,
    session: String,
    peer: Option<u64>,
    welcomed: bool,
    expect_seq: u32,
    readonly: bool,
    /// Frames from the client not yet processed (the server may be paused).
    inbox: VecDeque<Result<String, Vec<u8>>>,
    out: Vec<Out>,
    presence: serde_json::Value,
}

struct StandIn {
    doc: Replica,
    log_seq: u64,
    version: u64,
    /// peer -> (user, retired)
    peers: HashMap<u64, (Option<String>, bool)>,
    next_peer: u64,
    conns: HashMap<u64, Conn>,
    next_conn: u64,
    /// user -> role on the document.
    roles: HashMap<String, String>,
    sync_route: bool,
    /// Upgrades fail and HTTP is unreachable.
    down: bool,
    /// Upgrades are refused; `meta` answers with this.
    refuse: Option<Response>,
    /// Client frames wait in the inbox.
    paused: bool,
    drop_acks: bool,
    nack_next: bool,
    reject_next: Option<String>,
    /// Any `hello` with a `vv` is older than the trim point.
    trimmed: bool,
    hellos: Vec<serde_json::Value>,
    requests: Vec<Request>,
    versions: Vec<serde_json::Value>,
}

impl StandIn {
    fn new() -> Self {
        let import = diagrove_compat_drawio::import(SAMPLE.as_bytes()).unwrap();
        let mut doc = Replica::from_document(&import.document, SERVER_PEER).unwrap();
        doc.take_updates();
        let mut roles = HashMap::new();
        roles.insert("ann".to_owned(), "owner".to_owned());
        roles.insert("bob".to_owned(), "editor".to_owned());
        roles.insert("cat".to_owned(), "viewer".to_owned());
        StandIn {
            doc,
            log_seq: 0,
            version: 3,
            peers: HashMap::new(),
            next_peer: 1000,
            conns: HashMap::new(),
            next_conn: 1,
            roles,
            sync_route: true,
            down: false,
            refuse: None,
            paused: false,
            drop_acks: false,
            nack_next: false,
            reject_next: None,
            trimmed: false,
            hellos: Vec::new(),
            requests: Vec::new(),
            versions: (1..=3)
                .rev()
                .map(|v| {
                    serde_json::json!({"version": v, "kind": if v == 1 {"create"} else {"save"},
                    "name": null, "restored_from": null, "created_at": "2026-12-21T10:00:00Z",
                    "size": 400, "authors": [{"user": {"id": "u1", "name": "Ann Lee"},
                    "token": null, "agent": false}]})
                })
                .collect(),
        }
    }

    fn vv(&self) -> VersionVector {
        VersionVector::decode(&self.doc.version()).unwrap()
    }

    fn accept(&mut self, client: usize, user: Option<String>) -> u64 {
        let id = self.next_conn;
        self.next_conn += 1;
        let readonly = user
            .as_ref()
            .and_then(|u| self.roles.get(u))
            .is_none_or(|r| !matches!(r.as_str(), "owner" | "editor"));
        self.conns.insert(
            id,
            Conn {
                client,
                user,
                session: format!("s{id}"),
                peer: None,
                welcomed: false,
                expect_seq: 1,
                readonly,
                inbox: VecDeque::new(),
                out: Vec::new(),
                presence: serde_json::Value::Null,
            },
        );
        id
    }

    fn participant(&self, id: u64) -> serde_json::Value {
        let c = &self.conns[&id];
        let user = c.user.clone().unwrap_or_default();
        serde_json::json!({"session": c.session, "kind": "person",
            "user": {"id": user, "name": format!("{user} name")}, "token": null,
            "colour": "#30638e", "role": self.roles.get(&user).cloned().unwrap_or_default(),
            "presence": c.presence})
    }

    fn others(&self, id: u64) -> Vec<u64> {
        self.conns
            .iter()
            .filter(|(k, c)| **k != id && c.welcomed)
            .map(|(k, _)| *k)
            .collect()
    }

    fn close(&mut self, id: u64, code: u16) {
        if let Some(c) = self.conns.get_mut(&id) {
            c.out.push(Out::Close(code));
        }
    }

    /// The client closed or the socket is gone.
    fn gone(&mut self, id: u64) {
        if let Some(c) = self.conns.remove(&id) {
            if c.welcomed && c.user.is_some() {
                let leave = serde_json::json!({"type": "leave", "session": c.session}).to_string();
                for other in self.others(id) {
                    self.conns
                        .get_mut(&other)
                        .unwrap()
                        .out
                        .push(Out::Text(leave.clone()));
                }
            }
        }
    }

    fn process(&mut self) {
        if self.paused {
            return;
        }
        let mut ids: Vec<u64> = self.conns.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            while let Some(frame) = self.conns.get_mut(&id).and_then(|c| c.inbox.pop_front()) {
                match frame {
                    Ok(text) => self.text(id, &text),
                    Err(bytes) => self.binary(id, &bytes),
                }
                if self
                    .conns
                    .get(&id)
                    .is_none_or(|c| c.out.iter().any(|o| matches!(o, Out::Close(_))))
                {
                    break;
                }
            }
        }
    }

    fn text(&mut self, id: u64, text: &str) {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        match v["type"].as_str().unwrap() {
            "hello" => self.hello(id, v),
            "ping" => {
                let pong = serde_json::json!({"type": "pong", "id": v["id"]}).to_string();
                self.conns.get_mut(&id).unwrap().out.push(Out::Text(pong));
            }
            "presence" => {
                assert!(self.conns[&id].welcomed, "presence before welcome");
                let c = self.conns.get_mut(&id).unwrap();
                if !c.presence.is_object() {
                    c.presence = serde_json::json!({});
                }
                for (k, val) in v.as_object().unwrap() {
                    if k != "type" {
                        c.presence[k] = val.clone();
                    }
                }
                let msg = serde_json::json!({"type": "presence", "session": c.session,
                    "presence": c.presence})
                .to_string();
                for other in self.others(id) {
                    self.conns
                        .get_mut(&other)
                        .unwrap()
                        .out
                        .push(Out::Text(msg.clone()));
                }
            }
            other => panic!("unexpected message {other}"),
        }
    }

    fn hello(&mut self, id: u64, v: serde_json::Value) {
        self.hellos.push(v.clone());
        assert_eq!(v["protocol"], 1);
        assert!(v["client"].as_str().is_some_and(|c| c.len() <= 100));
        let (vv, peer) = (v["vv"].as_str(), v["peer"].as_str());
        assert_eq!(vv.is_some(), peer.is_some(), "vv and peer null together");
        let user = self.conns[&id].user.clone();
        let peer = match peer {
            Some(p) => {
                let p: u64 = p.parse().unwrap();
                match self.peers.get(&p) {
                    Some((u, false)) if *u == user => p,
                    _ => return self.close(id, close::RESET),
                }
            }
            None => {
                let p = self.next_peer;
                self.next_peer += 1;
                self.peers.insert(p, (user.clone(), false));
                p
            }
        };
        if vv.is_some() && self.trimmed {
            return self.close(id, close::RESET);
        }
        let catch_up = match vv {
            None => self.doc.snapshot(),
            Some(vv) => self.doc.updates_since(&decode_b64(vv).unwrap()).unwrap(),
        };
        let role = user
            .as_ref()
            .and_then(|u| self.roles.get(u).cloned())
            .unwrap_or_else(|| "viewer".into());
        let readonly = self.conns[&id].readonly;
        let participants: Vec<_> = self
            .others(id)
            .into_iter()
            .filter(|o| self.conns[o].user.is_some())
            .map(|o| self.participant(o))
            .collect();
        {
            let c = self.conns.get_mut(&id).unwrap();
            c.peer = user.as_ref().map(|_| peer);
            c.welcomed = true;
        }
        let me = user.as_ref().map(|_| self.participant(id));
        let welcome = serde_json::json!({"type": "welcome", "protocol": 1, "crdt": "loro-1",
            "schema": 1, "session": self.conns[&id].session,
            "peer": user.as_ref().map(|_| peer.to_string()),
            "role": role, "readonly": readonly,
            "readonly_reason": if readonly { serde_json::json!("role") } else { serde_json::Value::Null },
            "version": self.version, "log_seq": self.log_seq, "vv": encode_b64(&self.doc.version()),
            "me": me, "participants": participants,
            "limits": {"update_bytes": 4194304, "text_bytes": 65536, "updates_per_second": 30,
                       "presence_per_second": 20, "elements": 50000, "grace_seconds": 10}});
        let c = self.conns.get_mut(&id).unwrap();
        c.out.push(Out::Text(welcome.to_string()));
        c.out
            .push(Out::Binary(protocol::server_sync_frame(&catch_up)));
        if user.is_some() {
            let join = serde_json::json!({"type": "join", "participant": self.participant(id)})
                .to_string();
            for other in self.others(id) {
                self.conns
                    .get_mut(&other)
                    .unwrap()
                    .out
                    .push(Out::Text(join.clone()));
            }
        }
    }

    fn reject(&mut self, id: u64, seq: u32, code: &str, message: &str) {
        let c = self.conns.get_mut(&id).unwrap();
        let text =
            serde_json::json!({"type": "reject", "seq": seq, "code": code, "message": message});
        c.out.push(Out::Text(text.to_string()));
        c.out.push(Out::Close(close::RESET));
        if let Some(peer) = c.peer {
            self.peers.get_mut(&peer).unwrap().1 = true;
        }
    }

    fn binary(&mut self, id: u64, frame: &[u8]) {
        let (seq, bytes) = protocol::read_client_update(frame).expect("an update frame");
        {
            let c = self.conns.get_mut(&id).unwrap();
            assert!(c.welcomed, "update before welcome");
            assert_eq!(seq, c.expect_seq, "seq increases by one");
            c.expect_seq += 1;
        }
        if self.conns[&id].readonly {
            return self.reject(id, seq, "forbidden", "read-only");
        }
        let Ok(meta) = LoroDoc::decode_import_blob_meta(bytes, false) else {
            return self.reject(id, seq, "invalid", "not an update");
        };
        let peer = self.conns[&id].peer.unwrap();
        for (p, counter) in meta.partial_end_vv.iter() {
            let start = meta.partial_start_vv.get(p).copied().unwrap_or(0);
            if *counter > start && *p != peer {
                return self.reject(id, seq, "peer", "another peer's change");
            }
        }
        let vv = self.vv();
        let gap = meta
            .partial_start_vv
            .iter()
            .any(|(p, c)| vv.get(p).copied().unwrap_or(0) < *c);
        if gap || std::mem::take(&mut self.nack_next) {
            let nack = serde_json::json!({"type": "nack", "seq": seq, "code": "gap",
                "vv": encode_b64(&self.doc.version())});
            self.conns
                .get_mut(&id)
                .unwrap()
                .out
                .push(Out::Text(nack.to_string()));
            return;
        }
        if let Some(message) = self.reject_next.take() {
            return self.reject(id, seq, "invalid", &message);
        }
        let before = self.doc.version();
        self.doc.import(bytes).unwrap();
        let added = self.doc.version() != before;
        let log_seq = if added {
            self.log_seq += 1;
            let frame = protocol::server_update_frame(self.log_seq, bytes);
            for other in self.others(id) {
                self.conns
                    .get_mut(&other)
                    .unwrap()
                    .out
                    .push(Out::Binary(frame.clone()));
            }
            Some(self.log_seq)
        } else {
            None
        };
        if !self.drop_acks {
            let ack = serde_json::json!({"type": "ack", "seq": seq, "log_seq": log_seq});
            self.conns
                .get_mut(&id)
                .unwrap()
                .out
                .push(Out::Text(ack.to_string()));
        }
    }

    /// A write of the server's own (a restore or a save), broadcast to everyone.
    fn server_write(&mut self, op: Op) {
        self.doc.apply(op).unwrap();
        for update in self.doc.take_updates() {
            self.log_seq += 1;
            let frame = protocol::server_update_frame(self.log_seq, &update);
            for c in self.conns.values_mut().filter(|c| c.welcomed) {
                c.out.push(Out::Binary(frame.clone()));
            }
        }
    }

    fn set_role(&mut self, user: &str, role: &str) {
        self.roles.insert(user.into(), role.into());
        let readonly = !matches!(role, "owner" | "editor");
        for c in self
            .conns
            .values_mut()
            .filter(|c| c.user.as_deref() == Some(user))
        {
            c.readonly = readonly;
            let msg = serde_json::json!({"type": "role", "role": role, "readonly": readonly,
                "readonly_reason": if readonly { serde_json::json!("role") } else { serde_json::Value::Null }});
            c.out.push(Out::Text(msg.to_string()));
        }
    }

    fn close_user(&mut self, user: &str, code: u16) {
        for c in self
            .conns
            .values_mut()
            .filter(|c| c.user.as_deref() == Some(user))
        {
            c.out.push(Out::Close(code));
        }
    }

    fn drop_all(&mut self) {
        for c in self.conns.values_mut() {
            c.out.push(Out::Close(close::ABNORMAL));
        }
    }

    fn http(&mut self, user: Option<&str>, request: &Request) -> Response {
        self.requests.push(request.clone());
        if self.down {
            return Response::unreachable();
        }
        let path = request.url.split('?').next().unwrap_or_default().to_owned();
        let role = user.and_then(|u| self.roles.get(u)).cloned();
        let editor = role
            .as_deref()
            .is_some_and(|r| r == "owner" || r == "editor");
        if request.method != Method::Get && request.header_value("X-Diagrove-CSRF").is_none() {
            return error(403, "csrf");
        }
        match (request.method, path.as_str()) {
            (Method::Get, "/api/documents/d1/sync") | (Method::Get, "/api/links/L1/sync") => {
                if self.sync_route {
                    error(400, "invalid")
                } else {
                    error(404, "not_found")
                }
            }
            (Method::Get, "/api/documents/d1/meta") | (Method::Get, "/api/links/L1/document") => {
                match &self.refuse {
                    Some(r) => r.clone(),
                    None => json(200, serde_json::json!({"id": DOC})),
                }
            }
            (_, p) if p.starts_with("/api/documents/d1/versions") && !editor => {
                error(403, "forbidden")
            }
            (Method::Get, "/api/documents/d1/versions") => {
                let before = crate::account::api::query_value(
                    request.url.split('?').nth(1).unwrap_or(""),
                    "before",
                )
                .and_then(|b| b.parse::<u64>().ok());
                let list: Vec<_> = self
                    .versions
                    .iter()
                    .filter(|v| before.is_none_or(|b| v["version"].as_u64().unwrap() < b))
                    .cloned()
                    .collect();
                json(200, serde_json::Value::Array(list))
            }
            (Method::Post, "/api/documents/d1/versions") => {
                let body: serde_json::Value =
                    serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
                self.versions[0]["name"] = body["name"].clone();
                json(200, self.versions[0].clone())
            }
            (Method::Post, p) if p.ends_with("/restore") => {
                let from: u64 = p.split('/').nth(5).unwrap().parse().unwrap();
                self.version += 1;
                let page = self.doc.page_keys().next().unwrap().to_owned();
                self.server_write(Op::Move {
                    page,
                    id: "a".into(),
                    to: diagrove_geom::Point::new(40.0, 40.0),
                });
                let v = serde_json::json!({"version": self.version, "kind": "restore",
                    "name": null, "restored_from": from, "created_at": "2026-12-21T11:00:00Z",
                    "size": 400, "authors": []});
                self.versions.insert(0, v);
                json(201, serde_json::json!({"version": self.version}))
            }
            (Method::Patch, p) if p.starts_with("/api/documents/d1/versions/") => {
                let n: u64 = p.rsplit('/').next().unwrap().parse().unwrap();
                let body: serde_json::Value =
                    serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
                match self.versions.iter_mut().find(|v| v["version"] == n) {
                    Some(v) => {
                        v["name"] = body["name"].clone();
                        json(200, v.clone())
                    }
                    None => error(404, "not_found"),
                }
            }
            _ => error(404, "not_found"),
        }
    }
}

/// One editor tab: the shell (editor, account, live) of a signed-in user or an
/// anonymous view-link reader.
struct Client {
    shell: Shell,
    user: Option<String>,
    /// The socket: its serial on the client and its connection on the server.
    socket: Option<(u64, u64)>,
    opens: Vec<f64>,
}

struct World {
    server: StandIn,
    clients: Vec<Client>,
    now: f64,
}

impl World {
    fn new() -> Self {
        World {
            server: StandIn::new(),
            clients: Vec::new(),
            now: 1_000.0,
        }
    }

    /// A tab that opened document d1 from its `.drawio` text, as the account code
    /// does, and started live editing.
    fn open(&mut self, user: Option<&str>, link: bool) -> usize {
        let mut shell = Shell::new();
        shell.live = Live::with_seed(42 + self.clients.len() as u64);
        let role = user
            .and_then(|u| self.server.roles.get(u))
            .map_or(Role::Viewer, |r| Role::parse(r));
        shell.account.opened = Some(Opened {
            id: if link { String::new() } else { DOC.into() },
            title: "Plan".into(),
            role: if link { Role::Viewer } else { role },
            version: "3".into(),
            link: link.then(|| "L1".to_owned()),
        });
        shell.editor.apply(Command::Open {
            name: "Plan".into(),
            bytes: SAMPLE.as_bytes().to_vec(),
        });
        shell.editor.set_canvas_size(800.0, 600.0);
        let target = if link {
            Target::Link("L1".into())
        } else {
            Target::Document(DOC.into())
        };
        let can_edit = !link && role.can_edit();
        shell.live.start(target, can_edit);
        shell.live.csrf = Some("csrf-token".into());
        self.clients.push(Client {
            shell,
            user: user.map(str::to_owned),
            socket: None,
            opens: Vec::new(),
        });
        let i = self.clients.len() - 1;
        self.sync_read_only(i);
        i
    }

    fn sync_read_only(&mut self, i: usize) {
        let now = self.now;
        let shell = &mut self.clients[i].shell;
        if let Some(ro) = shell.live.read_only(now) {
            if shell.editor.is_read_only() != ro {
                shell.editor.apply(Command::SetReadOnly(ro));
            }
        }
    }

    /// Runs everyone until nothing moves.
    fn pump(&mut self) {
        for _ in 0..200 {
            let mut moved = false;
            for i in 0..self.clients.len() {
                moved |= self.step_client(i);
            }
            self.server.process();
            moved |= self.deliver();
            if !moved {
                return;
            }
        }
        panic!("the exchange did not settle");
    }

    fn step_client(&mut self, i: usize) -> bool {
        let now = self.now;
        let mut moved = false;
        {
            let c = &mut self.clients[i];
            c.shell.live.tick(&mut c.shell.editor, now);
        }
        self.sync_read_only(i);
        let ops = self.clients[i].shell.live.take_socket_ops();
        for op in ops {
            moved = true;
            match op {
                SocketOp::Open { serial, path } => {
                    self.clients[i].opens.push(now);
                    if let Some((_, conn)) = self.clients[i].socket.take() {
                        self.server.gone(conn);
                    }
                    let expected = if self.clients[i]
                        .shell
                        .account
                        .opened
                        .as_ref()
                        .unwrap()
                        .link
                        .is_some()
                    {
                        "/api/links/L1/sync"
                    } else {
                        "/api/documents/d1/sync"
                    };
                    assert_eq!(path, expected);
                    if self.server.down || self.server.refuse.is_some() {
                        let c = &mut self.clients[i];
                        c.shell.live.socket_closed(
                            &mut c.shell.editor,
                            serial,
                            close::ABNORMAL,
                            now,
                        );
                        continue;
                    }
                    let user = self.clients[i].user.clone();
                    let conn = self.server.accept(i, user);
                    let c = &mut self.clients[i];
                    c.socket = Some((serial, conn));
                    c.shell.live.socket_opened(&c.shell.editor, serial, now);
                }
                SocketOp::Text { serial, text } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            if let Some(c) = self.server.conns.get_mut(&conn) {
                                c.inbox.push_back(Ok(text));
                            }
                        }
                    }
                }
                SocketOp::Binary { serial, bytes } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            if let Some(c) = self.server.conns.get_mut(&conn) {
                                c.inbox.push_back(Err(bytes));
                            }
                        }
                    }
                }
                SocketOp::Close { serial, .. } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            self.clients[i].socket = None;
                            self.server.gone(conn);
                        }
                    }
                }
            }
        }
        let requests = self.clients[i].shell.live.take_requests();
        for (id, request) in requests {
            moved = true;
            let user = self.clients[i].user.clone();
            let response = self.server.http(user.as_deref(), &request);
            let c = &mut self.clients[i];
            c.shell.live.receive(&mut c.shell.editor, id, response, now);
        }
        self.sync_read_only(i);
        moved
    }

    fn deliver(&mut self) -> bool {
        let now = self.now;
        let mut moved = false;
        let mut ids: Vec<u64> = self.server.conns.keys().copied().collect();
        ids.sort_unstable();
        for conn in ids {
            let (client, out) = {
                let c = self.server.conns.get_mut(&conn).unwrap();
                (c.client, std::mem::take(&mut c.out))
            };
            for o in out {
                moved = true;
                let Some((serial, _)) = self.clients[client].socket.filter(|(_, k)| *k == conn)
                else {
                    continue;
                };
                let c = &mut self.clients[client];
                match o {
                    Out::Text(t) => c
                        .shell
                        .live
                        .socket_text(&mut c.shell.editor, serial, &t, now),
                    Out::Binary(b) => {
                        c.shell
                            .live
                            .socket_binary(&mut c.shell.editor, serial, &b, now)
                    }
                    Out::Close(code) => {
                        c.socket = None;
                        c.shell
                            .live
                            .socket_closed(&mut c.shell.editor, serial, code, now);
                        self.server.gone(conn);
                        break;
                    }
                }
            }
        }
        moved
    }

    fn advance(&mut self, ms: f64) {
        self.now += ms;
        self.pump();
    }

    fn shell(&mut self, i: usize) -> &mut Shell {
        &mut self.clients[i].shell
    }

    /// Moves element `id` by `dx` with an arrow-key nudge.
    fn nudge(&mut self, i: usize, id: &str, dx: f64) {
        self.now += 1_000.0; // separate undo steps
        let now = self.now;
        let editor = &mut self.clients[i].shell.editor;
        editor.apply(Command::SelectElements(vec![id.into()]));
        editor.apply(Command::Nudge {
            dx,
            dy: 0.0,
            now_ms: now,
        });
    }

    fn x(&mut self, i: usize, id: &str) -> f64 {
        x_of(
            self.clients[i]
                .shell
                .editor
                .page()
                .unwrap()
                .get(id)
                .unwrap(),
        )
    }

    fn server_x(&self, id: &str) -> f64 {
        let key = self.server.doc.page_keys().next().unwrap().to_owned();
        x_of(self.server.doc.page(&key).unwrap().get(id).unwrap())
    }

    fn status(&self, i: usize) -> Option<Status> {
        self.clients[i].shell.live.status(self.now)
    }

    fn notice(&mut self, i: usize) -> String {
        self.clients[i]
            .shell
            .live
            .notice
            .take()
            .map(|(t, _)| t)
            .unwrap_or_default()
    }
}

fn x_of(e: &diagrove_model::Element) -> f64 {
    e.geometry.as_ref().unwrap().x
}

fn live(w: &mut World, i: usize) -> &mut Live {
    &mut w.clients[i].shell.live
}

// ---- the tests ----------------------------------------------------------------

#[test]
fn handshake_loads_the_servers_replica_and_becomes_editable() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    // Read-only from opening until the first welcome.
    assert!(w.shell(a).editor.is_read_only());
    assert_eq!(live(&mut w, a).phase(), Phase::Probing);
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    assert!(!w.shell(a).editor.is_read_only());
    let hello = &w.server.hellos[0];
    assert!(hello["vv"].is_null() && hello["peer"].is_null());
    assert_eq!(live(&mut w, a).peer(), Some(1000));
    assert_eq!(w.shell(a).editor.replica_peer(), Some(1000));
    assert_eq!(w.status(a), Some(Status::Saved));
    // The probe was a plain GET of the sync route.
    assert_eq!(w.server.requests[0].url, "/api/documents/d1/sync");
    assert_eq!(w.server.requests[0].method, Method::Get);
}

#[test]
fn local_edits_are_sent_acknowledged_and_saved() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(w.status(a), Some(Status::Saving(1)));
    assert!(w.shell(a).editor.is_dirty() || live(&mut w, a).unsaved() == 1);
    w.server.paused = false;
    w.pump();
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 50.0);
    assert_eq!(w.server.log_seq, 1);
}

#[test]
fn two_editors_see_each_others_edits_and_converge() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let b = w.open(Some("bob"), false);
    w.pump();
    w.nudge(a, "a", 10.0);
    w.nudge(b, "b", -20.0);
    w.pump();
    for i in [a, b] {
        assert_eq!(w.x(i, "a"), 50.0);
        assert_eq!(w.x(i, "b"), 280.0);
    }
    assert_eq!(w.server_x("b"), 280.0);
    // Undo is local: it undoes only bob's move, and that reaches ann.
    w.shell(b).editor.apply(Command::Undo);
    w.pump();
    assert_eq!(w.x(a, "b"), 300.0);
    assert_eq!(w.x(a, "a"), 50.0);
    assert_eq!(w.x(b, "a"), 50.0);
    // Remote changes are not echoed back.
    assert_eq!(w.status(a), Some(Status::Saved));
}

#[test]
fn lost_connection_grace_then_read_only_then_unsent_edits_are_sent() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Waiting);
    // Editable during the grace; the edit is kept in memory.
    assert!(!w.shell(a).editor.is_read_only());
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(
        w.status(a),
        Some(Status::Reconnecting {
            unsaved: 1,
            read_only: false
        })
    );
    // 10 s after the loss: read-only, the edit still unsaved.
    w.advance(9_100.0);
    assert!(w.shell(a).editor.is_read_only());
    assert_eq!(
        w.status(a),
        Some(Status::Reconnecting {
            unsaved: 1,
            read_only: true
        })
    );
    assert_eq!(w.x(a, "a"), 50.0);
    w.server.down = false;
    w.advance(40_000.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    assert!(!w.shell(a).editor.is_read_only());
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 50.0);
    // The reconnect presented the replica's vv and peer.
    let hello = w.server.hellos.last().unwrap();
    assert_eq!(hello["peer"], "1000");
    assert!(hello["vv"].is_string());
}

#[test]
fn reconnect_delays_follow_the_schedule_within_twenty_percent() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    for _ in 0..1_000 {
        w.advance(100.0);
    }
    let opens = &w.clients[a].opens;
    // The first reconnect is at once.
    let lost_at = opens[0];
    assert!(opens.len() >= 8, "{opens:?}");
    let mut previous = lost_at;
    let first = opens[1] - previous;
    assert!(first <= 100.0, "at once: {first}");
    previous = opens[1];
    for (n, base) in [1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0].iter().enumerate() {
        let delay = opens[n + 2] - previous;
        let base = base * 1000.0;
        assert!(
            delay >= base * 0.8 - 1.0 && delay <= base * 1.2 + 100.0,
            "delay {n}: {delay} for {base}"
        );
        previous = opens[n + 2];
    }
    // The schedule restarts after a welcome.
    w.server.down = false;
    w.advance(31_000.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    let count = w.clients[a].opens.len();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    assert_eq!(
        w.clients[a].opens.len(),
        count + 1,
        "reconnects at once again"
    );
    w.advance(500.0);
    assert_eq!(
        w.clients[a].opens.len(),
        count + 1,
        "then waits about a second"
    );
}

#[test]
fn a_gap_nack_is_answered_with_a_resend() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.nack_next = true;
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.nudge(a, "a", 10.0);
    w.pump();
    w.server.paused = false;
    w.pump();
    // Frame 1 nacked; frame 2 depends on it and is nacked too; one resend
    // carries both and is acknowledged.
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 60.0);
    assert_eq!(w.clients[a].shell.live.phase(), Phase::Open);
}

#[test]
fn a_lost_ack_is_settled_by_the_reconnect() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.drop_acks = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(live(&mut w, a).unsaved(), 1);
    w.server.drop_acks = false;
    w.server.drop_all();
    w.pump();
    w.advance(100.0);
    // The server already had the edit: nothing to resend, all saved.
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server.log_seq, 1);
}

#[test]
fn a_rejected_edit_resets_to_a_fresh_replica_with_a_notice() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let b = w.open(Some("bob"), false);
    w.pump();
    w.nudge(a, "b", 5.0);
    w.pump();
    w.notice(a);
    let old_peer = live(&mut w, a).peer().unwrap();
    w.server.reject_next = Some("V2: a size must not be negative".into());
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(live(&mut w, a).unsaved(), 2);
    w.server.paused = false;
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    // A fresh replica: a new peer, the refused edits gone and not replayed, no
    // undo history.
    let hello = w.server.hellos.last().unwrap().clone();
    assert!(hello["vv"].is_null() && hello["peer"].is_null());
    assert_ne!(live(&mut w, a).peer(), Some(old_peer));
    assert!(w.server.peers[&old_peer].1, "the old peer is retired");
    assert_eq!(w.x(a, "a"), 40.0);
    assert_eq!(w.x(a, "b"), 305.0);
    assert!(!w.shell(a).editor.can_undo());
    assert!(!w.shell(a).editor.is_read_only());
    let notice = w.notice(a);
    assert!(
        notice.contains("refused an edit (V2: a size must not be negative)"),
        "{notice}"
    );
    assert!(
        notice.contains("2 unsaved changes were discarded"),
        "{notice}"
    );
    assert_eq!(w.server_x("a"), 40.0);
    assert_eq!(w.x(b, "a"), 40.0);
    // Editing works again under the new peer.
    w.nudge(a, "a", 1.0);
    w.pump();
    assert_eq!(w.server_x("a"), 41.0);
    assert_eq!(w.x(b, "a"), 41.0);
}

#[test]
fn a_history_trim_resets_on_reconnect() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.trimmed = true;
    w.server.drop_all();
    w.pump();
    w.advance(100.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    let notice = w.notice(a);
    assert_eq!(notice, "The document was reloaded from the server.");
    assert!(w.server.hellos.last().unwrap()["vv"].is_null());
}

#[test]
fn role_changes_mid_session() {
    let mut w = World::new();
    let b = w.open(Some("bob"), false);
    w.pump();
    assert!(!w.shell(b).editor.is_read_only());
    w.server.set_role("bob", "viewer");
    w.pump();
    assert!(w.shell(b).editor.is_read_only());
    assert_eq!(live(&mut w, b).role, Role::Viewer);
    assert_eq!(w.notice(b), "You can now only view this document.");
    // A drag or a nudge does nothing while read-only.
    w.nudge(b, "a", 10.0);
    w.pump();
    assert_eq!(w.x(b, "a"), 40.0);
    w.server.set_role("bob", "editor");
    w.pump();
    assert!(!w.shell(b).editor.is_read_only());
    assert_eq!(w.notice(b), "You can edit this document again.");
    w.nudge(b, "a", 10.0);
    w.pump();
    assert_eq!(w.server_x("a"), 50.0);
    // Access removed: stopped, read-only, no reconnect.
    w.server.close_user("bob", close::NOT_FOUND);
    w.pump();
    let opens = w.clients[b].opens.len();
    w.advance(60_000.0);
    assert_eq!(w.clients[b].opens.len(), opens);
    assert_eq!(live(&mut w, b).phase(), Phase::Stopped);
    assert!(w.shell(b).editor.is_read_only());
    assert_eq!(w.notice(b), "Your access to this document was removed.");
}

#[test]
fn closes_that_do_not_reconnect() {
    for (code, words, sign_in) in [
        (close::UNAUTHENTICATED, "Your session ended", true),
        (close::DISABLED, "This account is disabled.", false),
        (close::TOO_LARGE, "too large", false),
        (close::PROTOCOL, "Reload the page", false),
        (close::INVALID, "Reload the page", false),
    ] {
        let mut w = World::new();
        let a = w.open(Some("ann"), false);
        w.pump();
        w.server.close_user("ann", code);
        w.pump();
        w.advance(60_000.0);
        assert_eq!(w.clients[a].opens.len(), 1, "{code}");
        assert!(w.shell(a).editor.is_read_only());
        assert!(w.notice(a).contains(words), "{code}");
        assert_eq!(live(&mut w, a).sign_in, sign_in);
        // Ctrl+S repeats the reason, never a PUT.
        w.shell(a).save();
        assert!(w.shell(a).account.take_requests().is_empty());
    }
}

#[test]
fn busy_and_rate_limited_wait_at_least_five_seconds() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.close_user("ann", close::BUSY);
    w.pump();
    w.advance(4_000.0);
    assert_eq!(w.clients[a].opens.len(), 1);
    w.advance(1_100.0);
    assert_eq!(w.clients[a].opens.len(), 2);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn a_refused_upgrade_is_explained_by_the_meta_route() {
    // 404: access lost, stop.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.refuse = Some(error(404, "not_found"));
    w.server.drop_all();
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Stopped);
    assert!(w
        .server
        .requests
        .iter()
        .any(|r| r.url == "/api/documents/d1/meta"));
    // 401: sign in again.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.server.refuse = Some(error(401, "unauthenticated"));
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Stopped);
    assert!(live(&mut w, a).sign_in);
    // 429: wait Retry-After, at least 5 s, then connect.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.server.refuse = Some(error(429, "rate_limited").with_header("Retry-After", "7"));
    w.pump();
    w.server.refuse = None;
    w.advance(6_500.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Waiting);
    w.advance(600.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn keepalive_pings_after_twenty_seconds_and_gives_up_after_forty_five() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.paused = true;
    w.advance(20_100.0);
    let conn = w.clients[a].socket.unwrap().1;
    let ping = w.server.conns[&conn]
        .inbox
        .iter()
        .any(|f| matches!(f, Ok(t) if t.contains("\"ping\"")));
    assert!(ping, "ping sent");
    w.advance(25_000.0);
    // Lost: closed with 4408 and reconnecting (the server is paused, not down).
    assert!(w.clients[a].opens.len() >= 2);
    w.server.paused = false;
    w.advance(100.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn ctrl_s_on_a_live_document_waits_for_acks_and_sends_no_put() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.shell(a).save();
    assert_eq!(w.notice(a), "Saved.");
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    w.shell(a).save();
    assert_eq!(w.notice(a), "");
    assert!(w.shell(a).account.take_requests().is_empty(), "no PUT");
    w.server.paused = false;
    w.pump();
    assert_eq!(w.notice(a), "Saved.");
    // While disconnected it says when it will be saved.
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    w.nudge(a, "a", 10.0);
    w.pump();
    w.shell(a).save();
    assert!(w.notice(a).starts_with("Not connected."));
    w.server.down = false;
    w.advance(2_000.0);
    assert_eq!(w.notice(a), "Saved.");
}

#[test]
fn a_server_without_sync_keeps_put_saves() {
    let mut w = World::new();
    w.server.sync_route = false;
    let a = w.open(Some("ann"), false);
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Http);
    assert!(!live(&mut w, a).is_live());
    assert!(!w.shell(a).editor.is_read_only());
    assert!(w.clients[a].opens.is_empty());
    w.nudge(a, "a", 10.0);
    w.shell(a).save();
    let requests = w.shell(a).account.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1.method, Method::Put);
    // A viewer stays read-only.
    let mut w = World::new();
    w.server.sync_route = false;
    let c = w.open(Some("cat"), false);
    w.pump();
    assert!(w.shell(c).editor.is_read_only());
}

#[test]
fn a_view_link_is_live_read_only_and_anonymous() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let r = w.open(None, true);
    w.pump();
    assert_eq!(live(&mut w, r).phase(), Phase::Open);
    assert!(w.shell(r).editor.is_read_only());
    assert_eq!(live(&mut w, r).peer(), None);
    assert!(!live(&mut w, r).history_available());
    // Not listed to others.
    assert!(live(&mut w, a).participants.is_empty());
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(w.x(r, "a"), 50.0);
    assert_eq!(w.status(r), Some(Status::Saved));
}

#[test]
fn presence_participants_and_follow_mode() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    let b = w.open(Some("bob"), false);
    w.pump();
    assert_eq!(live(&mut w, a).participants.len(), 1);
    assert_eq!(live(&mut w, b).participants.len(), 1);
    let bob = live(&mut w, a).participants[0].session.clone();
    let page = w.shell(b).editor.current_page_key().unwrap();
    live(&mut w, b).set_presence(LocalPresence {
        page: Some(page.clone()),
        cursor: Some((100.0, 120.0)),
        selection: vec!["b".into()],
        viewport: Some([0.0, 0.0, 200.0, 150.0]),
    });
    w.advance(200.0);
    let p = live(&mut w, a).participants[0].presence.clone().unwrap();
    assert_eq!(p.cursor.unwrap().x, 100.0);
    assert_eq!(p.selection.unwrap().ids, vec!["b".to_owned()]);
    // Sent only when it changes.
    let conn = w.clients[b].socket.unwrap().1;
    w.server.paused = true;
    w.advance(500.0);
    assert!(w.server.conns[&conn].inbox.is_empty());
    w.server.paused = false;
    // Follow bob: ann's view shows bob's viewport.
    live(&mut w, a).follow(Some(bob.clone()));
    {
        let shell = &mut w.clients[a].shell;
        shell.live.apply_follow(&mut shell.editor);
    }
    let area = w.shell(a).editor.visible_area();
    assert!((area.x + area.width / 2.0 - 100.0).abs() < 1.0, "{area:?}");
    assert!(area.width >= 199.0 && area.height >= 149.0, "{area:?}");
    w.advance(200.0);
    let following = w
        .server
        .conns
        .values()
        .find(|c| c.user.as_deref() == Some("ann"))
        .unwrap()
        .presence["following"]
        .clone();
    assert_eq!(following, bob);
    // Bob leaves: following ends.
    w.shell(b).live.stop();
    w.pump();
    assert!(live(&mut w, a).participants.is_empty());
    assert_eq!(live(&mut w, a).following, None);
}

#[test]
fn version_history_lists_names_and_restores() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.nudge(a, "a", 30.0);
    w.pump();
    assert!(live(&mut w, a).history_available());
    live(&mut w, a).open_history();
    w.pump();
    assert_eq!(live(&mut w, a).history.versions.len(), 3);
    assert_eq!(
        w.server.requests.last().unwrap().url,
        "/api/documents/d1/versions?limit=50"
    );
    live(&mut w, a).name_version("  Before review ");
    w.pump();
    let post = w
        .server
        .requests
        .iter()
        .find(|r| r.method == Method::Post)
        .unwrap()
        .clone();
    assert_eq!(post.header_value("X-Diagrove-CSRF"), Some("csrf-token"));
    assert_eq!(post.body.as_deref(), Some(r#"{"name":"Before review"}"#));
    assert_eq!(
        live(&mut w, a).history.versions[0].name.as_deref(),
        Some("Before review")
    );
    live(&mut w, a).rename_version(2, None);
    w.pump();
    let patch = w
        .server
        .requests
        .iter()
        .find(|r| r.method == Method::Patch)
        .unwrap();
    assert_eq!(patch.url, "/api/documents/d1/versions/2");
    assert_eq!(patch.body.as_deref(), Some(r#"{"name":null}"#));
    // Restore: the content arrives over the socket.
    assert_eq!(w.x(a, "a"), 70.0);
    live(&mut w, a).restore_version(1);
    w.pump();
    assert_eq!(w.x(a, "a"), 40.0);
    assert_eq!(w.notice(a), "Restored version 1 as version 4.");
    assert_eq!(
        live(&mut w, a).history.versions[0].kind_words(),
        "Restored from 1"
    );
    // Older pages ask with `before`.
    live(&mut w, a).history.more = true;
    live(&mut w, a).load_history(true);
    w.pump();
    assert!(w.server.requests.last().unwrap().url.ends_with("&before=1"));
    // A viewer has no history.
    let c = w.open(Some("cat"), false);
    w.pump();
    assert!(!live(&mut w, c).history_available());
}

#[test]
fn stopping_closes_the_socket_normally() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    assert!(w.clients[a].socket.is_some());
    w.shell(a).live.stop();
    w.pump();
    assert!(w.clients[a].socket.is_none());
    assert!(w.server.conns.is_empty());
    assert_eq!(w.clients[a].shell.live.read_only(w.now), None);
}

#[test]
fn opening_a_local_file_ends_live_editing() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.shell(a)
        .open_local("local.drawio".into(), SAMPLE.as_bytes().to_vec());
    w.pump();
    assert!(!live(&mut w, a).is_live());
    assert!(w.server.conns.is_empty());
    assert!(!w.shell(a).editor.is_read_only());
}

#[test]
fn frames_and_messages_round_trip() {
    let frame = protocol::update_frame(258, b"xyz");
    assert_eq!(frame[..5], [1, 0, 0, 1, 2]);
    assert_eq!(
        protocol::read_client_update(&frame),
        Some((258, &b"xyz"[..]))
    );
    let server = protocol::server_update_frame(1 << 40, b"q");
    assert_eq!(
        protocol::read_server_binary(&server),
        Some(protocol::ServerBinary::Update {
            log_seq: 1 << 40,
            bytes: b"q"
        })
    );
    assert_eq!(protocol::read_server_binary(&[1, 0, 0]), None);
    assert_eq!(protocol::read_server_binary(&[9, 1]), None);
    let hello: serde_json::Value = serde_json::from_str(&protocol::hello(
        Some(b"\x01\x02"),
        Some(u64::MAX - 1),
        "t/1",
    ))
    .unwrap();
    assert_eq!(hello["peer"], "18446744073709551614");
    assert_eq!(hello["vv"], "AQI=");
    let unknown = protocol::read_server_text(r#"{"type":"later","x":1}"#);
    assert_eq!(unknown, Some(ServerMessage::Unknown));
    // Unknown extra fields are ignored.
    let ack = protocol::read_server_text(r#"{"type":"ack","seq":3,"log_seq":null,"extra":true}"#);
    assert_eq!(
        ack,
        Some(ServerMessage::Ack {
            seq: 3,
            log_seq: None
        })
    );
}
