//! A scripted stand-in for the sync server, written from 08 ("Sync protocol
//! contract", "Presence", "Version history") and not from the real server, which
//! is built separately. It keeps the authoritative replica, issues and retires
//! peers, answers every update frame with `ack`, `nack` or `reject` in `seq`
//! order, broadcasts accepted updates, sends presence, role changes and closes,
//! and serves the history routes. Faults are switched on by fields: down,
//! paused, lost acks, a forced nack or reject, a trimmed history, no sync route.
//!
//! Used by the unit tests (`live::tests`) and, through `#[path]`, by the
//! `sync_standin` example that serves the built editor to a browser. Paths go
//! through `super::app`, the editor crate in either place.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};

use diagrove_replica::{Op, Replica};
use loro::{LoroDoc, VersionVector};

use super::app::account::api::{query_value, Method, Request, Response};
use super::app::live::protocol::{self, close, decode_b64, encode_b64};

pub const SAMPLE: &str = r#"<mxfile><diagram id="p1" name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" style="rounded=0;" vertex="1" parent="1"><mxGeometry x="40" y="40" width="120" height="60" as="geometry"/></mxCell><mxCell id="b" value="B" style="ellipse;" vertex="1" parent="1"><mxGeometry x="300" y="40" width="120" height="60" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

pub const SERVER_PEER: u64 = 7;
pub const DOC: &str = "d1";

pub fn error(status: u16, code: &str) -> Response {
    Response::new(
        status,
        serde_json::json!({"error": code, "message": code}).to_string(),
    )
}

pub fn json(status: u16, value: serde_json::Value) -> Response {
    Response::new(status, value.to_string()).with_header("Content-Type", "application/json")
}

pub enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16),
}

pub struct Conn {
    pub client: usize,
    pub user: Option<String>,
    pub session: String,
    pub peer: Option<u64>,
    pub welcomed: bool,
    pub expect_seq: u32,
    pub readonly: bool,
    /// Frames from the client not yet processed (the server may be paused).
    pub inbox: VecDeque<Result<String, Vec<u8>>>,
    pub out: Vec<Out>,
    pub presence: serde_json::Value,
}

pub struct StandIn {
    pub doc: Replica,
    pub log_seq: u64,
    pub version: u64,
    /// peer -> (user, retired)
    pub peers: HashMap<u64, (Option<String>, bool)>,
    pub next_peer: u64,
    pub conns: HashMap<u64, Conn>,
    pub next_conn: u64,
    /// user -> role on the document.
    pub roles: HashMap<String, String>,
    pub sync_route: bool,
    /// Upgrades fail and HTTP is unreachable.
    pub down: bool,
    /// Upgrades are refused; `meta` answers with this.
    pub refuse: Option<Response>,
    /// Client frames wait in the inbox.
    pub paused: bool,
    pub drop_acks: bool,
    pub nack_next: bool,
    pub reject_next: Option<String>,
    /// Any `hello` with a `vv` is older than the trim point.
    pub trimmed: bool,
    pub hellos: Vec<serde_json::Value>,
    pub requests: Vec<Request>,
    pub versions: Vec<serde_json::Value>,
}

impl StandIn {
    pub fn new() -> Self {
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

    pub fn vv(&self) -> VersionVector {
        VersionVector::decode(&self.doc.version()).unwrap()
    }

    pub fn accept(&mut self, client: usize, user: Option<String>) -> u64 {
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

    pub fn participant(&self, id: u64) -> serde_json::Value {
        let c = &self.conns[&id];
        let user = c.user.clone().unwrap_or_default();
        serde_json::json!({"session": c.session, "kind": "person",
            "user": {"id": user, "name": format!("{user} name")}, "token": null,
            "colour": "#30638e", "role": self.roles.get(&user).cloned().unwrap_or_default(),
            "presence": c.presence})
    }

    pub fn others(&self, id: u64) -> Vec<u64> {
        self.conns
            .iter()
            .filter(|(k, c)| **k != id && c.welcomed)
            .map(|(k, _)| *k)
            .collect()
    }

    pub fn close(&mut self, id: u64, code: u16) {
        if let Some(c) = self.conns.get_mut(&id) {
            c.out.push(Out::Close(code));
        }
    }

    /// The client closed or the socket is gone.
    pub fn gone(&mut self, id: u64) {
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

    pub fn process(&mut self) {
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

    pub fn text(&mut self, id: u64, text: &str) {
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

    pub fn hello(&mut self, id: u64, v: serde_json::Value) {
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

    pub fn reject(&mut self, id: u64, seq: u32, code: &str, message: &str) {
        let c = self.conns.get_mut(&id).unwrap();
        let text =
            serde_json::json!({"type": "reject", "seq": seq, "code": code, "message": message});
        c.out.push(Out::Text(text.to_string()));
        c.out.push(Out::Close(close::RESET));
        if let Some(peer) = c.peer {
            self.peers.get_mut(&peer).unwrap().1 = true;
        }
    }

    pub fn binary(&mut self, id: u64, frame: &[u8]) {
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
    pub fn server_write(&mut self, op: Op) {
        self.doc.apply(op).unwrap();
        for update in self.doc.take_updates() {
            self.log_seq += 1;
            let frame = protocol::server_update_frame(self.log_seq, &update);
            for c in self.conns.values_mut().filter(|c| c.welcomed) {
                c.out.push(Out::Binary(frame.clone()));
            }
        }
    }

    pub fn set_role(&mut self, user: &str, role: &str) {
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

    pub fn close_user(&mut self, user: &str, code: u16) {
        for c in self
            .conns
            .values_mut()
            .filter(|c| c.user.as_deref() == Some(user))
        {
            c.out.push(Out::Close(code));
        }
    }

    pub fn drop_all(&mut self) {
        for c in self.conns.values_mut() {
            c.out.push(Out::Close(close::ABNORMAL));
        }
    }

    pub fn http(&mut self, user: Option<&str>, request: &Request) -> Response {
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
                let before = query_value(request.url.split('?').nth(1).unwrap_or(""), "before")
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
