//! The task that owns one live document (08 "Persistence": one writer per document,
//! under a Postgres advisory lock). It processes the document's messages one at a
//! time: sockets joining and leaving, client updates (the order of checks of
//! "Updates, acks and nacks"), seals, whole-document saves, access re-checks,
//! compaction, the history trim and shutdown.

use super::socket::{Hello, Outbox};
use super::{ConnInfo, Who};
use crate::auth::{Principal, Via, ABSOLUTE_EXPIRY_DAYS, IDLE_EXPIRY_DAYS};
use crate::body::CONTENT_MAX;
use crate::documents::level;
use crate::error::ApiError;
use crate::AppState;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use diagrove_replica::{Limits, LiveDoc, Refusal, SCHEMA_VERSION};
use diagrove_store::{Append, Seal, SyncStorage, Time};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Compaction thresholds (08 "Persistence").
const COMPACT_ROWS: i64 = 1000;
const COMPACT_BYTES: i64 = 8 << 20;
/// A checkpoint is sealed this long after the first unsealed update (A16).
const CHECKPOINT: time::Duration = time::Duration::minutes(10);
/// History is trimmed after this long without sockets, when large.
const IDLE_TRIM: time::Duration = time::Duration::minutes(10);
const TRIM_MIN_BYTES: usize = 8 << 20;
const TICK: Duration = Duration::from_millis(50);
/// Presence goes to others at most 10 times a second per sender (08 "Presence"). 150 ms
/// apart leaves room for delivery to bunch a few messages without a reader seeing
/// more than 10 in a second.
const PRESENCE_EVERY: Duration = Duration::from_millis(150);
/// An agent that writes through the batch route stays listed this long after its
/// last batch (09 "Presence and attribution"), on the server's clock.
const AGENT_LINGER: time::Duration = time::Duration::seconds(30);

const COLOURS: [&str; 12] = [
    "#d1495b", "#edae49", "#00798c", "#30638e", "#6a4c93", "#2a9d8f", "#e76f51", "#8ab17d",
    "#b5838d", "#3d5a80", "#9b5de5", "#f15bb5",
];

/// Why a request to the task failed.
#[derive(Debug)]
pub(crate) enum Fail {
    NotFound,
    Busy,
    Internal,
    Invalid(String),
    TooLarge(String),
}

impl From<diagrove_store::Error> for Fail {
    fn from(e: diagrove_store::Error) -> Self {
        tracing::error!(error = %e, "sync storage error");
        Fail::Internal
    }
}

/// A whole-document save (`PUT /api/documents/{id}`).
#[derive(Clone)]
pub struct PutRequest {
    pub text: String,
    pub base_version: i64,
    pub principal: Principal,
}

pub enum PutOutcome {
    Saved(i64),
    Stale(i64),
}

/// A batch of the agent API (`POST /api/documents/{id}/ops`).
#[derive(Clone)]
pub struct BatchRequest {
    pub batch: crate::agent::batch::Batch,
    pub principal: Principal,
}

/// The live document as the agent routes read it (09 "Live state").
#[derive(Clone)]
pub struct LiveRead {
    pub pages: Arc<LivePages>,
    pub state: String,
}

/// The plain document and the keys of its pages, in page order.
pub struct LivePages {
    pub document: diagrove_model::Document,
    pub keys: Vec<String>,
}

impl LivePages {
    fn of(replica: &diagrove_replica::Replica) -> Arc<LivePages> {
        Arc::new(LivePages {
            document: replica.document().clone(),
            keys: replica.page_keys().map(str::to_owned).collect(),
        })
    }
}

type Reply<T> = oneshot::Sender<Result<T, Fail>>;

pub(crate) enum Msg {
    Join {
        sid: u64,
        info: ConnInfo,
        hello: Hello,
        out: Outbox,
        reply: oneshot::Sender<Result<(), (u16, &'static str)>>,
    },
    Update {
        sid: u64,
        seq: u32,
        bytes: Vec<u8>,
    },
    Leave {
        sid: u64,
    },
    Seal {
        reply: Reply<()>,
    },
    Put {
        req: Box<PutRequest>,
        reply: Reply<PutOutcome>,
    },
    /// Restoring a version (08 "Restore").
    Restore {
        from: i64,
        principal: Box<Principal>,
        reply: Reply<i64>,
    },
    /// Checked presence fields from a socket (08 "Presence").
    Presence {
        sid: u64,
        fields: serde_json::Map<String, Value>,
    },
    /// The live document, without sealing (09 "Live state").
    Read {
        reply: Reply<LiveRead>,
    },
    /// An agent batch (09 "Batch").
    Batch {
        req: Box<BatchRequest>,
        reply: oneshot::Sender<Result<Value, ApiError>>,
    },
    Recheck {
        reply: oneshot::Sender<()>,
    },
    Storage {
        reply: Reply<Value>,
    },
    Compact {
        reply: Reply<Value>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

/// The result of checking a socket's access.
enum Verdict {
    Close(u16, &'static str),
    Role {
        role: String,
        /// Read-only for the socket itself: `role` or `token`.
        readonly: Option<&'static str>,
        deadline: Option<Time>,
    },
}

struct Conn {
    info: ConnInfo,
    session: String,
    role: String,
    /// `role` or `token`, from the socket's own access.
    readonly: Option<&'static str>,
    /// What the socket was last told: read-only and the reason.
    told: (String, bool, Option<&'static str>),
    peer: Option<u64>,
    out: Outbox,
    /// When time-based access (session, token, link expiry) must be checked again.
    deadline: Option<Time>,
    /// The participant's current presence, null until the first `presence`.
    presence: Value,
    /// A presence change not yet sent to others, and when it was last sent.
    presence_dirty: bool,
    presence_at: Option<std::time::Instant>,
}

impl Conn {
    fn principal(&self) -> Option<&Principal> {
        self.info.who.principal()
    }
}

pub(crate) fn storage_json(s: &SyncStorage, sockets: usize, version: i64, unsealed: bool) -> Value {
    json!({
        "log_seq": s.log_seq,
        "snapshot_seq": s.snapshot_seq,
        "log_rows": s.log_rows,
        "log_bytes": s.log_bytes,
        "snapshot_bytes": s.snapshot_bytes,
        "trimmed": s.trimmed,
        "sockets": sockets,
        "version": version,
        "unsealed": unsealed,
    })
}

fn colour(id: &str) -> &'static str {
    use sha2::{Digest, Sha256};
    COLOURS[usize::from(Sha256::digest(id.as_bytes())[0]) % COLOURS.len()]
}

/// A token listed as a participant because it wrote through the batch route.
struct Agent {
    session: String,
    principal: Principal,
    role: String,
    presence: Value,
    /// When it leaves unless it writes again.
    until: Time,
}

struct Actor {
    state: AppState,
    id: String,
    owner_id: String,
    live: LiveDoc,
    log_seq: i64,
    snapshot_seq: i64,
    log_rows: i64,
    log_bytes: i64,
    snapshot_bytes: i64,
    trimmed: bool,
    /// The latest version and the log position it seals.
    version: i64,
    sealed_log_seq: i64,
    sealed_size: i64,
    first_unsealed: Option<Time>,
    /// (user, token) of the changes since the latest version.
    authors: BTreeSet<(Option<String>, Option<String>)>,
    /// Read-only for everyone: `quota_exceeded` or `too_large`.
    doc_readonly: Option<&'static str>,
    conns: HashMap<u64, Conn>,
    /// Agents of the batch route, by token id.
    agents: HashMap<String, Agent>,
    /// The plain document at `log_seq`, kept between reads.
    plain: Option<(i64, Arc<LivePages>)>,
    idle_since: Option<Time>,
    stopped: bool,
}

pub(crate) async fn run(
    state: AppState,
    id: String,
    mut rx: mpsc::UnboundedReceiver<Msg>,
    me: mpsc::UnboundedSender<Msg>,
) {
    let mut actor = match Actor::load(&state, &id).await {
        Ok(a) => a,
        Err(f) => {
            state.sync.remove(&id, &me);
            rx.close();
            while let Ok(m) = rx.try_recv() {
                refuse(m, &f);
            }
            return;
        }
    };
    let mut tick = tokio::time::interval(TICK);
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Some(m) => actor.handle(m).await,
                None => break,
            },
            _ = tick.tick() => actor.tick().await,
        }
        if actor.stopped {
            break;
        }
    }
    state.sync.remove(&id, &me);
    rx.close();
    // Requests that arrive now are dropped; their senders start a new task.
    while let Ok(m) = rx.try_recv() {
        drop(m);
    }
    if let Ok(locks) = state.sync.locks(&state).await {
        if let Err(e) = locks.unlock(&id).await {
            tracing::error!(error = %e, "releasing a document lock");
        }
    }
}

fn refuse(m: Msg, f: &Fail) {
    let close = match f {
        Fail::NotFound => (4404, "not_found"),
        _ => (4503, "busy"),
    };
    let again = || match f {
        Fail::NotFound => Fail::NotFound,
        Fail::Busy => Fail::Busy,
        _ => Fail::Internal,
    };
    match m {
        Msg::Join { reply, .. } => {
            let _ = reply.send(Err(close));
        }
        Msg::Seal { reply } => {
            let _ = reply.send(Err(again()));
        }
        Msg::Put { reply, .. } => {
            let _ = reply.send(Err(again()));
        }
        Msg::Restore { reply, .. } => {
            let _ = reply.send(Err(again()));
        }
        Msg::Storage { reply } | Msg::Compact { reply } => {
            let _ = reply.send(Err(again()));
        }
        Msg::Read { reply } => {
            let _ = reply.send(Err(again()));
        }
        Msg::Batch { reply, .. } => {
            let _ = reply.send(Err(super::fail(again())));
        }
        Msg::Recheck { reply } | Msg::Shutdown { reply } => {
            let _ = reply.send(());
        }
        Msg::Update { .. } | Msg::Leave { .. } | Msg::Presence { .. } => {}
    }
}

/// A fresh peer id issued for the document (08 "Peers"): random, not 0 and not
/// `u64::MAX`, unique per document.
async fn issue_peer(
    state: &AppState,
    id: &str,
    user: Option<&str>,
    token: Option<&str>,
    how: &str,
) -> Result<u64, Fail> {
    loop {
        let b = crate::crypto::random_bytes(8);
        let peer = u64::from_be_bytes(b.try_into().expect("8 bytes"));
        if peer == 0 || peer == u64::MAX {
            continue;
        }
        if state
            .store
            .issue_peer(id, peer, user, token, how, state.clock.now())
            .await?
        {
            return Ok(peer);
        }
    }
}

fn limits() -> Limits {
    Limits::default()
}

impl Actor {
    async fn load(state: &AppState, id: &str) -> Result<Actor, Fail> {
        let locks = state.sync.locks(state).await?;
        if !locks.try_lock(id).await? {
            return Err(Fail::Busy);
        }
        match Self::load_locked(state, id).await {
            Ok(a) => Ok(a),
            Err(f) => {
                let _ = locks.unlock(id).await;
                Err(f)
            }
        }
    }

    async fn load_locked(state: &AppState, id: &str) -> Result<Actor, Fail> {
        let store = &state.store;
        let doc = store.document(id).await?.ok_or(Fail::NotFound)?;
        let now = state.clock.now();
        if store.doc_state(id).await?.is_none() {
            // Built once from the latest version (08 "Whole-document saves").
            let (text, _) = store.document_content(id).await?.ok_or(Fail::NotFound)?;
            // A version saved before sync that does not import (the HTTP check is looser
            // than the importer) starts an empty live state; its text stays in history.
            let document = match diagrove_compat_drawio::import(text.as_bytes()) {
                Ok(r) => r.document,
                Err(e) => {
                    tracing::warn!(error = %e, "the latest version does not import");
                    diagrove_model::Document::default()
                }
            };
            let peer = issue_peer(state, id, Some(&doc.owner_id), None, "import").await?;
            let (live, _) = LiveDoc::from_document(&document, peer).map_err(|e| {
                tracing::error!(error = %e, "building the live state");
                Fail::Internal
            })?;
            store
                .create_doc_state(
                    id,
                    &live.snapshot(),
                    &live.version(),
                    SCHEMA_VERSION as i32,
                    now,
                )
                .await?;
        }
        let st = store.doc_state(id).await?.ok_or(Fail::NotFound)?;
        let mut snapshot = st.snapshot;
        if i64::from(st.schema) < SCHEMA_VERSION {
            // Migrated by the server under the lock before any client sees it (03 DM4).
            let peer = issue_peer(state, id, Some(&doc.owner_id), None, "migrate").await?;
            snapshot = diagrove_replica::migrate(&snapshot, peer).map_err(|e| {
                tracing::error!(error = %e, "migrating a stored state");
                Fail::Internal
            })?;
        }
        let mut live = LiveDoc::load(&snapshot).map_err(|e| {
            tracing::error!(error = %e, "loading a stored state");
            Fail::Internal
        })?;
        let mut authors = BTreeSet::new();
        let mut log_seq = st.log_seq;
        let (mut rows, mut bytes) = (0, 0);
        for row in store.log_after(id, st.log_seq).await? {
            live.import_trusted(&row.bytes).map_err(|e| {
                tracing::error!(error = %e, "replaying the update log");
                Fail::Internal
            })?;
            log_seq = row.log_seq;
            rows += 1;
            bytes += row.bytes.len() as i64;
            authors.insert((row.user_id, row.token_id));
        }
        let mut snapshot_seq = st.log_seq;
        let snapshot_bytes = snapshot.len() as i64;
        if i64::from(st.schema) < SCHEMA_VERSION {
            store
                .compact(
                    id,
                    &live.snapshot(),
                    log_seq,
                    &live.version(),
                    None,
                    SCHEMA_VERSION as i32,
                    now,
                )
                .await?;
            snapshot_seq = log_seq;
            rows = 0;
            bytes = 0;
        }
        let mark = store.latest_version(id).await?.ok_or(Fail::NotFound)?;
        let sealed_log_seq = mark.log_seq.unwrap_or(0);
        let mut actor = Actor {
            state: state.clone(),
            id: id.to_owned(),
            owner_id: doc.owner_id,
            trimmed: st.trimmed || live.is_trimmed(),
            live,
            log_seq,
            snapshot_seq,
            log_rows: rows,
            log_bytes: bytes,
            snapshot_bytes,
            version: mark.version,
            sealed_log_seq,
            sealed_size: mark.size,
            first_unsealed: (log_seq > sealed_log_seq).then_some(now),
            authors,
            doc_readonly: None,
            conns: HashMap::new(),
            agents: HashMap::new(),
            plain: None,
            idle_since: Some(now),
            stopped: false,
        };
        actor.update_readonly().await;
        Ok(actor)
    }

    fn state_bytes(&self) -> u64 {
        (self.snapshot_bytes + self.log_bytes).max(0) as u64
    }

    async fn handle(&mut self, m: Msg) {
        match m {
            Msg::Join {
                sid,
                info,
                hello,
                out,
                reply,
            } => {
                let r = self.join(sid, info, hello, out).await;
                let _ = reply.send(r);
            }
            Msg::Update { sid, seq, bytes } => self.update(sid, seq, bytes).await,
            Msg::Leave { sid } => {
                if self.take_conn(sid).is_some() {
                    self.after_leave().await;
                }
            }
            Msg::Seal { reply } => {
                let r = self.seal().await;
                let _ = reply.send(r);
            }
            Msg::Put { req, reply } => {
                let r = self.put(*req).await;
                let _ = reply.send(r);
            }
            Msg::Restore {
                from,
                principal,
                reply,
            } => {
                let r = self.restore(from, *principal).await;
                let _ = reply.send(r);
            }
            Msg::Presence { sid, fields } => self.presence(sid, fields),
            Msg::Read { reply } => {
                let _ = reply.send(Ok(self.read()));
            }
            Msg::Batch { req, reply } => {
                let r = self.batch(*req).await;
                let _ = reply.send(r);
            }
            Msg::Recheck { reply } => {
                self.recheck(None).await;
                self.update_readonly().await;
                self.time_rules().await;
                let _ = reply.send(());
            }
            Msg::Storage { reply } => {
                let r = self.storage().await;
                let _ = reply.send(r);
            }
            Msg::Compact { reply } => {
                let r = self.compact_now().await;
                let _ = reply.send(r);
            }
            Msg::Shutdown { reply } => {
                self.shutdown().await;
                let _ = reply.send(());
            }
        }
    }

    /// Checks a socket's access now.
    async fn evaluate(&self, info: &mut ConnInfo) -> Result<Verdict, Fail> {
        let store = &self.state.store;
        let now = self.state.clock.now();
        let mut deadline: Option<Time> = None;
        let earliest = |d: &mut Option<Time>, t: Time| {
            *d = Some(d.map_or(t, |x| x.min(t)));
        };
        if let Who::Person(p) = &mut info.who {
            let Some(user) = store.user(&p.user.id).await? else {
                return Ok(Verdict::Close(4403, "disabled"));
            };
            if user.disabled() {
                return Ok(Verdict::Close(4403, "disabled"));
            }
            p.user = user;
            match &p.via {
                Via::Session { id_hash, .. } => {
                    let Some(s) = store.session(id_hash).await? else {
                        return Ok(Verdict::Close(4401, "unauthenticated"));
                    };
                    let idle = s.last_seen_at + time::Duration::days(IDLE_EXPIRY_DAYS);
                    let absolute = s.created_at + time::Duration::days(ABSOLUTE_EXPIRY_DAYS);
                    if idle <= now || absolute <= now {
                        return Ok(Verdict::Close(4401, "unauthenticated"));
                    }
                    earliest(&mut deadline, idle.min(absolute));
                }
                Via::Token(t) => {
                    let Some(t) = store.token_by_id(&t.id).await? else {
                        return Ok(Verdict::Close(4401, "unauthenticated"));
                    };
                    if t.revoked_at.is_some() || t.expires_at.is_some_and(|e| e <= now) {
                        return Ok(Verdict::Close(4401, "unauthenticated"));
                    }
                    if let Some(e) = t.expires_at {
                        earliest(&mut deadline, e);
                    }
                    p.via = Via::Token(t);
                }
            }
        }
        if let Some(link) = &info.link {
            let signed_in = info.who.principal().is_some();
            return match crate::documents::live_view_link(&self.state, link, signed_in).await {
                Ok((l, d)) if d.id == self.id => {
                    if let Some(e) = l.expires_at {
                        earliest(&mut deadline, e);
                    }
                    Ok(Verdict::Role {
                        role: "viewer".into(),
                        readonly: Some("role"),
                        deadline,
                    })
                }
                Ok(_) => Ok(Verdict::Close(4404, "not_found")),
                Err(e) if e.status.is_client_error() => Ok(Verdict::Close(4404, "not_found")),
                Err(_) => Err(Fail::Internal),
            };
        }
        let Who::Person(p) = &info.who else {
            return Ok(Verdict::Close(4404, "not_found"));
        };
        match crate::documents::access(&self.state, p, &self.id).await {
            Ok(a) => {
                let readonly = if p.token().is_some() {
                    (p.read_only() || level(&a.role) < 2).then_some("token")
                } else {
                    (level(&a.role) < 2).then_some("role")
                };
                Ok(Verdict::Role {
                    role: a.role,
                    readonly,
                    deadline,
                })
            }
            Err(e) if e.status.is_client_error() => Ok(Verdict::Close(4404, "not_found")),
            Err(_) => Err(Fail::Internal),
        }
    }

    fn effective(&self, readonly: Option<&'static str>) -> Option<&'static str> {
        readonly.or(self.doc_readonly)
    }

    fn participant(conn: &Conn) -> Value {
        let Some(p) = conn.principal() else {
            return Value::Null;
        };
        let token = p.token();
        json!({
            "session": conn.session,
            "kind": if token.is_some() { "agent" } else { "person" },
            "user": {"id": p.user.id, "name": p.user.name},
            "token": token.map(|t| json!({"id": t.id, "name": t.name})),
            "colour": colour(token.map_or(&p.user.id, |t| &t.id)),
            "role": conn.role,
            "presence": conn.presence,
        })
    }

    async fn join(
        &mut self,
        sid: u64,
        mut info: ConnInfo,
        hello: Hello,
        out: Outbox,
    ) -> Result<(), (u16, &'static str)> {
        let (role, readonly, deadline) = match self.evaluate(&mut info).await {
            Ok(Verdict::Close(code, name)) => return Err((code, name)),
            Ok(Verdict::Role {
                role,
                readonly,
                deadline,
            }) => (role, readonly, deadline),
            Err(_) => return Err((4503, "busy")),
        };
        // The peer (08 "Peers").
        let peer = match (&info.who, hello.peer) {
            (Who::Anonymous, None) => None,
            (Who::Anonymous, Some(_)) => return Err((4409, "peer")),
            (Who::Person(p), Some(peer)) => {
                let row = self
                    .state
                    .store
                    .peer(&self.id, peer)
                    .await
                    .map_err(|_| (4503, "busy"))?;
                let ok = row.is_some_and(|r| {
                    !r.retired
                        && r.user_id.as_deref() == Some(p.user.id.as_str())
                        && r.token_id.as_deref() == p.token_id()
                });
                if !ok {
                    return Err((4409, "peer"));
                }
                Some(peer)
            }
            (Who::Person(p), None) => Some(
                issue_peer(
                    &self.state,
                    &self.id,
                    Some(&p.user.id),
                    p.token_id(),
                    "sync",
                )
                .await
                .map_err(|_| (4503, "busy"))?,
            ),
        };
        // The catch-up.
        let catch_up = match &hello.vv {
            Some(vv) => self.live.updates_since(vv).ok_or((4409, "reset"))?,
            None => self.live.snapshot(),
        };
        // The quota is checked at each new socket.
        self.update_readonly().await;
        let session = crate::crypto::random_b64(12);
        let mut conn = Conn {
            info,
            session,
            told: (role.clone(), false, None),
            role,
            readonly,
            peer,
            out,
            deadline,
            presence: Value::Null,
            presence_dirty: false,
            presence_at: None,
        };
        let reason = self.effective(conn.readonly);
        conn.told = (conn.role.clone(), reason.is_some(), reason);
        let me = Self::participant(&conn);
        let participants: Vec<Value> = self
            .conns
            .values()
            .map(Self::participant)
            .filter(|v| !v.is_null())
            .chain(self.agents.values().map(Self::agent_participant))
            .collect();
        let l = limits();
        let welcome = json!({
            "type": "welcome",
            "protocol": 1,
            "crdt": "loro-1",
            "schema": self.live.schema_version(),
            "session": conn.session,
            "peer": conn.peer.map(|p| p.to_string()),
            "role": conn.role,
            "readonly": reason.is_some(),
            "readonly_reason": reason,
            "version": self.version,
            "log_seq": self.log_seq,
            "vv": STANDARD.encode(self.live.version()),
            "me": me,
            "participants": participants,
            "limits": {
                "update_bytes": super::socket::UPDATE_BYTES,
                "text_bytes": super::socket::TEXT_BYTES,
                "updates_per_second": 30,
                "presence_per_second": 20,
                "elements": l.elements,
                "grace_seconds": 10,
            },
        });
        conn.out.json(&welcome);
        let mut frame = Vec::with_capacity(catch_up.len() + 1);
        frame.push(0x02);
        frame.extend_from_slice(&catch_up);
        conn.out.binary(frame);
        let joined = Self::participant(&conn);
        self.conns.insert(sid, conn);
        self.idle_since = None;
        if !joined.is_null() {
            self.others(sid, &json!({"type": "join", "participant": joined}));
        }
        Ok(())
    }

    fn agent_participant(a: &Agent) -> Value {
        let p = &a.principal;
        let token = p.token();
        json!({
            "session": a.session,
            "kind": "agent",
            "user": {"id": p.user.id, "name": p.user.name},
            "token": token.map(|t| json!({"id": t.id, "name": t.name})),
            "colour": colour(token.map_or(&p.user.id, |t| &t.id)),
            "role": a.role,
            "presence": a.presence,
        })
    }

    fn everyone(&self, v: &Value) {
        for c in self.conns.values() {
            c.out.json(v);
        }
    }

    /// Lists the token of a batch as a participant (09 "Presence and attribution"):
    /// `join` on its first batch, its `presence` with the selection of what the batch
    /// changed, and `leave` 30 s after its last.
    fn agent_wrote(&mut self, p: &Principal, role: &str, selection: Option<(String, Vec<String>)>) {
        let Some(token) = p.token_id() else {
            return;
        };
        let until = self.state.clock.now() + AGENT_LINGER;
        let presence = json!({
            "selection": selection.map(|(page, ids)| json!({"page": page, "ids": ids})),
        });
        let joined = if let Some(a) = self.agents.get_mut(token) {
            a.until = until;
            a.presence = presence;
            a.principal = p.clone();
            a.role = role.to_owned();
            None
        } else {
            let a = Agent {
                session: crate::crypto::random_b64(12),
                principal: p.clone(),
                role: role.to_owned(),
                presence,
                until,
            };
            let v = Self::agent_participant(&a);
            self.agents.insert(token.to_owned(), a);
            Some(v)
        };
        let a = &self.agents[token];
        match joined {
            // The participant entry carries the presence.
            Some(v) => self.everyone(&json!({"type": "join", "participant": v})),
            None => self.everyone(
                &json!({"type": "presence", "session": a.session, "presence": a.presence}),
            ),
        }
    }

    /// Agents whose 30 s passed leave.
    fn agents_leave(&mut self, now: Time) {
        let gone: Vec<String> = self
            .agents
            .iter()
            .filter(|(_, a)| a.until <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for k in gone {
            if let Some(a) = self.agents.remove(&k) {
                self.everyone(&json!({"type": "leave", "session": a.session}));
            }
        }
    }

    /// The opaque `<state>` of the agent routes: it changes with every accepted
    /// update and is equal for equal live states of the document.
    fn state_tag(&self) -> String {
        format!("s{}", self.log_seq)
    }

    fn read(&mut self) -> LiveRead {
        let pages = match &self.plain {
            Some((seq, d)) if *seq == self.log_seq => d.clone(),
            _ => {
                let d = LivePages::of(&self.live.replica(0));
                self.plain = Some((self.log_seq, d.clone()));
                d
            }
        };
        LiveRead {
            pages,
            state: self.state_tag(),
        }
    }

    /// An agent batch (09 "Batch"): the operations applied to a copy of the live
    /// state under a fresh peer issued to the caller, checked like any update (V1 to
    /// V7), stored, imported and broadcast as one update.
    async fn batch(&mut self, req: BatchRequest) -> Result<Value, ApiError> {
        let p = &req.principal;
        // The caller's role now: the route checked it before the request queued.
        let role = match crate::documents::access(&self.state, p, &self.id).await {
            Ok(a) if a.level() >= 2 => a.role,
            Ok(_) => return Err(ApiError::forbidden("your role does not allow editing")),
            Err(e) => return Err(e),
        };
        self.update_readonly().await;
        if let Some(r) = self.doc_readonly {
            return Err(ApiError::forbidden(format!(
                "the document is read-only for everyone ({r})"
            )));
        }
        if req
            .batch
            .if_state
            .as_ref()
            .is_some_and(|s| *s != self.state_tag())
        {
            return Err(ApiError::conflict("the document changed since that state")
                .with(json!({"state": self.state_tag()})));
        }
        let peer = issue_peer(
            &self.state,
            &self.id,
            Some(&p.user.id),
            p.token_id(),
            "save",
        )
        .await
        .map_err(super::fail)?;
        let before = self.live.version();
        let mut replica = self.live.replica(peer);
        let applied = crate::agent::batch::run(&mut replica, req.batch.ops)?;
        if replica.version() == before {
            // Nothing was written: no log row, no broadcast, the same state.
            return Ok(applied.json(&self.state_tag()));
        }
        let update = replica.updates_since(&before).map_err(|e| {
            tracing::error!(error = %e, "exporting a batch");
            ApiError::internal()
        })?;
        let l = limits();
        let state_bytes = self.state_bytes();
        let added = match self.live.check(&update, peer, &l, state_bytes) {
            Ok(c) => c.added,
            Err(Refusal::TooLarge(m)) => return Err(ApiError::too_large(m)),
            // Text sizes are limits of 08 "Limits" too.
            Err(r @ Refusal::Invalid { rule: "V6", .. }) => {
                return Err(ApiError::too_large(r.to_string()))
            }
            Err(r) => {
                tracing::error!(refusal = %r, "a batch made an update the validator refuses");
                return Err(ApiError::invalid(r.to_string()));
            }
        };
        if !added {
            // Nothing changed: no log row, no broadcast, the same state.
            return Ok(applied.json(&self.state_tag()));
        }
        // A result that would make the document read-only at its next seal (08
        // "Limits": the sealed text over the save cap, the owner over the quota).
        let text = diagrove_compat_drawio::export(replica.document());
        if text.len() > CONTENT_MAX {
            return Err(ApiError::too_large(format!(
                "the document would be {} bytes as .drawio text, over {CONTENT_MAX}",
                text.len()
            )));
        }
        let keep = self.state.config.history_versions;
        let freed = self.state.store.history_trim_bytes(&self.id, keep).await?;
        let usage = self.state.store.usage(&self.owner_id).await?;
        if usage.bytes + (text.len() as i64 - freed).max(0) > self.state.config.quota_bytes {
            return Err(ApiError::quota("storage quota exceeded"));
        }
        let log_seq = self.log_seq + 1;
        let now = self.state.clock.now();
        self.state
            .store
            .append_update(Append {
                document_id: &self.id,
                log_seq,
                bytes: &update,
                peer,
                user_id: Some(&p.user.id),
                token_id: p.token_id(),
                now,
            })
            .await?;
        if let Err(e) = self.live.accept(&update) {
            tracing::error!(error = %e, "importing a batch");
        }
        self.log_seq = log_seq;
        self.log_rows += 1;
        self.log_bytes += update.len() as i64;
        self.authors
            .insert((Some(p.user.id.clone()), p.token_id().map(str::to_owned)));
        self.first_unsealed.get_or_insert(now);
        if self.conns.is_empty() {
            // With no socket open the task stays until the checkpoint has sealed this
            // edit (08 "Version history": `auto`), then stops as an idle one does.
            self.idle_since = Some(now);
        }
        self.plain = Some((log_seq, LivePages::of(&replica)));
        self.broadcast(None, log_seq, &update);
        let answer = applied.json(&self.state_tag());
        self.agent_wrote(p, &role, applied.selection);
        if self.log_rows >= COMPACT_ROWS || self.log_bytes >= COMPACT_BYTES {
            if let Err(f) = self.compact().await {
                tracing::error!(?f, "compaction");
            }
        }
        Ok(answer)
    }

    /// Sends `v` to every socket but `sid`.
    fn others(&self, sid: u64, v: &Value) {
        for (s, c) in &self.conns {
            if *s != sid {
                c.out.json(v);
            }
        }
    }

    /// Removes a socket; others are told a participant left (08 "Presence").
    fn take_conn(&mut self, sid: u64) -> Option<Conn> {
        let conn = self.conns.remove(&sid)?;
        if conn.principal().is_some() {
            self.others(sid, &json!({"type": "leave", "session": conn.session}));
        }
        Some(conn)
    }

    /// A participant's presence fields: absent unchanged, null cleared. Others get the
    /// whole presence, at most every 100 ms per sender (the latest wins).
    fn presence(&mut self, sid: u64, fields: serde_json::Map<String, Value>) {
        let Some(c) = self.conns.get_mut(&sid) else {
            return;
        };
        if c.principal().is_none() {
            return;
        }
        if !c.presence.is_object() {
            c.presence = json!({});
        }
        for (k, v) in fields {
            c.presence[k] = v;
        }
        c.presence_dirty = true;
        self.flush_presence(false);
    }

    /// Sends pending presence that is due (all of it with `all`).
    fn flush_presence(&mut self, all: bool) {
        let now = std::time::Instant::now();
        let mut due = Vec::new();
        for (sid, c) in &mut self.conns {
            let ready = c
                .presence_at
                .is_none_or(|t| now.duration_since(t) >= PRESENCE_EVERY);
            if c.presence_dirty && (ready || all) {
                c.presence_dirty = false;
                c.presence_at = Some(now);
                due.push((
                    *sid,
                    json!({"type": "presence", "session": c.session, "presence": c.presence}),
                ));
            }
        }
        for (sid, v) in due {
            self.others(sid, &v);
        }
    }

    fn send_to(&self, sid: u64, v: Value) {
        if let Some(c) = self.conns.get(&sid) {
            c.out.json(&v);
        }
    }

    /// `reject`, the close with 4409 `reset`, and the retired peer (A15).
    async fn reject(&mut self, sid: u64, seq: u32, code: &str, message: String) {
        let Some(conn) = self.take_conn(sid) else {
            return;
        };
        // Retired before the `reject` leaves (08 "Durable before acknowledged"): a
        // server killed right after the frame still refuses the peer on restart.
        if let Some(peer) = conn.peer {
            if let Err(e) = self.state.store.retire_peer(&self.id, peer).await {
                tracing::error!(error = %e, "retiring a peer");
            }
        }
        conn.out.json(&json!({
            "type": "reject", "seq": seq, "code": code, "message": message,
        }));
        conn.out.close(4409, "reset");
        self.after_leave().await;
    }

    async fn update(&mut self, sid: u64, seq: u32, bytes: Vec<u8>) {
        let Some(conn) = self.conns.get(&sid) else {
            return;
        };
        // 2. Read-only.
        if conn.readonly.is_some() || conn.peer.is_none() {
            let m = "this connection may not write".to_owned();
            return self.reject(sid, seq, "forbidden", m).await;
        }
        if let Some(r) = self.doc_readonly {
            let m = "the document is read-only for everyone".to_owned();
            return self.reject(sid, seq, r, m).await;
        }
        let peer = conn.peer.expect("checked");
        let who = conn
            .principal()
            .map(|p| (p.user.id.clone(), p.token_id().map(str::to_owned)));
        // 3 to 7.
        let state_bytes = self.state_bytes();
        let checked = self.live.check(&bytes, peer, &limits(), state_bytes);
        let checked = match checked {
            Ok(c) => c,
            Err(Refusal::Gap) => {
                let vv = STANDARD.encode(self.live.version());
                return self.send_to(
                    sid,
                    json!({"type": "nack", "seq": seq, "code": "gap", "vv": vv}),
                );
            }
            Err(r) => {
                let code = match &r {
                    Refusal::Peer(_) => "peer",
                    Refusal::TooLarge(_) => "too_large",
                    _ => "invalid",
                };
                return self.reject(sid, seq, code, r.to_string()).await;
            }
        };
        if !checked.added {
            return self.send_to(sid, json!({"type": "ack", "seq": seq, "log_seq": null}));
        }
        let log_seq = self.log_seq + 1;
        let now = self.state.clock.now();
        let (user, token) = who.unzip();
        let token = token.flatten();
        let stored = self
            .state
            .store
            .append_update(Append {
                document_id: &self.id,
                log_seq,
                bytes: &bytes,
                peer,
                user_id: user.as_deref(),
                token_id: token.as_deref(),
                now,
            })
            .await;
        if let Err(e) = stored {
            tracing::error!(error = %e, "logging an update");
            if let Some(c) = self.take_conn(sid) {
                c.out.close(4503, "busy");
            }
            return;
        }
        if let Err(e) = self.live.accept(&bytes) {
            tracing::error!(error = %e, "importing an accepted update");
        }
        self.log_seq = log_seq;
        self.log_rows += 1;
        self.log_bytes += bytes.len() as i64;
        self.authors.insert((user, token));
        self.first_unsealed.get_or_insert(now);
        self.send_to(sid, json!({"type": "ack", "seq": seq, "log_seq": log_seq}));
        self.broadcast(Some(sid), log_seq, &bytes);
        if self.log_rows >= COMPACT_ROWS || self.log_bytes >= COMPACT_BYTES {
            if let Err(f) = self.compact().await {
                tracing::error!(?f, "compaction");
            }
        }
    }

    fn broadcast(&self, except: Option<u64>, log_seq: i64, bytes: &[u8]) {
        let mut frame = Vec::with_capacity(bytes.len() + 9);
        frame.push(0x01);
        frame.extend_from_slice(&(log_seq as u64).to_be_bytes());
        frame.extend_from_slice(bytes);
        for (sid, c) in &self.conns {
            if Some(*sid) != except {
                c.out.binary(frame.clone());
            }
        }
    }

    fn authors_json(&self) -> Value {
        Value::Array(
            self.authors
                .iter()
                .map(|(u, t)| json!({"user": u, "token": t, "agent": t.is_some()}))
                .collect(),
        )
    }

    /// Seals the live state into a version of kind `auto` if any update was accepted
    /// since the latest version.
    async fn seal(&mut self) -> Result<(), Fail> {
        if self.log_seq <= self.sealed_log_seq {
            return Ok(());
        }
        let text = diagrove_compat_drawio::export(&self.live.document());
        let readers: Vec<_> = self.authors.iter().cloned().collect();
        let v = self
            .state
            .store
            .seal_version(
                Seal {
                    document_id: &self.id,
                    content: &text,
                    images: &crate::images::refs(&text),
                    readers: &readers,
                    kind: "auto",
                    restored_from: None,
                    log_seq: self.log_seq,
                    vv: &self.live.version(),
                    authors: self.authors_json(),
                    author_id: None,
                    token_id: None,
                    now: self.state.clock.now(),
                    keep: self.state.config.history_versions,
                },
                None,
            )
            .await?
            .ok_or(Fail::NotFound)?;
        self.sealed(v, text.len() as i64).await;
        Ok(())
    }

    async fn sealed(&mut self, version: i64, size: i64) {
        self.version = version;
        self.sealed_log_seq = self.log_seq;
        self.sealed_size = size;
        self.authors.clear();
        self.first_unsealed = None;
        self.update_readonly().await;
    }

    /// The document's read-only state for everyone (08 "Limits"): its sealed text
    /// over the save cap, or its owner over the byte quota. Sockets are told of a
    /// change.
    async fn update_readonly(&mut self) {
        let over_quota = match self.state.store.usage(&self.owner_id).await {
            Ok(u) => u.bytes > self.state.config.quota_bytes,
            Err(e) => {
                tracing::error!(error = %e, "reading a quota");
                self.doc_readonly == Some("quota_exceeded")
            }
        };
        self.doc_readonly = if self.sealed_size > CONTENT_MAX as i64 {
            Some("too_large")
        } else if over_quota {
            Some("quota_exceeded")
        } else {
            None
        };
        self.tell_roles();
    }

    /// Sends `role` to every socket whose role or read-only state changed.
    fn tell_roles(&mut self) {
        let doc_readonly = self.doc_readonly;
        for c in self.conns.values_mut() {
            let reason = c.readonly.or(doc_readonly);
            let now = (c.role.clone(), reason.is_some(), reason);
            if now != c.told {
                c.out.json(&json!({
                    "type": "role",
                    "role": c.role,
                    "readonly": reason.is_some(),
                    "readonly_reason": reason,
                }));
                c.told = now;
            }
        }
    }

    /// Re-checks access of every socket (or of those whose deadline passed).
    async fn recheck(&mut self, due: Option<Time>) {
        let sids: Vec<u64> = self
            .conns
            .iter()
            .filter(|(_, c)| due.is_none_or(|now| c.deadline.is_some_and(|d| d <= now)))
            .map(|(s, _)| *s)
            .collect();
        let mut closed = false;
        for sid in sids {
            let Some(mut info) = self.conns.get(&sid).map(|c| c.info.clone()) else {
                continue;
            };
            match self.evaluate(&mut info).await {
                Ok(Verdict::Close(code, name)) => {
                    if let Some(c) = self.take_conn(sid) {
                        c.out.close(code, name);
                        closed = true;
                    }
                }
                Ok(Verdict::Role {
                    role,
                    readonly,
                    deadline,
                }) => {
                    if let Some(c) = self.conns.get_mut(&sid) {
                        c.info = info;
                        c.role = role;
                        c.readonly = readonly;
                        c.deadline = deadline;
                    }
                }
                Err(_) => {}
            }
        }
        self.tell_roles();
        if closed && self.conns.is_empty() {
            self.after_leave().await;
        }
    }

    /// Rules on the server's clock: expiry deadlines, the checkpoint, the idle trim.
    async fn time_rules(&mut self) {
        let now = self.state.clock.now();
        self.agents_leave(now);
        if self
            .conns
            .values()
            .any(|c| c.deadline.is_some_and(|d| d <= now))
        {
            self.recheck(Some(now)).await;
        }
        if self.first_unsealed.is_some_and(|t| t + CHECKPOINT <= now) {
            if let Err(f) = self.seal().await {
                tracing::error!(?f, "checkpoint");
                if matches!(f, Fail::NotFound) {
                    self.stop_all(4404, "not_found");
                }
            }
        }
        if self.conns.is_empty() && self.idle_since.is_some_and(|t| t + IDLE_TRIM <= now) {
            if let Err(f) = self.trim(false).await {
                tracing::error!(?f, "history trim");
            }
            self.stopped = true;
        }
    }

    async fn tick(&mut self) {
        self.flush_presence(false);
        self.time_rules().await;
    }

    fn stop_all(&mut self, code: u16, name: &'static str) {
        for (_, c) in self.conns.drain() {
            c.out.close(code, name);
        }
        self.stopped = true;
    }

    /// The last socket left: seal, then compact (08 "Version history", "Persistence").
    async fn after_leave(&mut self) {
        if !self.conns.is_empty() {
            return;
        }
        self.idle_since = Some(self.state.clock.now());
        match self.seal().await {
            Err(Fail::NotFound) => {
                self.stopped = true;
                return;
            }
            Err(f) => tracing::error!(?f, "sealing after the last socket"),
            Ok(()) => {}
        }
        if let Err(f) = self.compact().await {
            tracing::error!(?f, "compaction after the last socket");
        }
    }

    /// Writes a full snapshot and deletes the log rows it includes.
    async fn compact(&mut self) -> Result<(), Fail> {
        if self.log_rows == 0 {
            return Ok(());
        }
        let snapshot = self.live.snapshot();
        self.state
            .store
            .compact(
                &self.id,
                &snapshot,
                self.log_seq,
                &self.live.version(),
                None,
                SCHEMA_VERSION as i32,
                self.state.clock.now(),
            )
            .await?;
        self.snapshot_seq = self.log_seq;
        self.log_rows = 0;
        self.log_bytes = 0;
        self.snapshot_bytes = snapshot.len() as i64;
        Ok(())
    }

    /// The history trim (08 "Persistence"): with no socket open, a full snapshot over
    /// 8 MiB and more than four times a shallow one is replaced by the shallow one.
    /// `now` (the test compact route) waives the 10 minutes without sockets, open
    /// sockets included (fifth amendment).
    async fn trim(&mut self, now: bool) -> Result<(), Fail> {
        if !now && !self.conns.is_empty() {
            return Ok(());
        }
        self.compact().await?;
        let full = self.snapshot_bytes as usize;
        if full <= TRIM_MIN_BYTES {
            return Ok(());
        }
        let shallow = self.live.shallow_snapshot();
        if full <= 4 * shallow.len() {
            return Ok(());
        }
        let vv = self.live.version();
        self.state
            .store
            .compact(
                &self.id,
                &shallow,
                self.log_seq,
                &vv,
                Some(&vv),
                SCHEMA_VERSION as i32,
                self.state.clock.now(),
            )
            .await?;
        self.live = LiveDoc::load(&shallow).map_err(|e| {
            tracing::error!(error = %e, "loading a trimmed state");
            Fail::Internal
        })?;
        self.snapshot_bytes = shallow.len() as i64;
        self.trimmed = true;
        Ok(())
    }

    async fn storage(&self) -> Result<Value, Fail> {
        let s = SyncStorage {
            log_seq: self.log_seq,
            snapshot_seq: self.snapshot_seq,
            log_rows: self.log_rows,
            log_bytes: self.log_bytes,
            snapshot_bytes: self.snapshot_bytes,
            trimmed: self.trimmed,
        };
        Ok(storage_json(
            &s,
            self.conns.len(),
            self.version,
            self.log_seq > self.sealed_log_seq,
        ))
    }

    async fn compact_now(&mut self) -> Result<Value, Fail> {
        self.compact().await?;
        self.trim(true).await?;
        self.storage().await
    }

    /// A whole-document save (08 "Whole-document saves alongside live sessions").
    async fn put(&mut self, req: PutRequest) -> Result<PutOutcome, Fail> {
        self.seal().await?;
        if req.base_version != self.version {
            return Ok(PutOutcome::Stale(self.version));
        }
        let document = diagrove_compat_drawio::import(req.text.as_bytes())
            .map_err(|e| Fail::Invalid(format!("not a draw.io document: {e}")))?
            .document;
        let l = limits();
        diagrove_replica::check_document(&document, &l)
            .map_err(|r| Fail::TooLarge(r.to_string()))?;
        let p = &req.principal;
        let peer = issue_peer(
            &self.state,
            &self.id,
            Some(&p.user.id),
            p.token_id(),
            "save",
        )
        .await?;
        let update = self.live.diff_to(&document, peer).map_err(|e| {
            tracing::error!(error = %e, "writing a save into the live state");
            Fail::Internal
        })?;
        if let Some(u) = &update {
            let total = self.state_bytes() + u.len() as u64;
            if total > l.state_bytes {
                return Err(Fail::TooLarge(format!(
                    "the encoded state would be {total} bytes, over {}",
                    l.state_bytes
                )));
            }
        }
        let log_seq = self.log_seq + i64::from(update.is_some());
        let now = self.state.clock.now();
        let mut authors = self.authors.clone();
        authors.insert((Some(p.user.id.clone()), p.token_id().map(str::to_owned)));
        let readers: Vec<_> = authors.iter().cloned().collect();
        let authors_json = Value::Array(
            authors
                .iter()
                .map(|(u, t)| json!({"user": u, "token": t, "agent": t.is_some()}))
                .collect(),
        );
        // The version vector after the change: apply it to a copy first.
        let vv = match &update {
            Some(u) => {
                let mut r = self.live.replica(0);
                r.import(u).map_err(|_| Fail::Internal)?;
                r.version()
            }
            None => self.live.version(),
        };
        let append = update.as_ref().map(|u| Append {
            document_id: &self.id,
            log_seq,
            bytes: u,
            peer,
            user_id: Some(&p.user.id),
            token_id: p.token_id(),
            now,
        });
        let v = self
            .state
            .store
            .seal_version(
                Seal {
                    document_id: &self.id,
                    content: &req.text,
                    images: &crate::images::refs(&req.text),
                    readers: &readers,
                    kind: "save",
                    restored_from: None,
                    log_seq,
                    vv: &vv,
                    authors: authors_json,
                    author_id: Some(&p.user.id),
                    token_id: p.token_id(),
                    now,
                    keep: self.state.config.history_versions,
                },
                append,
            )
            .await?
            .ok_or(Fail::NotFound)?;
        if let Some(u) = &update {
            if let Err(e) = self.live.accept(u) {
                tracing::error!(error = %e, "importing a save");
            }
            self.log_seq = log_seq;
            self.log_rows += 1;
            self.log_bytes += u.len() as i64;
            self.broadcast(None, log_seq, u);
        }
        self.sealed(v, req.text.len() as i64).await;
        if self.log_rows >= COMPACT_ROWS || self.log_bytes >= COMPACT_BYTES || self.conns.is_empty()
        {
            self.compact().await?;
        }
        Ok(PutOutcome::Saved(v))
    }

    /// Restores version `from` (08 "Restore"): the difference between the live state
    /// and the import of its text, as one change under a fresh peer issued to the
    /// caller, broadcast, and sealed as a version of kind `restore`.
    async fn restore(&mut self, from: i64, p: Principal) -> Result<i64, Fail> {
        self.seal().await?;
        let text = self
            .state
            .store
            .version_content(&self.id, from)
            .await?
            .ok_or(Fail::NotFound)?;
        let document = diagrove_compat_drawio::import(text.as_bytes())
            .map_err(|e| Fail::Invalid(format!("that version does not import: {e}")))?
            .document;
        let peer = issue_peer(
            &self.state,
            &self.id,
            Some(&p.user.id),
            p.token_id(),
            "restore",
        )
        .await?;
        let update = self.live.diff_to(&document, peer).map_err(|e| {
            tracing::error!(error = %e, "writing a restore into the live state");
            Fail::Internal
        })?;
        // The state after the change: its version vector and its export.
        let mut after = self.live.replica(0);
        if let Some(u) = &update {
            after.import(u).map_err(|_| Fail::Internal)?;
        }
        let content = diagrove_compat_drawio::export(after.document());
        let vv = after.version();
        let log_seq = self.log_seq + i64::from(update.is_some());
        let now = self.state.clock.now();
        let mut authors = self.authors.clone();
        authors.insert((Some(p.user.id.clone()), p.token_id().map(str::to_owned)));
        let readers: Vec<_> = authors.iter().cloned().collect();
        let authors_json = Value::Array(
            authors
                .iter()
                .map(|(u, t)| json!({"user": u, "token": t, "agent": t.is_some()}))
                .collect(),
        );
        let append = update.as_ref().map(|u| Append {
            document_id: &self.id,
            log_seq,
            bytes: u,
            peer,
            user_id: Some(&p.user.id),
            token_id: p.token_id(),
            now,
        });
        let v = self
            .state
            .store
            .seal_version(
                Seal {
                    document_id: &self.id,
                    content: &content,
                    images: &crate::images::refs(&content),
                    readers: &readers,
                    kind: "restore",
                    restored_from: Some(from),
                    log_seq,
                    vv: &vv,
                    authors: authors_json,
                    author_id: Some(&p.user.id),
                    token_id: p.token_id(),
                    now,
                    keep: self.state.config.history_versions,
                },
                append,
            )
            .await?
            .ok_or(Fail::NotFound)?;
        if let Some(u) = &update {
            if let Err(e) = self.live.accept(u) {
                tracing::error!(error = %e, "importing a restore");
            }
            self.log_seq = log_seq;
            self.log_rows += 1;
            self.log_bytes += u.len() as i64;
            self.broadcast(None, log_seq, u);
        }
        self.sealed(v, content.len() as i64).await;
        if self.log_rows >= COMPACT_ROWS || self.log_bytes >= COMPACT_BYTES || self.conns.is_empty()
        {
            self.compact().await?;
        }
        Ok(v)
    }

    async fn shutdown(&mut self) {
        if let Err(f) = self.seal().await {
            tracing::error!(?f, "sealing at shutdown");
        }
        for (_, c) in self.conns.drain() {
            c.out.close(1001, "going_away");
        }
        if let Err(f) = self.compact().await {
            tracing::error!(?f, "compaction at shutdown");
        }
        self.stopped = true;
    }
}
