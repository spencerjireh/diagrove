//! A small sync socket (08 "Sync protocol contract"): the checks before the
//! upgrade that the judge meets, `hello` and `welcome`, the sync frame,
//! client updates acknowledged and relayed, presence, `join` and `leave`.
//! Also the agent seats of 09 "Presence and attribution".

use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use diagrove_authjudge::http::{Request, Response};
use diagrove_syncjudge::proto::{self, ClientBinary};
use serde_json::{json, Value};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

use super::{err, Author, Caller, Fault, Out, Seat, Sock, State, Stub};

pub(crate) struct Admit {
    doc: String,
    author: Author,
    participant: Value,
    readonly: bool,
    role: &'static str,
}

/// How long an agent stays listed after its last batch.
const SEAT_SECONDS: i64 = 30;

pub(crate) fn start_ticker(stub: Arc<Stub>) {
    let _ = std::thread::Builder::new()
        .name("agent-stub-ticker".into())
        .spawn(move || {
            while !stub.is_down() {
                std::thread::sleep(Duration::from_millis(100));
                let mut st = stub.lock();
                stub.jobs(&mut st);
            }
        });
}

impl Stub {
    /// Jobs due at the stub's clock: agents whose 30 s have passed leave.
    pub(crate) fn jobs(&self, st: &mut State) {
        if self.has(Fault::NoAgentLeave) {
            return;
        }
        let now = st.now();
        let gone: Vec<(String, String)> = st
            .seats
            .iter()
            .filter(|s| now - s.last >= SEAT_SECONDS)
            .map(|s| (s.doc.clone(), s.session.clone()))
            .collect();
        st.seats.retain(|s| now - s.last < SEAT_SECONDS);
        for (doc, session) in gone {
            self.send_all(
                st,
                &doc,
                None,
                &json!({"type": "leave", "session": session}),
            );
        }
    }

    pub(crate) fn send_all(&self, st: &State, doc: &str, except: Option<u64>, msg: &Value) {
        let text = msg.to_string();
        for (id, s) in &st.sockets {
            if s.doc == doc && s.welcomed && Some(*id) != except {
                let _ = s.tx.send(Out::Text(text.clone()));
            }
        }
    }

    pub(crate) fn send_update(&self, st: &State, doc: &str, except: Option<u64>, frame: &[u8]) {
        for (id, s) in &st.sockets {
            if s.doc == doc && s.welcomed && Some(*id) != except {
                let _ = s.tx.send(Out::Binary(frame.to_vec()));
            }
        }
    }

    fn participant(
        &self,
        st: &State,
        session: &str,
        user: &str,
        token: Option<&str>,
        role: &str,
        agent: bool,
    ) -> Value {
        let name = st.users.get(user).map(|u| u.name.clone());
        let token_json = token
            .and_then(|t| st.tokens.iter().find(|k| k.id == t))
            .map(|k| json!({"id": k.id, "name": k.name}));
        json!({
            "session": session,
            "kind": if agent { "agent" } else { "person" },
            "user": {"id": user, "name": name},
            "token": if agent { token_json } else { None },
            "colour": proto::colour_for(token.filter(|_| agent).unwrap_or(user)),
            "role": role,
            "presence": null,
        })
    }

    /// The agent seat of a token that wrote a batch: `join` at its first
    /// batch, then its presence with the selection.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn seat(
        &self,
        st: &mut State,
        doc: &str,
        user: &str,
        token: &str,
        role: &str,
        page: &str,
        changed: &[String],
    ) {
        if self.has(Fault::NoAgentJoin) {
            return;
        }
        let now = st.now();
        let session = match st
            .seats
            .iter_mut()
            .find(|s| s.doc == doc && s.token == token)
        {
            Some(s) => {
                s.last = now;
                s.session.clone()
            }
            None => {
                let session = format!("agent-{}", st.new_peer());
                let agent = !self.has(Fault::AgentIsPerson);
                let p = self.participant(st, &session, user, Some(token), role, agent);
                self.send_all(st, doc, None, &json!({"type": "join", "participant": p}));
                st.seats.push(Seat {
                    doc: doc.to_owned(),
                    token: token.to_owned(),
                    session: session.clone(),
                    participant: p,
                    last: now,
                });
                session
            }
        };
        let ids: Vec<&String> = changed.iter().take(1000).collect();
        let presence = if self.has(Fault::NoSelection) {
            json!({})
        } else {
            json!({"selection": {"page": page, "ids": ids}})
        };
        if let Some(s) = st.seats.iter_mut().find(|s| s.session == session) {
            s.participant["presence"] = presence.clone();
        }
        self.send_all(
            st,
            doc,
            None,
            &json!({"type": "presence", "session": session, "presence": presence}),
        );
        if self.has(Fault::AgentLeavesAtOnce) {
            st.seats.retain(|s| s.session != session);
            self.send_all(st, doc, None, &json!({"type": "leave", "session": session}));
        }
    }

    /// The checks before the upgrade (08 "Route and authentication").
    pub(crate) fn admit(&self, r: &Request) -> Result<Admit, Response> {
        let st = self.lock();
        let seg: Vec<&str> = r.path().trim_start_matches('/').split('/').collect();
        let ["api", "documents", doc, "sync"] = seg.as_slice() else {
            return Err(super::not_found());
        };
        let offered = r
            .header("sec-websocket-protocol")
            .is_some_and(|p| p.split(',').any(|x| x.trim() == proto::SUBPROTOCOL));
        if r.header("sec-websocket-key").is_none() || !offered {
            return Err(err(
                400,
                "invalid",
                "a WebSocket upgrade offering diagrove-sync.1",
            ));
        }
        let caller = self.caller(&st, r)?;
        if matches!(caller, Caller::Session { .. })
            && r.header("origin") != Some(self.public.origin().as_str())
        {
            return Err(err(403, "csrf", "Origin"));
        }
        let (role, write) = self.access(&st, &caller, doc)?;
        let (user, token) = match &caller {
            Caller::Session { user, .. } => (user.clone(), None),
            Caller::Token(i) => (st.tokens[*i].user.clone(), Some(st.tokens[*i].id.clone())),
            Caller::None => return Err(err(401, "unauthenticated", "sign in")),
        };
        let session = format!("s-{}", diagrove_authjudge::jwt::random_id(6));
        let participant = self.participant(
            &st,
            &session,
            &user,
            token.as_deref(),
            role.name(),
            token.is_some(),
        );
        Ok(Admit {
            doc: (*doc).to_owned(),
            author: Author { user, token },
            participant,
            readonly: !write,
            role: role.name(),
        })
    }

    pub(crate) fn run_socket(&self, ws: &mut WebSocket<TcpStream>, admit: Admit) {
        let (tx, rx) = mpsc::channel();
        let session = admit
            .participant
            .get("session")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let id = {
            let mut st = self.lock();
            let id = st.next_socket;
            st.next_socket += 1;
            st.sockets.insert(
                id,
                Sock {
                    doc: admit.doc.clone(),
                    session: session.clone(),
                    participant: admit.participant.clone(),
                    author: admit.author.clone(),
                    readonly: admit.readonly,
                    welcomed: false,
                    tx,
                },
            );
            id
        };
        self.socket_loop(ws, id, &rx, &admit);
        let _ = ws.get_mut().shutdown(Shutdown::Both);
        let mut st = self.lock();
        if let Some(s) = st.sockets.remove(&id) {
            if s.welcomed {
                self.send_all(
                    &st,
                    &s.doc,
                    None,
                    &json!({"type": "leave", "session": s.session}),
                );
            }
        }
    }

    fn socket_loop(
        &self,
        ws: &mut WebSocket<TcpStream>,
        id: u64,
        rx: &Receiver<Out>,
        admit: &Admit,
    ) {
        let _ = ws
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(5)));
        loop {
            if self.is_down() {
                return;
            }
            while let Ok(o) = rx.try_recv() {
                match o {
                    Out::Text(t) => {
                        let _ = ws.send(Message::text(t));
                    }
                    Out::Binary(b) => {
                        let _ = ws.send(Message::binary(b));
                    }
                }
            }
            let msg = match ws.read() {
                Ok(m) => m,
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue
                }
                Err(_) => return,
            };
            match msg {
                Message::Text(t) => {
                    let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else {
                        close(ws, 4400, "invalid");
                        return;
                    };
                    match proto::ty(&v) {
                        "hello" => self.hello(id, &v, admit),
                        "presence" => self.presence(id, &v),
                        _ => {
                            close(ws, 4400, "invalid");
                            return;
                        }
                    }
                }
                Message::Binary(b) => {
                    if !self.update(id, &b) {
                        close(ws, 4409, "reset");
                        return;
                    }
                }
                Message::Close(_) => return,
                _ => {}
            }
        }
    }

    fn hello(&self, id: u64, v: &Value, admit: &Admit) {
        let mut st = self.lock();
        let peer = match v.get("peer").and_then(proto::parse_peer) {
            Some(p) => p,
            None => st.new_peer() + 0x0100_0000_0000_0000,
        };
        let Some(d) = st.docs.get(&admit.doc) else {
            return;
        };
        let Some(r) = d.replica(1) else { return };
        let vv = v.get("vv").and_then(Value::as_str).and_then(proto::unb64);
        let sync = match &vv {
            Some(vv) => r.updates_since(vv).unwrap_or_else(|_| r.snapshot()),
            None => r.snapshot(),
        };
        let mut participants: Vec<Value> = st
            .sockets
            .iter()
            .filter(|(i, s)| **i != id && s.doc == admit.doc && s.welcomed)
            .map(|(_, s)| s.participant.clone())
            .collect();
        participants.extend(
            st.seats
                .iter()
                .filter(|s| s.doc == admit.doc)
                .map(|s| s.participant.clone()),
        );
        let welcome = json!({
            "type": "welcome", "protocol": 1, "crdt": "loro-1", "schema": 1,
            "session": admit.participant.get("session"), "peer": peer.to_string(),
            "role": admit.role, "readonly": admit.readonly,
            "readonly_reason": if admit.readonly { json!("role") } else { Value::Null },
            "version": d.versions.last().map(|v| v.n), "log_seq": d.log_seq,
            "vv": proto::b64(&r.version()),
            "me": admit.participant, "participants": participants,
            "limits": {"update_bytes": 4194304, "text_bytes": 65536, "updates_per_second": 30,
                       "presence_per_second": 20, "elements": 50000, "grace_seconds": 10},
        });
        self.send_all(
            &st,
            &admit.doc,
            Some(id),
            &json!({"type": "join", "participant": admit.participant}),
        );
        if let Some(s) = st.sockets.get_mut(&id) {
            s.welcomed = true;
            let _ = s.tx.send(Out::Text(welcome.to_string()));
            let _ = s.tx.send(Out::Binary(proto::sync_frame(&sync)));
        }
    }

    fn presence(&self, id: u64, v: &Value) {
        let mut st = self.lock();
        let Some(s) = st.sockets.get_mut(&id) else {
            return;
        };
        let mut p = v.clone();
        if let Some(o) = p.as_object_mut() {
            o.remove("type");
        }
        s.participant["presence"] = p.clone();
        let (doc, session) = (s.doc.clone(), s.session.clone());
        self.send_all(
            &st,
            &doc,
            Some(id),
            &json!({"type": "presence", "session": session, "presence": p}),
        );
    }

    /// A client update: imported, acknowledged and relayed. False closes.
    fn update(&self, id: u64, b: &[u8]) -> bool {
        let ClientBinary::Update { seq, bytes: update } = proto::parse_client_binary(b) else {
            return false;
        };
        let mut st = self.lock();
        let Some(s) = st.sockets.get(&id) else {
            return false;
        };
        let (doc, author, readonly) = (s.doc.clone(), s.author.clone(), s.readonly);
        let tx = s.tx.clone();
        if readonly {
            let _ = tx.send(Out::Text(
                json!({"type": "reject", "seq": seq, "code": "forbidden", "message": "read-only"})
                    .to_string(),
            ));
            return false;
        }
        let Some(d) = st.docs.get_mut(&doc) else {
            return false;
        };
        let Some(mut r) = d.replica(1) else {
            return false;
        };
        if r.import(update).is_err() {
            return false;
        }
        d.snapshot = r.snapshot();
        d.log_seq += 1;
        d.unsealed = true;
        d.pending.insert(author);
        let log_seq = d.log_seq;
        let _ = tx.send(Out::Text(
            json!({"type": "ack", "seq": seq, "log_seq": log_seq}).to_string(),
        ));
        self.send_update(&st, &doc, Some(id), &proto::server_update(log_seq, update));
        true
    }
}

fn close(ws: &mut WebSocket<TcpStream>, code: u16, name: &'static str) {
    let _ = ws.close(Some(CloseFrame {
        code: CloseCode::from(code),
        reason: name.into(),
    }));
    let _ = ws.flush();
}
