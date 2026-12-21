//! The stub's sync sockets: the checks before the upgrade, the handshake,
//! update frames, presence, keepalive and access changes on open sockets
//! (08 "Sync protocol contract", "Presence").

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use diagrove_authjudge::http::{Request, Response};
use loro::VersionVector;
use serde_json::{json, Value};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

use super::validate::{self, Checks, Verdict};
use super::{err, Author, Fault, Issued, Out, Principal, Role, Sock, State, Stub};
use crate::proto::{self, ClientBinary};

const SYNC_RATE: usize = crate::setup::SYNC_RATE_COUNT;
const SYNC_WINDOW: Duration = Duration::from_secs(60);

/// Who a socket will be, decided before the upgrade.
pub(crate) struct Admit {
    pub doc: String,
    pub link: Option<String>,
    pub principal: Principal,
    pub role: Role,
    pub readonly: Option<&'static str>,
}

impl Stub {
    /// 08 "Route and authentication", checks 1 to 6.
    pub(crate) fn admit(&self, r: &Request) -> Result<Admit, Response> {
        let mut st = self.lock();
        let now = st.now();
        let seg: Vec<String> = r
            .path()
            .trim_start_matches('/')
            .split('/')
            .map(str::to_owned)
            .collect();
        let (doc_route, key) = match seg.as_slice() {
            [a, b, id, s] if a == "api" && b == "documents" && s == "sync" => (true, id.clone()),
            [a, b, l, s] if a == "api" && b == "links" && s == "sync" => (false, l.clone()),
            _ => return Err(super::not_found()),
        };
        // 1.
        let upgrade = r
            .header("upgrade")
            .is_some_and(|u| u.eq_ignore_ascii_case("websocket"))
            && r.header("sec-websocket-key").is_some();
        let offered = r
            .header("sec-websocket-protocol")
            .is_some_and(|p| p.split(',').any(|x| x.trim() == proto::SUBPROTOCOL));
        if !upgrade || (!offered && !self.has(Fault::NoSubprotocolCheck)) {
            return Err(err(
                400,
                "invalid",
                "a WebSocket upgrade offering diagrove-sync.1",
            ));
        }
        let origin_ok = |r: &Request, cookie: bool| match r.header("origin") {
            Some(o) => o == self.public.origin(),
            None => !cookie,
        };
        let has_cookie = r.cookie("diagrove_session").is_some();
        if self.has(Fault::OriginBeforeAuth) && !origin_ok(r, has_cookie) {
            return Err(err(403, "csrf", "origin"));
        }
        // 2.
        let bearer = r
            .header("authorization")
            .and_then(|a| a.strip_prefix("Bearer "))
            .map(|t| t.trim().to_owned());
        let mut principal = Principal::Anonymous;
        let mut token_ix = None;
        if let Some(t) = &bearer {
            let found = st.tokens.iter().position(|k| &k.secret == t);
            match found {
                Some(i)
                    if !st.tokens[i].revoked && st.tokens[i].expires.is_none_or(|e| e > now) =>
                {
                    let k = &st.tokens[i];
                    if st.users.get(&k.user).is_none_or(|u| u.disabled) {
                        if doc_route {
                            return Err(err(403, "disabled", "account disabled"));
                        }
                    } else {
                        principal = Principal::Token {
                            id: k.id.clone(),
                            user: k.user.clone(),
                        };
                        token_ix = Some(i);
                    }
                }
                _ => {
                    if doc_route {
                        return Err(err(401, "unauthenticated", "dead token"));
                    }
                }
            }
        } else if let Some(sid) = r.cookie("diagrove_session") {
            if let Some(s) = st.sessions.get(&sid) {
                let fresh = now - s.last_seen < super::IDLE && now - s.created < super::ABSOLUTE;
                let user = s.user.clone();
                if fresh {
                    if st.users.get(&user).is_some_and(|u| u.disabled) {
                        if doc_route {
                            return Err(err(403, "disabled", "account disabled"));
                        }
                    } else {
                        principal = Principal::Session { sid, user };
                    }
                }
            }
        }
        if doc_route && principal == Principal::Anonymous {
            return Err(err(401, "unauthenticated", "sign in"));
        }
        // 3.
        if !self.has(Fault::OriginNotChecked) && !origin_ok(r, has_cookie) {
            return Err(err(403, "csrf", "origin"));
        }
        // 4.
        let (doc, role, readonly, link) = if doc_route {
            let role = match (&principal, token_ix) {
                (_, Some(i)) => self.token_role(&st, i, &key),
                (Principal::Session { user, .. }, None) => self
                    .role_of(&st, &key, user)
                    .map(|r| (r, r >= Role::Editor)),
                _ => None,
            };
            let Some((role, can_write)) = role else {
                return Err(super::not_found());
            };
            let ro = if token_ix.is_some() && !can_write {
                if self.has(Fault::ReadTokenMayWrite) {
                    None
                } else {
                    Some("token")
                }
            } else if role < Role::Editor && !self.has(Fault::ViewerMayWrite) {
                Some("role")
            } else {
                None
            };
            (key.clone(), role, ro, None)
        } else {
            let Some(l) = self.live_link(&st, &key, now) else {
                return Err(super::not_found());
            };
            (l.doc.clone(), Role::Viewer, Some("role"), Some(key.clone()))
        };
        // 5.
        if !self.has(Fault::NoSyncRate) {
            let bucket = match principal.user() {
                Some(u) => format!("sync:{u}"),
                None => format!(
                    "sync-ip:{}",
                    r.header("x-forwarded-for").unwrap_or("127.0.0.1")
                ),
            };
            let q = st.rate.entry(bucket).or_default();
            while q.front().is_some_and(|t| t.elapsed() >= SYNC_WINDOW) {
                q.pop_front();
            }
            if q.len() >= SYNC_RATE {
                let wait = SYNC_WINDOW
                    .saturating_sub(q.front().map(|t| t.elapsed()).unwrap_or_default())
                    .as_secs()
                    .max(1);
                return Err(
                    err(429, "rate_limited", "sync sockets").with("Retry-After", &wait.to_string())
                );
            }
            q.push_back(Instant::now());
        }
        // 6.
        if !self.has(Fault::NoSocketCap) {
            let on_doc = st.sockets.values().filter(|s| s.doc == doc).count();
            let mine = st
                .sockets
                .values()
                .filter(|s| match (&principal, &s.principal) {
                    (Principal::Token { id, .. }, Principal::Token { id: o, .. }) => id == o,
                    (Principal::Session { user, .. }, Principal::Session { user: o, .. }) => {
                        user == o
                    }
                    _ => false,
                })
                .count();
            let anonymous = principal == Principal::Anonymous;
            if on_doc >= proto::SOCKETS_PER_DOCUMENT
                || (!anonymous && mine >= proto::SOCKETS_PER_USER)
            {
                return Err(err(503, "busy", "too many sockets").with("Retry-After", "5"));
            }
        }
        if !self.ensure_live(&mut st, &doc) {
            return Err(super::not_found());
        }
        Ok(Admit {
            doc,
            link,
            principal,
            role,
            readonly,
        })
    }

    /// Runs one upgraded socket until it closes.
    pub(crate) fn run_socket_owned(&self, ws: &mut WebSocket<TcpStream>, admit: Admit) {
        let (tx, rx) = mpsc::channel();
        let id = {
            let mut st = self.lock();
            let id = st.next_socket;
            st.next_socket += 1;
            let agent = matches!(admit.principal, Principal::Token { .. });
            let session = format!("s{id}");
            st.sockets.insert(
                id,
                Sock {
                    doc: admit.doc.clone(),
                    link: admit.link.clone(),
                    principal: admit.principal.clone(),
                    role: admit.role,
                    readonly: admit.readonly,
                    peer: None,
                    session,
                    agent,
                    presence: Value::Null,
                    tx,
                    welcomed: false,
                    presence_due: false,
                    presence_sent: None,
                    presence_in: VecDeque::new(),
                },
            );
            id
        };
        self.socket_loop(ws, id, &rx);
        let _ = ws.get_mut().shutdown(Shutdown::Both);
        self.socket_closed(id);
    }

    fn socket_loop(&self, ws: &mut WebSocket<TcpStream>, id: u64, rx: &Receiver<Out>) {
        let opened = Instant::now();
        let mut last_recv = Instant::now();
        let mut last_ping = Instant::now();
        let mut welcomed = false;
        // Update frames waiting for the rate: (arrival, payload).
        let mut queue: VecDeque<(Instant, Vec<u8>)> = VecDeque::new();
        let mut frames = Bucket::new(120.0, 30.0);
        let mut bytes = Bucket::new(8.0 * 1048576.0, 2.0 * 1048576.0);
        let _ = ws
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(5)));
        loop {
            if self.is_down() {
                return;
            }
            // Outgoing.
            while let Ok(o) = rx.try_recv() {
                match o {
                    Out::Text(t) => {
                        let _ = ws.send(Message::text(t));
                    }
                    Out::Binary(b) => {
                        let _ = ws.send(Message::binary(b));
                    }
                    Out::Close(code, name) => {
                        close(ws, code, name);
                        return;
                    }
                    Out::Abort => return,
                }
            }
            // Rate-limited update frames.
            while let Some((at, f)) = queue.front() {
                if at.elapsed() > Duration::from_secs(10) {
                    close(ws, 4429, "rate_limited");
                    return;
                }
                let unlimited = self.has(Fault::NoUpdateRate);
                if !unlimited && !(frames.ready(1.0) && bytes.ready(f.len() as f64)) {
                    break;
                }
                frames.take(1.0);
                bytes.take(f.len() as f64);
                let Some((_, f)) = queue.pop_front() else {
                    break;
                };
                if let Some((code, name)) = self.on_update_frame(id, &f) {
                    self.flush_out(ws, rx);
                    close(ws, code, name);
                    return;
                }
                self.flush_out(ws, rx);
            }
            if !welcomed
                && opened.elapsed() > Duration::from_secs(10)
                && !self.has(Fault::NoHelloTimeout)
            {
                close(ws, 4408, "timeout");
                return;
            }
            if last_recv.elapsed() > Duration::from_secs(45) {
                close(ws, 4408, "timeout");
                return;
            }
            if last_ping.elapsed() > Duration::from_secs(20) {
                last_ping = Instant::now();
                let _ = ws.send(Message::Ping(Vec::new().into()));
            }
            match ws.read() {
                Ok(m) => {
                    last_recv = Instant::now();
                    match m {
                        Message::Text(t) => {
                            if t.len() > proto::MAX_TEXT && !self.has(Fault::NoFrameCap) {
                                close(ws, 4413, "too_large");
                                return;
                            }
                            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else {
                                close(ws, 4400, "invalid");
                                return;
                            };
                            match self.on_text(id, &v, welcomed) {
                                Ok(w) => welcomed |= w,
                                Err((code, name)) => {
                                    self.flush_out(ws, rx);
                                    close(ws, code, name);
                                    return;
                                }
                            }
                        }
                        Message::Binary(b) => {
                            if b.len() > proto::MAX_BINARY && !self.has(Fault::NoFrameCap) {
                                close(ws, 4413, "too_large");
                                return;
                            }
                            if !welcomed {
                                close(ws, 4400, "invalid");
                                return;
                            }
                            match proto::parse_client_binary(&b) {
                                ClientBinary::Update { .. } => {
                                    queue.push_back((Instant::now(), b.to_vec()))
                                }
                                ClientBinary::Bad => {
                                    close(ws, 4400, "invalid");
                                    return;
                                }
                            }
                        }
                        Message::Close(_) => {
                            let _ = ws.flush();
                            return;
                        }
                        _ => {}
                    }
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    let _ = ws.flush();
                }
                Err(_) => return,
            }
        }
    }

    fn flush_out(&self, ws: &mut WebSocket<TcpStream>, rx: &Receiver<Out>) {
        while let Ok(o) = rx.try_recv() {
            match o {
                Out::Text(t) => {
                    let _ = ws.send(Message::text(t));
                }
                Out::Binary(b) => {
                    let _ = ws.send(Message::binary(b));
                }
                Out::Close(..) | Out::Abort => {}
            }
        }
    }

    /// A text frame. `Ok(true)` when it was the `hello` that got a welcome.
    fn on_text(&self, id: u64, v: &Value, welcomed: bool) -> Result<bool, (u16, &'static str)> {
        let invalid = (4400, "invalid");
        match proto::ty(v) {
            "hello" if !welcomed => self.on_hello(id, v).map(|()| true),
            "ping" if welcomed => {
                let n = v.get("id").cloned().unwrap_or(Value::Null);
                let st = self.lock();
                if let Some(s) = st.sockets.get(&id) {
                    let _ =
                        s.tx.send(Out::Text(json!({"type": "pong", "id": n}).to_string()));
                }
                Ok(false)
            }
            "presence" if welcomed => self.on_presence(id, v).map(|()| false),
            _ => Err(invalid),
        }
    }

    fn on_hello(&self, id: u64, v: &Value) -> Result<(), (u16, &'static str)> {
        let invalid = (4400, "invalid");
        match v.get("protocol") {
            Some(Value::Number(n)) if n.as_u64() == Some(1) => {}
            Some(Value::Number(_)) => return Err((4426, "protocol")),
            _ => return Err(invalid),
        }
        let vv = match v.get("vv") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(proto::unb64(s).ok_or(invalid)?),
            _ => return Err(invalid),
        };
        let peer = match v.get("peer") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.parse::<u64>().map_err(|_| invalid)?),
            _ => return Err(invalid),
        };
        if vv.is_some() != peer.is_some() {
            return Err(invalid);
        }
        if v.get("client")
            .is_some_and(|c| !c.is_string() && !c.is_null())
        {
            return Err(invalid);
        }
        let mut st = self.lock();
        let Some(s) = st.sockets.get(&id) else {
            return Err((4404, "not_found"));
        };
        let doc = s.doc.clone();
        let principal = s.principal.clone();
        if !self.ensure_live(&mut st, &doc) {
            return Err((4404, "not_found"));
        }
        // Peers.
        let anonymous = principal == Principal::Anonymous;
        let me_user = principal.user().map(str::to_owned);
        let me_token = principal.token().map(str::to_owned);
        let peer = match peer {
            Some(p) => {
                let d = &st.docs[&doc];
                let ok = match d.peers.get(&p) {
                    Some(i) => {
                        let mine = i.user == me_user && i.token == me_token && i.how == "sync";
                        (mine || self.has(Fault::ForeignPeerAccepted))
                            && (!i.retired || self.has(Fault::RetiredPeerAccepted))
                    }
                    None => false,
                };
                if anonymous || !ok {
                    return Err((4409, "peer"));
                }
                Some(p)
            }
            None if anonymous => None,
            None => {
                let p = st.new_peer();
                st.docs
                    .get_mut(&doc)
                    .unwrap_or_else(|| unreachable!())
                    .peers
                    .insert(
                        p,
                        Issued {
                            user: me_user.clone(),
                            token: me_token.clone(),
                            how: "sync",
                            retired: false,
                        },
                    );
                Some(p)
            }
        };
        let vv = match vv {
            Some(b) => Some(VersionVector::decode(&b).map_err(|_| invalid)?),
            None => None,
        };
        if let (Some(v), Some(t)) = (&vv, &st.docs[&doc].trimmed) {
            if let Ok(t) = VersionVector::decode(t) {
                if !v.includes_vv(&t) {
                    return Err((4409, "reset"));
                }
            }
        }
        // Quota and size are checked at each new socket.
        self.limit_check(&mut st, &doc);
        let d = &st.docs[&doc];
        let sync = Stub::catch_up(d, vv.as_ref());
        let server_vv = d
            .live
            .as_ref()
            .map(|l| l.oplog_vv().encode())
            .unwrap_or_default();
        let doc_ro = d.readonly;
        let version = d.latest().n;
        let log_seq = d.log_seq;
        let schema = d
            .live
            .as_ref()
            .map(|l| l.get_map("meta"))
            .and_then(|m| m.get("schema"))
            .and_then(|v| v.into_value().ok())
            .and_then(|v| match v {
                loro::LoroValue::I64(n) => Some(n),
                _ => None,
            })
            .unwrap_or(1);
        let participants: Vec<Value> = st
            .sockets
            .iter()
            .filter(|(k, s)| **k != id && s.doc == doc && s.welcomed && self.listed(s))
            .map(|(_, s)| self.participant(&st, s))
            .collect();
        let s = st.sockets.get_mut(&id).unwrap_or_else(|| unreachable!());
        s.peer = peer;
        if s.readonly.is_none() {
            if let Some(r) = doc_ro {
                s.readonly = Some(r);
            }
        }
        s.welcomed = true;
        let readonly = s.readonly.is_some() || anonymous;
        let reason = if anonymous { Some("role") } else { s.readonly };
        let role = s.role;
        let me = if anonymous && !self.has(Fault::AnonymousListed) {
            Value::Null
        } else {
            let s = &st.sockets[&id];
            self.participant(&st, s)
        };
        let s = &st.sockets[&id];
        let welcome = json!({
            "type": "welcome", "protocol": 1, "crdt": "loro-1", "schema": schema,
            "session": s.session, "peer": peer.map(|p| p.to_string()),
            "role": role.name(), "readonly": readonly, "readonly_reason": reason,
            "version": version, "log_seq": log_seq, "vv": proto::b64(&server_vv),
            "me": me, "participants": participants,
            "limits": {"update_bytes": 4194304, "text_bytes": 65536, "updates_per_second": 30,
                "presence_per_second": 20, "elements": 50000, "grace_seconds": 10},
        });
        let _ = s.tx.send(Out::Text(welcome.to_string()));
        if !self.has(Fault::WelcomeWithoutSync) {
            let _ = s.tx.send(Out::Binary(proto::sync_frame(&sync)));
        }
        if self.listed(s) {
            let join = json!({"type": "join", "participant": self.participant(&st, s)}).to_string();
            for (k, o) in &st.sockets {
                if *k != id && o.doc == doc && o.welcomed {
                    let _ = o.tx.send(Out::Text(join.clone()));
                }
            }
        }
        Ok(())
    }

    /// Whether a socket is a participant (anonymous ones are not, A17).
    fn listed(&self, s: &Sock) -> bool {
        s.principal != Principal::Anonymous || self.has(Fault::AnonymousListed)
    }

    fn participant(&self, st: &State, s: &Sock) -> Value {
        let user = s.principal.user().and_then(|u| st.users.get(u));
        let token = s
            .principal
            .token()
            .and_then(|t| st.tokens.iter().find(|k| k.id == t));
        let colour_key = if self.has(Fault::WrongColour) {
            s.session.clone()
        } else {
            match (&token, &user) {
                (Some(k), _) => k.id.clone(),
                (None, Some(u)) => u.id.clone(),
                _ => String::new(),
            }
        };
        let mut p = json!({
            "session": s.session,
            "kind": if s.agent && !self.has(Fault::TokenIsPerson) { "agent" } else { "person" },
            "user": user.map(|u| json!({"id": u.id, "name": u.name})),
            "token": token.map(|k| json!({"id": k.id, "name": k.name})),
            "colour": proto::colour_for(&colour_key),
            "role": s.role.name(),
            "presence": s.presence,
        });
        if self.has(Fault::PresenceSpoofable) {
            if let Some(o) = s.presence.as_object() {
                for k in ["user", "colour", "kind"] {
                    if let Some(v) = o.get(k) {
                        p[k] = v.clone();
                    }
                }
            }
        }
        p
    }

    fn on_presence(&self, id: u64, v: &Value) -> Result<(), (u16, &'static str)> {
        let invalid = (4400, "invalid");
        let Some(o) = v.as_object() else {
            return Err(invalid);
        };
        // Shapes: finite numbers, strings at most 1 KiB.
        fn sane(v: &Value) -> bool {
            match v {
                Value::String(s) => s.len() <= 1024,
                Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
                Value::Array(a) => a.len() <= 1000 && a.iter().all(sane),
                Value::Object(m) => m.values().all(sane),
                _ => true,
            }
        }
        // The shapes of 08 "Presence"; a field of the wrong type is 4400.
        fn shaped(f: &str, x: &Value) -> bool {
            if x.is_null() {
                return true;
            }
            let num = |k: &str| x.get(k).is_some_and(Value::is_number);
            let page = x.get("page").is_some_and(Value::is_string);
            match f {
                "following" => x.is_string(),
                "cursor" => page && num("x") && num("y"),
                "viewport" => page && num("x") && num("y") && num("width") && num("height"),
                "selection" => {
                    page && x
                        .get("ids")
                        .and_then(Value::as_array)
                        .is_some_and(|a| a.len() <= 1000 && a.iter().all(Value::is_string))
                }
                _ => false,
            }
        }
        let fields = ["cursor", "selection", "viewport", "following"];
        for f in fields {
            if let Some(x) = o.get(f) {
                if !sane(x) {
                    return Err(invalid);
                }
                if !shaped(f, x) {
                    return Err(invalid);
                }
            }
        }
        let mut st = self.lock();
        let persisted = self.has(Fault::PresencePersisted);
        let spoof = self.has(Fault::PresenceSpoofable);
        let Some(s) = st.sockets.get_mut(&id) else {
            return Ok(());
        };
        if s.principal == Principal::Anonymous && !self.has(Fault::AnonymousListed) {
            return Ok(());
        }
        // 20 per second, burst 40: excess dropped silently.
        while s
            .presence_in
            .front()
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
        {
            s.presence_in.pop_front();
        }
        if s.presence_in.len() >= 40 {
            return Ok(());
        }
        s.presence_in.push_back(Instant::now());
        let mut p = match &s.presence {
            Value::Object(m) => m.clone(),
            _ => serde_json::Map::new(),
        };
        for f in fields {
            if let Some(x) = o.get(f) {
                p.insert(f.to_owned(), x.clone());
            }
        }
        if spoof {
            for f in ["user", "colour", "kind"] {
                if let Some(x) = o.get(f) {
                    p.insert(f.to_owned(), x.clone());
                }
            }
        }
        s.presence = Value::Object(p.clone());
        s.presence_due = true;
        let doc = s.doc.clone();
        if persisted {
            // The fault: presence written into the document by the server.
            if let Some(d) = st.docs.get_mut(&doc) {
                if let Some(live) = &d.live {
                    let before = live.oplog_vv();
                    let _ = live
                        .get_map("meta")
                        .insert("presence", Value::Object(p).to_string());
                    live.commit();
                    if let Ok(u) = live.export(loro::ExportMode::updates(&before)) {
                        d.log_seq += 1;
                        let seq = d.log_seq;
                        d.log.push(super::LogRow { seq, bytes: u });
                    }
                }
            }
        }
        Ok(())
    }

    /// Sends due presence, at most 10 a second per sender (the ticker).
    pub(crate) fn presence_tick(&self) {
        let mut st = self.lock();
        self.commit_delayed(&mut st);
        let due: Vec<u64> = st
            .sockets
            .iter()
            .filter(|(_, s)| {
                s.presence_due
                    && s.presence_sent
                        .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
            })
            .map(|(k, _)| *k)
            .collect();
        for id in due {
            let s = st.sockets.get_mut(&id).unwrap_or_else(|| unreachable!());
            s.presence_due = false;
            s.presence_sent = Some(Instant::now());
            let msg = json!({"type": "presence", "session": s.session, "presence": s.presence})
                .to_string();
            let doc = s.doc.clone();
            for (k, o) in &st.sockets {
                if *k != id && o.doc == doc && o.welcomed {
                    let _ = o.tx.send(Out::Text(msg.clone()));
                }
            }
        }
    }

    /// One update frame (08 "Updates, acks and nacks", checks 2 to 7). Returns
    /// a close when the socket must end.
    fn on_update_frame(&self, id: u64, frame: &[u8]) -> Option<(u16, &'static str)> {
        let ClientBinary::Update { seq, bytes } = proto::parse_client_binary(frame) else {
            return Some((4400, "invalid"));
        };
        let mut st = self.lock();
        let s = st.sockets.get(&id)?;
        let doc = s.doc.clone();
        let tx = s.tx.clone();
        let peer = s.peer;
        let author = Author {
            user: s.principal.user().map(str::to_owned),
            token: s.principal.token().map(str::to_owned),
        };
        let send = |v: Value| {
            let _ = tx.send(Out::Text(v.to_string()));
        };
        let reject = |st: &mut State, code: &str, message: &str| -> Option<(u16, &'static str)> {
            send(json!({"type": "reject", "seq": seq, "code": code, "message": message}));
            if self.has(Fault::RejectKeepsSocket) {
                return None;
            }
            if let Some(p) = peer {
                if let Some(i) = st.docs.get_mut(&doc).and_then(|d| d.peers.get_mut(&p)) {
                    i.retired = true;
                }
            }
            Some((4409, "reset"))
        };
        // 2.
        let anonymous = s.principal == Principal::Anonymous;
        if anonymous || matches!(s.readonly, Some("role") | Some("token")) {
            return reject(&mut st, "forbidden", "read-only socket");
        }
        if let Some(r) = st.docs.get(&doc).and_then(|d| d.readonly) {
            return reject(&mut st, r, "the document is read-only");
        }
        if !self.ensure_live(&mut st, &doc) {
            return Some((4404, "not_found"));
        }
        if self.has(Fault::BroadcastBeforeValidate) {
            let next = st.docs[&doc].log_seq + 1;
            self.broadcast(&st, &doc, Some(id), next, bytes);
        }
        let checks = Checks {
            containers: !self.has(Fault::NoContainerCheck),
            types: !self.has(Fault::NoTypeCheck),
            schema: !self.has(Fault::SchemaWritable),
            passthrough: !self.has(Fault::PassthroughWritable),
            layers: !self.has(Fault::LayerRulesUnchecked),
            all_ops: !self.has(Fault::WinningOpsOnly),
            peer: !self.has(Fault::NoPeerCheck),
            gap: !self.has(Fault::GapImported),
        };
        let (verdict, server_vv) = {
            let d = &st.docs[&doc];
            let live = d.live.as_ref()?;
            (
                validate::check(
                    live,
                    &d.index,
                    bytes,
                    peer.unwrap_or(0),
                    Stub::encoded_size(d),
                    checks,
                ),
                proto::b64(&live.oplog_vv().encode()),
            )
        };
        match verdict {
            Err(Verdict::NotAnUpdate(m)) => reject(&mut st, "invalid", &m),
            Err(Verdict::Peer(p)) => reject(&mut st, "peer", &format!("a change by peer {p}")),
            Err(Verdict::Gap) => {
                let vv = server_vv;
                if self.has(Fault::NoAckOrder) {
                    send(json!({"type": "nack", "seq": seq, "code": "gap"}));
                } else {
                    send(json!({"type": "nack", "seq": seq, "code": "gap", "vv": vv}));
                }
                None
            }
            Err(Verdict::Invalid(m)) => reject(&mut st, "invalid", &m),
            Err(Verdict::TooLarge(m)) => reject(&mut st, "too_large", &m),
            Ok(acc) => {
                if !acc.added && !self.has(Fault::DuplicateLogged) {
                    send(json!({"type": "ack", "seq": seq, "log_seq": null}));
                    return None;
                }
                let d = st.docs.get_mut(&doc).unwrap_or_else(|| unreachable!());
                d.index = acc.index;
                let log_seq = self.append(&mut st, &doc, bytes, author);
                send(json!({"type": "ack", "seq": seq, "log_seq": log_seq}));
                if !self.has(Fault::BroadcastBeforeValidate) {
                    self.broadcast(&st, &doc, Some(id), log_seq, bytes);
                }
                None
            }
        }
    }

    /// A socket ended: `leave`, and with the last socket on the document,
    /// compaction and a seal (08 "Persistence", "What a version is").
    fn socket_closed(&self, id: u64) {
        let mut st = self.lock();
        let Some(s) = st.sockets.remove(&id) else {
            return;
        };
        if self.is_down() {
            return;
        }
        if s.welcomed && self.listed(&s) && !self.has(Fault::NoLeave) {
            let msg = json!({"type": "leave", "session": s.session}).to_string();
            for o in st.sockets.values() {
                if o.doc == s.doc && o.welcomed {
                    let _ = o.tx.send(Out::Text(msg.clone()));
                }
            }
        }
        let last = !st.sockets.values().any(|o| o.doc == s.doc);
        if last && st.docs.contains_key(&s.doc) {
            self.compact(&mut st, &s.doc, false);
            self.seal(&mut st, &s.doc, "auto");
        }
    }

    /// Re-checks every open socket after anything that may change access
    /// (08 "Roles during a session").
    pub(crate) fn recheck(&self, st: &mut State) {
        let now = st.now();
        let ids: Vec<u64> = st.sockets.keys().copied().collect();
        for id in ids {
            let s = &st.sockets[&id];
            let doc_alive = st.docs.contains_key(&s.doc);
            let owner_ok = st
                .docs
                .get(&s.doc)
                .and_then(|d| st.users.get(&d.owner))
                .is_some_and(|u| !u.disabled);
            let user_disabled = s
                .principal
                .user()
                .and_then(|u| st.users.get(u))
                .is_some_and(|u| u.disabled);
            let mut close: Option<(u16, &'static str)> = None;
            let mut new_role = s.role;
            let mut ro = s.readonly;
            match &s.principal {
                Principal::Session { sid, user } => {
                    let live = st.sessions.get(sid).is_some_and(|x| {
                        now - x.last_seen < super::IDLE && now - x.created < super::ABSOLUTE
                    });
                    if user_disabled {
                        if !self.has(Fault::DisabledKeepsSocket) {
                            close = Some((4403, "disabled"));
                        }
                    } else if !live {
                        if !self.has(Fault::SignOutKeepsSocket) {
                            close = Some((4401, "unauthenticated"));
                        }
                    } else if !doc_alive || !owner_ok {
                        close = Some((4404, "not_found"));
                    } else {
                        match self.role_of(st, &s.doc, user) {
                            Some(r) => {
                                new_role = r;
                                ro = if r >= Role::Editor || self.has(Fault::ViewerMayWrite) {
                                    None
                                } else {
                                    Some("role")
                                };
                            }
                            None => {
                                if !self.has(Fault::RevokedGrantKeepsSocket) {
                                    close = Some((4404, "not_found"));
                                }
                            }
                        }
                    }
                }
                Principal::Token { id: tid, .. } => {
                    let ix = st.tokens.iter().position(|k| &k.id == tid);
                    let dead = ix.is_none_or(|i| {
                        st.tokens[i].revoked || st.tokens[i].expires.is_some_and(|e| e <= now)
                    });
                    if user_disabled {
                        if !self.has(Fault::DisabledKeepsSocket) {
                            close = Some((4403, "disabled"));
                        }
                    } else if dead {
                        close = Some((4401, "unauthenticated"));
                    } else if !doc_alive || !owner_ok {
                        close = Some((4404, "not_found"));
                    } else {
                        match ix.and_then(|i| self.token_role(st, i, &s.doc)) {
                            Some((r, w)) => {
                                new_role = r;
                                ro = if w || self.has(Fault::ReadTokenMayWrite) {
                                    None
                                } else {
                                    Some("token")
                                };
                            }
                            None => {
                                if !self.has(Fault::RevokedGrantKeepsSocket) {
                                    close = Some((4404, "not_found"));
                                }
                            }
                        }
                    }
                }
                Principal::Anonymous => {
                    let link = s.link.as_ref().and_then(|l| st.links.get(l));
                    let revoked = link.is_none_or(|l| l.revoked);
                    let expired = link.is_some_and(|l| l.expires.is_some_and(|e| e <= now));
                    if revoked
                        || !doc_alive
                        || !owner_ok
                        || (expired && !self.has(Fault::ExpiredLinkKeepsSocket))
                    {
                        close = Some((4404, "not_found"));
                    }
                    ro = Some("role");
                }
            }
            if close.is_none() {
                if let Some(r) = st.docs.get(&s.doc).and_then(|d| d.readonly) {
                    if ro.is_none() {
                        ro = Some(r);
                    }
                } else if matches!(ro, Some("quota_exceeded") | Some("too_large")) {
                    ro = None;
                }
            }
            let s = st.sockets.get_mut(&id).unwrap_or_else(|| unreachable!());
            if let Some((code, name)) = close {
                let _ = s.tx.send(Out::Close(code, name));
                continue;
            }
            if s.welcomed
                && (new_role != s.role || ro != s.readonly)
                && s.principal != Principal::Anonymous
            {
                s.role = new_role;
                s.readonly = ro;
                if !self.has(Fault::NoRoleMessage) {
                    let _ = s.tx.send(Out::Text(
                        json!({"type": "role", "role": new_role.name(), "readonly": ro.is_some(), "readonly_reason": ro}).to_string(),
                    ));
                }
            } else {
                s.role = new_role;
                s.readonly = ro;
            }
        }
    }
}

fn close(ws: &mut WebSocket<TcpStream>, code: u16, name: &'static str) {
    let _ = ws.close(Some(CloseFrame {
        code: CloseCode::from(code),
        reason: name.into(),
    }));
    let _ = ws.flush();
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        match ws.read() {
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
}

/// A token bucket.
struct Bucket {
    cap: f64,
    rate: f64,
    level: f64,
    at: Instant,
}

impl Bucket {
    fn new(cap: f64, rate: f64) -> Bucket {
        Bucket {
            cap,
            rate,
            level: cap,
            at: Instant::now(),
        }
    }
    fn refill(&mut self) {
        let dt = self.at.elapsed().as_secs_f64();
        self.at = Instant::now();
        self.level = (self.level + dt * self.rate).min(self.cap);
    }
    fn ready(&mut self, n: f64) -> bool {
        self.refill();
        self.level >= n.min(self.cap)
    }
    fn take(&mut self, n: f64) {
        self.level -= n.min(self.cap);
    }
}

/// Sends due presence and commits delayed rows every 20 ms.
pub(crate) fn start_ticker(stub: Arc<Stub>) {
    let weak = Arc::downgrade(&stub);
    drop(stub);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(20));
        let Some(s) = weak.upgrade() else { return };
        if !s.is_down() {
            s.presence_tick();
        }
    });
}
