//! A judge's sync client: the handshake of 08, a `diagrove-replica` replica
//! as its document, and a record of every frame it sent and every answer and
//! broadcast it received, for the oracles.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use diagrove_replica::{Op, Replica};
use loro::{LoroDoc, VersionVector};
use serde_json::{json, Value};

use crate::proto::{self, ServerBinary};
use crate::rng::Rng;
use crate::ws::{self, Closed, Dial, Dialed, Event, Refusal, Ws};

/// Where and as whom a client connects.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub via: Option<SocketAddr>,
    pub target: String,
    pub cookie: Option<String>,
    pub bearer: Option<String>,
    pub origin: Option<String>,
    pub forwarded_for: Option<String>,
}

impl Endpoint {
    pub fn dial(&self) -> Dial {
        Dial {
            host: self.host.clone(),
            port: self.port,
            via: self.via,
            target: self.target.clone(),
            cookie: self.cookie.clone(),
            bearer: self.bearer.clone(),
            origin: self.origin.clone(),
            protocols: vec![proto::SUBPROTOCOL.to_owned()],
            forwarded_for: self.forwarded_for.clone(),
        }
    }
}

/// The counters an update holds, per peer: `[start, end)`.
pub type Spans = BTreeMap<u64, (i32, i32)>;

pub fn spans(update: &[u8]) -> Spans {
    let mut out = Spans::new();
    if let Ok(m) = LoroDoc::decode_import_blob_meta(update, false) {
        for (peer, end) in m.partial_end_vv.iter() {
            let start = m.partial_start_vv.get(peer).copied().unwrap_or(0);
            if *end > start {
                out.insert(*peer, (start, *end));
            }
        }
    }
    out
}

pub fn vv(bytes: &[u8]) -> Option<VersionVector> {
    VersionVector::decode(bytes).ok()
}

/// Whether the version vector holds every counter of `s`.
pub fn holds_all(v: &VersionVector, s: &Spans) -> bool {
    s.iter()
        .all(|(p, (_, end))| v.get(p).copied().unwrap_or(0) >= *end)
}

/// Whether the version vector holds any counter of `s`.
pub fn holds_any(v: &VersionVector, s: &Spans) -> bool {
    s.iter()
        .any(|(p, (start, _))| v.get(p).copied().unwrap_or(0) > *start)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Ack(Option<u64>),
    Nack(String, Option<String>),
    Reject(String, String),
}

/// One update frame this client sent.
#[derive(Clone, Debug)]
pub struct Sent {
    pub socket: usize,
    pub seq: u32,
    pub bytes: Vec<u8>,
    pub spans: Spans,
    pub at: Instant,
    pub answer: Option<(Answer, Instant)>,
    /// Deliberately broken by the judge (C7 kinds).
    pub hostile: bool,
    /// A copy of an earlier frame, sent again on purpose.
    pub duplicate: bool,
}

#[derive(Clone, Debug)]
pub struct Received {
    pub socket: usize,
    pub at: Instant,
    pub msg: Value,
}

#[derive(Clone, Debug)]
pub struct Broadcast {
    pub socket: usize,
    pub at: Instant,
    pub log_seq: u64,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub enum ConnectError {
    Refused(Refusal),
    Failed(String),
    /// Closed before `welcome` with this code.
    Closed(Closed),
    NoWelcome(String),
}

impl ConnectError {
    pub fn describe(&self) -> String {
        match self {
            ConnectError::Refused(r) => format!("upgrade refused {}", r.describe()),
            ConnectError::Failed(e) => format!("upgrade failed: {e}"),
            ConnectError::Closed(c) => format!("closed {} {} before welcome", c.code, c.reason),
            ConnectError::NoWelcome(e) => e.clone(),
        }
    }
}

pub struct Client {
    pub name: String,
    pub ep: Endpoint,
    pub ws: Option<Ws>,
    pub replica: Option<Replica>,
    pub welcome: Option<Value>,
    /// Sockets opened so far; the current one is `sockets - 1`.
    pub sockets: usize,
    pub seq: u32,
    pub sent: Vec<Sent>,
    pub received: Vec<Received>,
    pub broadcasts: Vec<Broadcast>,
    pub closes: Vec<(usize, Closed, Instant)>,
    /// Server frames the contract does not allow (bad tags, answers to frames
    /// never sent, out of order).
    pub violations: Vec<String>,
    pub resets: usize,
    /// Changes made locally since the last reset, as spans (O6).
    pub made: Vec<Spans>,
    /// Import broadcasts in a shuffled order with duplicates (C1 fault).
    pub shuffle_imports: Option<Rng>,
    /// Do not resend after a `nack` `gap` (a case does it itself).
    pub no_resend: bool,
    /// The socket became writable again: changes held meanwhile go out at
    /// the next handshake (the caller reconnects).
    pub needs_resync: bool,
    held: Vec<Vec<u8>>,
    /// The `vv` sent with the last `hello`.
    pub last_hello_vv: Option<Vec<u8>>,
    pub client_name: String,
}

const WELCOME_WAIT: Duration = Duration::from_secs(15);

impl Client {
    pub fn new(name: &str, ep: Endpoint) -> Client {
        Client {
            name: name.to_owned(),
            ep,
            ws: None,
            replica: None,
            welcome: None,
            sockets: 0,
            seq: 0,
            sent: Vec::new(),
            received: Vec::new(),
            broadcasts: Vec::new(),
            closes: Vec::new(),
            violations: Vec::new(),
            resets: 0,
            made: Vec::new(),
            shuffle_imports: None,
            no_resend: false,
            needs_resync: false,
            held: Vec::new(),
            last_hello_vv: None,
            client_name: "diagrove-syncjudge/0.1".into(),
        }
    }

    pub fn socket(&self) -> usize {
        self.sockets.saturating_sub(1)
    }

    pub fn peer(&self) -> Option<u64> {
        self.welcome
            .as_ref()
            .and_then(|w| w.get("peer"))
            .and_then(proto::parse_peer)
    }

    pub fn readonly(&self) -> bool {
        self.welcome
            .as_ref()
            .and_then(|w| w.get("readonly"))
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    pub fn session(&self) -> Option<String> {
        self.welcome
            .as_ref()
            .and_then(|w| w.get("session"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    pub fn is_open(&self) -> bool {
        self.ws.as_ref().is_some_and(|w| !w.is_closed())
    }

    /// Opens a socket and sends `hello` with the replica's `vv` and peer (or
    /// nulls), then waits for `welcome` and the sync frame, imports it and
    /// sends what the server lacks (08 "Handshake").
    pub fn connect(&mut self) -> Result<(), ConnectError> {
        let ws = match ws::dial(&self.ep.dial()) {
            Dialed::Open(w) => *w,
            Dialed::Refused(r) => return Err(ConnectError::Refused(r)),
            Dialed::Failed(e) => return Err(ConnectError::Failed(e)),
        };
        self.ws = Some(ws);
        self.sockets += 1;
        self.seq = 0;
        self.welcome = None;
        let (vv, peer) = match &self.replica {
            Some(r) => (Some(r.version()), Some(r.peer())),
            None => (None, None),
        };
        self.last_hello_vv = vv.clone();
        let hello = proto::hello(vv.as_deref(), peer, &self.client_name);
        self.send_json(&hello);
        self.await_welcome()
    }

    /// The rest of the handshake after `hello`.
    pub fn await_welcome(&mut self) -> Result<(), ConnectError> {
        let deadline = Instant::now() + WELCOME_WAIT;
        let mut welcome: Option<Value> = None;
        let sock = self.socket();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ConnectError::NoWelcome(format!(
                    "no {} within {} s",
                    if welcome.is_some() {
                        "sync frame after welcome"
                    } else {
                        "welcome"
                    },
                    WELCOME_WAIT.as_secs()
                )));
            }
            let Some(ws) = self.ws.as_mut() else {
                return Err(ConnectError::Failed("no socket".into()));
            };
            match ws.recv(left) {
                None => continue,
                Some(Event::Closed(c)) => {
                    self.closes.push((sock, c.clone(), Instant::now()));
                    return Err(ConnectError::Closed(c));
                }
                Some(Event::Text(t)) => {
                    let Ok(v) = serde_json::from_str::<Value>(&t) else {
                        self.violations
                            .push(format!("invalid JSON from the server: {t}"));
                        continue;
                    };
                    if proto::ty(&v) == "welcome" && welcome.is_none() {
                        welcome = Some(v.clone());
                    }
                    self.received.push(Received {
                        socket: sock,
                        at: Instant::now(),
                        msg: v,
                    });
                }
                Some(Event::Binary(b)) => match proto::parse_server_binary(&b) {
                    ServerBinary::Sync(bytes) => {
                        let Some(w) = welcome.take() else {
                            self.violations
                                .push("a sync frame before welcome".to_owned());
                            continue;
                        };
                        self.on_welcome(w, &bytes)?;
                        return Ok(());
                    }
                    ServerBinary::Update { .. } => {
                        if welcome.is_none() {
                            self.violations
                                .push("an update frame before welcome".to_owned());
                        } else {
                            self.violations.push(
                                "an update frame between welcome and the sync frame".to_owned(),
                            );
                        }
                    }
                    ServerBinary::Bad(b) => self.violations.push(format!(
                        "a binary frame with tag {:?} ({} bytes)",
                        b.first(),
                        b.len()
                    )),
                },
            }
        }
    }

    fn on_welcome(&mut self, w: Value, sync: &[u8]) -> Result<(), ConnectError> {
        let peer = w.get("peer").and_then(proto::parse_peer);
        match self.replica.as_mut() {
            Some(r) => {
                if let Err(e) = r.import(sync) {
                    return Err(ConnectError::NoWelcome(format!(
                        "the sync frame does not import into the replica: {e:?}"
                    )));
                }
            }
            None => {
                // Anonymous sockets never write; the replica still needs a peer.
                let p = peer.unwrap_or(0x5eed_0000_0000_0001);
                match Replica::load(sync, p) {
                    Ok(r) => self.replica = Some(r),
                    Err(e) => {
                        return Err(ConnectError::NoWelcome(format!(
                            "the sync frame does not load as a replica: {e:?}"
                        )))
                    }
                }
            }
        }
        self.welcome = Some(w.clone());
        // Step 4: send what the server lacks.
        let server_vv = w.get("vv").and_then(Value::as_str).and_then(proto::unb64);
        if let (Some(sv), Some(r)) = (server_vv, self.replica.as_ref()) {
            let mine = vv(&r.version());
            let theirs = vv(&sv);
            if let (Some(m), Some(t)) = (mine, theirs) {
                if !t.includes_vv(&m) && !self.readonly() {
                    if let Ok(u) = r.updates_since(&sv) {
                        self.send_update(u, false, false);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn send_json(&mut self, v: &Value) -> bool {
        self.ws.as_mut().is_some_and(|w| w.send_json(v))
    }

    /// Sends an update frame with the next `seq`; returns the index in `sent`.
    pub fn send_update(&mut self, bytes: Vec<u8>, hostile: bool, duplicate: bool) -> usize {
        self.seq += 1;
        let frame = proto::client_update(self.seq, &bytes);
        if let Some(w) = self.ws.as_mut() {
            w.send_binary(frame);
        }
        self.sent.push(Sent {
            socket: self.socket(),
            seq: self.seq,
            spans: spans(&bytes),
            bytes,
            at: Instant::now(),
            answer: None,
            hostile,
            duplicate,
        });
        self.sent.len() - 1
    }

    /// Applies operations locally (one step) and sends the update. Returns
    /// whether anything was written.
    pub fn edit(&mut self, ops: Vec<Op>) -> bool {
        let Some(r) = self.replica.as_mut() else {
            return false;
        };
        let before = r.version();
        let ok = if ops.len() == 1 {
            r.apply(ops.into_iter().next().unwrap_or_else(|| unreachable!()))
                .is_ok()
        } else {
            r.transact(ops).is_ok()
        };
        if !ok {
            return false;
        }
        self.flush_local(&before)
    }

    /// Two steps whose updates go out in the wrong order (the later first):
    /// the server answers the first `nack` `gap` and the client resends.
    pub fn edit_reordered(&mut self, a: Vec<Op>, b: Vec<Op>) -> bool {
        let Some(r) = self.replica.as_mut() else {
            return false;
        };
        let v0 = r.version();
        if r.transact(a).is_err() {
            return false;
        }
        let v1 = r.version();
        if r.transact(b).is_err() {
            return self.flush_local(&v0);
        }
        let (Ok(u1), Ok(u2)) = (r.updates_since(&v0), r.updates_since(&v1)) else {
            return false;
        };
        let (s1, s2) = (spans(&u1), spans(&u2));
        if s1.is_empty() || s2.is_empty() {
            return self.flush_local(&v0);
        }
        // u1 holds both steps; send the second alone, then everything.
        self.made.push(s1);
        if self.is_open() && self.welcome.is_some() && !self.readonly() {
            self.send_update(u2, false, false);
            self.send_update(u1, false, false);
        }
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(r) = self.replica.as_mut() else {
            return false;
        };
        let before = r.version();
        if !r.can_undo() || r.undo().is_err() {
            return false;
        }
        self.flush_local(&before)
    }

    pub fn redo(&mut self) -> bool {
        let Some(r) = self.replica.as_mut() else {
            return false;
        };
        let before = r.version();
        if !r.can_redo() || r.redo().is_err() {
            return false;
        }
        self.flush_local(&before)
    }

    /// Sends the local changes made since `before`, when the socket may
    /// write; otherwise they wait for the next handshake.
    fn flush_local(&mut self, before: &[u8]) -> bool {
        let Some(r) = self.replica.as_ref() else {
            return false;
        };
        let Ok(u) = r.updates_since(before) else {
            return false;
        };
        let s = spans(&u);
        if s.is_empty() {
            return false;
        }
        self.made.push(s);
        if self.is_open() && self.welcome.is_some() && !self.readonly() {
            self.send_update(u, false, false);
        }
        true
    }

    /// Reads whatever arrives for `wait`, handling acks, nacks, rejects,
    /// broadcasts and closes.
    pub fn pump(&mut self, wait: Duration) {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let sock = self.socket();
            let Some(ws) = self.ws.as_mut() else {
                std::thread::sleep(left);
                return;
            };
            if ws.is_closed() {
                return;
            }
            let ev = ws.recv(left.max(Duration::from_millis(1)));
            match ev {
                None => {
                    if Instant::now() >= deadline {
                        self.release_held();
                        return;
                    }
                }
                Some(Event::Closed(c)) => {
                    self.closes.push((sock, c, Instant::now()));
                    self.release_held();
                    return;
                }
                Some(Event::Text(t)) => self.on_text(sock, &t),
                Some(Event::Binary(b)) => self.on_binary(sock, &b),
            }
        }
    }

    fn release_held(&mut self) {
        let mut held = std::mem::take(&mut self.held);
        if held.is_empty() {
            return;
        }
        if let Some(rng) = self.shuffle_imports.as_mut() {
            rng.shuffle(&mut held);
            if let Some(first) = held.first().cloned() {
                held.push(first);
            }
        }
        // Order should not matter for the payloads; import until nothing
        // changes, as pending updates resolve when their deps arrive.
        if let Some(r) = self.replica.as_mut() {
            for _ in 0..2 {
                for h in &held {
                    let _ = r.import(h);
                }
            }
        }
    }

    fn on_text(&mut self, sock: usize, t: &str) {
        let Ok(v) = serde_json::from_str::<Value>(t) else {
            self.violations
                .push(format!("invalid JSON from the server: {t:.200}"));
            return;
        };
        let now = Instant::now();
        match proto::ty(&v) {
            "role" => {
                let was = self.readonly();
                if let Some(w) = self.welcome.as_mut() {
                    for k in ["role", "readonly", "readonly_reason"] {
                        if let Some(x) = v.get(k) {
                            w[k] = x.clone();
                        }
                    }
                }
                if was && !self.readonly() {
                    self.needs_resync = true;
                }
            }
            "ack" | "nack" | "reject" => {
                let seq = v.get("seq").and_then(Value::as_u64).unwrap_or(0) as u32;
                let answer = match proto::ty(&v) {
                    "ack" => Answer::Ack(v.get("log_seq").and_then(Value::as_u64)),
                    "nack" => Answer::Nack(
                        v.get("code").and_then(Value::as_str).unwrap_or("").into(),
                        v.get("vv").and_then(Value::as_str).map(str::to_owned),
                    ),
                    _ => Answer::Reject(
                        v.get("code").and_then(Value::as_str).unwrap_or("").into(),
                        v.get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .into(),
                    ),
                };
                let pending_first = self
                    .sent
                    .iter()
                    .position(|s| s.socket == sock && s.answer.is_none());
                match self
                    .sent
                    .iter()
                    .position(|s| s.socket == sock && s.seq == seq)
                {
                    Some(i) if self.sent[i].answer.is_none() => {
                        if pending_first != Some(i) {
                            self.violations.push(format!(
                                "the answer to seq {seq} came before the answer to an earlier frame"
                            ));
                        }
                        self.sent[i].answer = Some((answer.clone(), now));
                        if let Answer::Nack(code, Some(vvb)) = &answer {
                            if code == "gap" && !self.no_resend {
                                self.resend_since(vvb);
                            }
                        }
                    }
                    Some(_) => self
                        .violations
                        .push(format!("a second answer to seq {seq}")),
                    None => self
                        .violations
                        .push(format!("an answer to seq {seq}, which was never sent")),
                }
            }
            _ => {}
        }
        self.received.push(Received {
            socket: sock,
            at: now,
            msg: v,
        });
    }

    /// After a `nack` `gap`: resend `updates_since(vv)`.
    pub fn resend_since(&mut self, vv_b64: &str) {
        let Some(server) = proto::unb64(vv_b64) else {
            return;
        };
        let Some(r) = self.replica.as_ref() else {
            return;
        };
        if let Ok(u) = r.updates_since(&server) {
            if !spans(&u).is_empty() {
                self.send_update(u, false, false);
            }
        }
    }

    fn on_binary(&mut self, sock: usize, b: &[u8]) {
        match proto::parse_server_binary(b) {
            ServerBinary::Update { log_seq, bytes } => {
                if let Some(prev) = self
                    .broadcasts
                    .iter()
                    .rev()
                    .find(|x| x.socket == sock)
                    .map(|x| x.log_seq)
                {
                    if log_seq <= prev {
                        self.violations.push(format!(
                            "broadcast log_seq {log_seq} after {prev}: not in log order"
                        ));
                    }
                }
                if self.shuffle_imports.is_some() {
                    self.held.push(bytes.clone());
                } else if let Some(r) = self.replica.as_mut() {
                    let _ = r.import(&bytes);
                }
                self.broadcasts.push(Broadcast {
                    socket: sock,
                    at: Instant::now(),
                    log_seq,
                    bytes,
                });
            }
            ServerBinary::Sync(_) => self
                .violations
                .push("a second sync frame on one socket".to_owned()),
            ServerBinary::Bad(b) => self.violations.push(format!(
                "a binary frame with tag {:?} ({} bytes)",
                b.first(),
                b.len()
            )),
        }
    }

    /// Pumps until every frame sent on the current socket has an answer, the
    /// socket closes, or `wait` passes. Returns whether all were answered.
    pub fn settle(&mut self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            let sock = self.socket();
            let open = self
                .sent
                .iter()
                .any(|s| s.socket == sock && s.answer.is_none());
            if !open {
                return true;
            }
            if !self.is_open() || Instant::now() >= deadline {
                return false;
            }
            self.pump(Duration::from_millis(50));
        }
    }

    /// The messages of `type` received on any socket, from index `from` of
    /// `received`.
    pub fn messages(&self, ty: &str) -> Vec<&Received> {
        self.received
            .iter()
            .filter(|r| proto::ty(&r.msg) == ty)
            .collect()
    }

    /// Waits until a message matching `f` arrives after `since`, at most `wait`.
    pub fn wait_for(
        &mut self,
        wait: Duration,
        since: Instant,
        f: impl Fn(&Value) -> bool,
    ) -> Option<(Value, Instant)> {
        let deadline = Instant::now() + wait;
        loop {
            if let Some(r) = self.received.iter().find(|r| r.at >= since && f(&r.msg)) {
                return Some((r.msg.clone(), r.at));
            }
            if Instant::now() >= deadline || !self.is_open() {
                // One last look after the socket closed.
                return self
                    .received
                    .iter()
                    .find(|r| r.at >= since && f(&r.msg))
                    .map(|r| (r.msg.clone(), r.at));
            }
            self.pump(Duration::from_millis(20));
        }
    }

    /// Waits for the socket to close; returns its close.
    pub fn wait_close(&mut self, wait: Duration) -> Option<(Closed, Instant)> {
        let deadline = Instant::now() + wait;
        let sock = self.socket();
        loop {
            if let Some((_, c, at)) = self.closes.iter().find(|(s, _, _)| *s == sock) {
                return Some((c.clone(), *at));
            }
            if Instant::now() >= deadline {
                return None;
            }
            self.ws.as_ref()?;
            self.pump(Duration::from_millis(20));
        }
    }

    /// Closes the socket cleanly (1000).
    pub fn close(&mut self) {
        if let Some(w) = self.ws.as_mut() {
            w.close();
        }
    }

    /// Cuts the connection without a close frame.
    pub fn abort(&mut self) {
        if let Some(w) = self.ws.as_mut() {
            w.abort();
        }
    }

    /// After a 4409: discard the replica and undo history (A15).
    pub fn reset(&mut self) {
        self.replica = None;
        self.welcome = None;
        self.made.clear();
        self.resets += 1;
    }

    pub fn last_close(&self) -> Option<&Closed> {
        self.closes.last().map(|(_, c, _)| c)
    }

    /// The replica's version vector.
    pub fn vv(&self) -> Option<VersionVector> {
        self.replica.as_ref().and_then(|r| vv(&r.version()))
    }

    pub fn presence(&mut self, fields: Value) -> bool {
        let mut m = json!({"type": "presence"});
        if let (Some(o), Some(f)) = (m.as_object_mut(), fields.as_object()) {
            for (k, v) in f {
                o.insert(k.clone(), v.clone());
            }
        }
        self.send_json(&m)
    }
}
