//! The reference stub: an in-memory server that implements the parts of 08
//! the sync judge drives (sign-in against the judge's fake OIDC provider,
//! documents, grants, links, tokens, the test routes, the sync WebSocket,
//! presence and version history), written only to prove the judge. With no
//! fault switched on it must pass every case; with any one switched on, at
//! least one case must fail. One lock around everything; "durable" state
//! survives a simulated kill, live state does not.

pub mod diff;
pub mod fault;
mod images;
mod live;
mod net;
mod sock;
pub mod validate;

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use diagrove_authjudge::http::{self, Request, Response, Url};
use diagrove_authjudge::jwt::{b64url_decode, random_id};
use diagrove_authjudge::setup::{Setup, ADMIN_EMAIL, OIDC, SECOND_ADMIN_EMAIL};
use diagrove_authjudge::time::{rfc3339, system_now, DAY};
use serde_json::{json, Value};

pub use fault::{Fault, FAULTS};

use crate::rng::Rng;
use validate::Index;

const IDLE: i64 = 14 * DAY;
const ABSOLUTE: i64 = 30 * DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    Viewer,
    Commenter,
    Editor,
    Owner,
}

impl Role {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Commenter => "commenter",
            Role::Editor => "editor",
            Role::Owner => "owner",
        }
    }
    fn parse(s: &str) -> Option<Role> {
        match s {
            "viewer" => Some(Role::Viewer),
            "commenter" => Some(Role::Commenter),
            "editor" => Some(Role::Editor),
            _ => None,
        }
    }
}

pub(crate) struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    pub admin: bool,
    pub disabled: bool,
}

pub(crate) struct Session {
    pub user: String,
    pub created: i64,
    pub last_seen: i64,
    pub csrf: String,
}

pub(crate) struct Grant {
    pub id: String,
    pub doc: String,
    pub user: String,
    pub role: Role,
}

pub(crate) struct Link {
    pub doc: String,
    pub role: Role,
    pub expires: Option<i64>,
    pub revoked: bool,
}

pub(crate) struct Token {
    pub id: String,
    pub secret: String,
    pub user: String,
    pub name: String,
    pub edit: bool,
    pub documents: Option<Vec<String>>,
    pub expires: Option<i64>,
    pub revoked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Principal {
    Session { sid: String, user: String },
    Token { id: String, user: String },
    Anonymous,
}

impl Principal {
    pub(crate) fn user(&self) -> Option<&str> {
        match self {
            Principal::Session { user, .. } | Principal::Token { user, .. } => Some(user),
            Principal::Anonymous => None,
        }
    }
    pub(crate) fn token(&self) -> Option<&str> {
        match self {
            Principal::Token { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// Who a peer was issued to (08 "Peers").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Issued {
    pub user: Option<String>,
    pub token: Option<String>,
    pub how: &'static str,
    pub retired: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Author {
    pub user: Option<String>,
    pub token: Option<String>,
}

pub(crate) struct Version {
    pub n: u64,
    pub kind: &'static str,
    pub name: Option<String>,
    pub restored_from: Option<u64>,
    pub created_at: i64,
    pub text: Vec<u8>,
    pub authors: Vec<Author>,
    /// The images this version's text brought into the image set: the
    /// references that passed 08's access test when it was stored.
    pub images: BTreeSet<String>,
}

pub(crate) struct LogRow {
    pub seq: u64,
    pub bytes: Vec<u8>,
}

pub(crate) struct Doc {
    pub id: String,
    pub owner: String,
    pub title: String,
    pub versions: Vec<Version>,
    pub next_version: u64,
    pub updated: i64,
    // Durable sync storage.
    pub snapshot: Option<Vec<u8>>,
    pub snapshot_seq: u64,
    pub log: Vec<LogRow>,
    pub log_seq: u64,
    pub trimmed: Option<Vec<u8>>,
    pub peers: HashMap<u64, Issued>,
    pub index: Index,
    /// Who wrote each accepted update, by `log_seq` (kept apart from the log
    /// so compaction does not lose it).
    pub authorship: Vec<(u64, Author)>,
    // Live state, lost on a kill.
    pub live: Option<loro::LoroDoc>,
    pub first_unsealed: Option<i64>,
    pub readonly: Option<&'static str>,
    /// Log rows acknowledged but not committed (`ack-before-commit`).
    pub uncommitted: Vec<(Instant, LogRow)>,
    pub sealed_log_seq: u64,
    // Images (08 "Images (M3-10)").
    pub uploads: BTreeSet<String>,
    pub image_set: BTreeSet<String>,
    /// Bytes counted again for re-uploads (`duplicate-upload-counted`).
    pub extra_counted: u64,
}

impl Doc {
    pub(crate) fn latest(&self) -> &Version {
        self.versions
            .last()
            .unwrap_or_else(|| unreachable!("a document has a version"))
    }
    pub(crate) fn unsealed(&self) -> bool {
        self.log_seq > self.sealed_log_seq
    }
}

/// Something to send to one socket.
pub(crate) enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16, &'static str),
    Abort,
}

pub(crate) struct Sock {
    pub doc: String,
    pub link: Option<String>,
    pub principal: Principal,
    pub role: Role,
    pub readonly: Option<&'static str>,
    pub peer: Option<u64>,
    pub session: String,
    pub agent: bool,
    pub presence: Value,
    pub tx: Sender<Out>,
    pub welcomed: bool,
    pub presence_due: bool,
    pub presence_sent: Option<Instant>,
    pub presence_in: VecDeque<Instant>,
}

pub(crate) struct State {
    pub offset: i64,
    pub users: HashMap<String, User>,
    pub sessions: HashMap<String, Session>,
    pub pending: HashMap<String, String>,
    pub docs: HashMap<String, Doc>,
    pub grants: Vec<Grant>,
    pub links: HashMap<String, Link>,
    pub tokens: Vec<Token>,
    pub audit: Vec<Value>,
    pub sockets: HashMap<u64, Sock>,
    pub rate: HashMap<String, VecDeque<Instant>>,
    pub rng: Rng,
    pub next_socket: u64,
    pub last_thin: i64,
    pub images: HashMap<String, images::Image>,
    pub ghosts: Vec<images::Ghost>,
    /// Who uploaded each image (any document).
    pub uploaders: HashMap<String, BTreeSet<String>>,
}

impl State {
    pub(crate) fn now(&self) -> i64 {
        system_now() + self.offset
    }
    pub(crate) fn new_peer(&mut self) -> u64 {
        loop {
            let p = self.rng.next_u64();
            if p != 0 && p != u64::MAX {
                return p;
            }
        }
    }
}

pub struct Stub {
    pub setup: Setup,
    pub(crate) faults: HashSet<Fault>,
    pub(crate) st: Mutex<State>,
    pub(crate) down: AtomicBool,
    pub(crate) public: Url,
    log: Mutex<String>,
}

pub struct Running {
    pub stub: Arc<Stub>,
}

pub(crate) fn err(status: u16, code: &str, message: &str) -> Response {
    Response::json(status, &json!({"error": code, "message": message}))
}

pub(crate) fn not_found() -> Response {
    err(404, "not_found", "not found")
}

fn title_header(s: &str) -> String {
    http::encode(s)
}

/// The quota of 08 "Limits": every stored version of every owned document,
/// plus images.
pub(crate) fn usage(stub: &Stub, st: &State, user: &str) -> (u64, u64) {
    let mut docs = 0;
    let mut bytes = 0;
    for d in st.docs.values().filter(|d| d.owner == user) {
        docs += 1;
        bytes += d.versions.iter().map(|v| v.text.len() as u64).sum::<u64>();
    }
    (docs, bytes + stub.image_bytes(st, user))
}

enum Caller {
    None,
    Session(String, String),
    Token(usize),
}

impl Stub {
    pub fn serve(
        setup: &Setup,
        listener: TcpListener,
        faults: &[Fault],
    ) -> Result<Running, String> {
        let public = Url::parse(&setup.public_url).ok_or("bad public url")?;
        let stub = Arc::new(Stub {
            setup: setup.clone(),
            faults: faults.iter().copied().collect(),
            st: Mutex::new(State {
                offset: 0,
                users: HashMap::new(),
                sessions: HashMap::new(),
                pending: HashMap::new(),
                docs: HashMap::new(),
                grants: Vec::new(),
                links: HashMap::new(),
                tokens: Vec::new(),
                audit: Vec::new(),
                sockets: HashMap::new(),
                rate: HashMap::new(),
                rng: Rng::new(Rng::fresh_seed()),
                next_socket: 1,
                last_thin: system_now(),
                images: HashMap::new(),
                uploaders: HashMap::new(),
                ghosts: Vec::new(),
            }),
            down: AtomicBool::new(false),
            public,
            log: Mutex::new(String::new()),
        });
        net::serve(stub.clone(), listener)?;
        sock::start_ticker(stub.clone());
        Ok(Running { stub })
    }

    pub(crate) fn has(&self, f: Fault) -> bool {
        self.faults.contains(&f)
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn log(&self) -> String {
        self.log.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub(crate) fn say(&self, line: &str) {
        if let Ok(mut l) = self.log.lock() {
            l.push_str(line);
            l.push('\n');
        }
    }

    /// A SIGKILL: sockets drop without a close frame, live state and
    /// anything not committed is lost.
    pub fn kill(&self) {
        self.down.store(true, Ordering::SeqCst);
        let mut st = self.lock();
        for (_, s) in st.sockets.drain() {
            let _ = s.tx.send(Out::Abort);
        }
        for d in st.docs.values_mut() {
            d.live = None;
            d.uncommitted.clear();
            d.first_unsealed = None;
            d.readonly = None;
            // What is durable: versions and the committed log.
            d.log_seq = d.log.last().map(|r| r.seq).unwrap_or(d.snapshot_seq);
        }
        st.rate.clear();
        self.say("killed");
    }

    /// Starts again from the durable state.
    pub fn start(&self) {
        // The test clock is in memory: a restarted server starts from real
        // time again (08 does not say the offset survives a restart).
        self.lock().offset = 0;
        self.down.store(false, Ordering::SeqCst);
        self.say("started");
    }

    pub(crate) fn is_down(&self) -> bool {
        self.down.load(Ordering::SeqCst)
    }

    fn audit(
        &self,
        st: &mut State,
        actor: (&str, Option<&str>),
        action: &str,
        target: &str,
        detail: Value,
    ) {
        let seq = st.audit.len() as u64 + 1;
        let now = st.now();
        st.audit.push(json!({
            "seq": seq, "time": rfc3339(now),
            "actor": {"kind": actor.0, "id": actor.1},
            "ip": "127.0.0.1", "action": action, "target": target, "detail": detail,
        }));
    }

    /// Who is calling: a live session or token, or nobody. `Err` for a dead
    /// token or a disabled user.
    fn caller(&self, st: &mut State, r: &Request, now: i64) -> Result<Caller, Response> {
        if let Some(t) = r
            .header("authorization")
            .and_then(|a| a.strip_prefix("Bearer "))
        {
            let Some(i) = st.tokens.iter().position(|k| k.secret == t.trim()) else {
                return Err(err(401, "unauthenticated", "unknown token"));
            };
            let k = &st.tokens[i];
            if k.revoked || k.expires.is_some_and(|e| e <= now) {
                return Err(err(401, "unauthenticated", "dead token"));
            }
            if st.users.get(&k.user).is_none_or(|u| u.disabled) {
                return Err(err(403, "disabled", "account disabled"));
            }
            return Ok(Caller::Token(i));
        }
        let Some(sid) = r.cookie("diagrove_session") else {
            return Ok(Caller::None);
        };
        let Some(s) = st.sessions.get_mut(&sid) else {
            return Ok(Caller::None);
        };
        if now - s.last_seen >= IDLE || now - s.created >= ABSOLUTE {
            st.sessions.remove(&sid);
            return Ok(Caller::None);
        }
        s.last_seen = now;
        let user = s.user.clone();
        if st.users.get(&user).is_none_or(|u| u.disabled) {
            return Ok(Caller::None);
        }
        Ok(Caller::Session(sid, user))
    }

    /// The caller's role on a document (08 "Roles and sharing").
    pub(crate) fn role_of(&self, st: &State, doc: &str, user: &str) -> Option<Role> {
        let d = st.docs.get(doc)?;
        if st.users.get(&d.owner).is_none_or(|u| u.disabled) {
            return None;
        }
        if st.users.get(user).is_none_or(|u| u.disabled) {
            return None;
        }
        if d.owner == user {
            return Some(Role::Owner);
        }
        st.grants
            .iter()
            .filter(|g| g.doc == doc && g.user == user)
            .map(|g| g.role)
            .max()
    }

    /// A token's reach on a document: the role, and whether it may write.
    pub(crate) fn token_role(&self, st: &State, i: usize, doc: &str) -> Option<(Role, bool)> {
        let k = st.tokens.get(i)?;
        if k.documents
            .as_ref()
            .is_some_and(|ds| !ds.iter().any(|d| d == doc))
        {
            return None;
        }
        let role = self.role_of(st, doc, &k.user)?;
        Some((role, k.edit && role >= Role::Editor))
    }

    pub(crate) fn handle(&self, r: Request) -> Response {
        let mut st = self.lock();
        let now = st.now();
        let resp = self.route(&mut st, &r, now);
        // Reads seal too, which can make a document read-only.
        self.recheck(&mut st);
        resp
    }

    fn csrf_ok(&self, st: &State, r: &Request, sid: &str) -> bool {
        if matches!(r.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
            return true;
        }
        let Some(s) = st.sessions.get(sid) else {
            return false;
        };
        if r.header("x-diagrove-csrf") != Some(s.csrf.as_str()) {
            return false;
        }
        r.header("origin").is_none_or(|o| o == self.public.origin())
    }

    fn route(&self, st: &mut State, r: &Request, now: i64) -> Response {
        let path = r.path().to_owned();
        let seg: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let m = r.method.as_str();
        // Public and test routes.
        match (m, seg.as_slice()) {
            ("GET", ["healthz"]) => return Response::text(200, "ok"),
            ("GET", ["auth", p, "start"]) if *p == OIDC => return self.sign_in_start(st, r),
            ("GET", ["auth", p, "callback"]) if *p == OIDC => return self.callback(st, r, now),
            ("GET", ["api", "test", "clock"]) => {
                return Response::json(200, &json!({"now": rfc3339(now)}))
            }
            ("POST", ["api", "test", "clock"]) => {
                let n = r
                    .json()
                    .and_then(|v| v.get("advance_seconds").and_then(Value::as_i64))
                    .unwrap_or(0);
                st.offset += n.max(0);
                let now = st.now();
                self.jobs(st, now);
                return Response::json(200, &json!({"now": rfc3339(now)}));
            }
            ("GET", ["api", "test", "audit"]) => {
                let after = r
                    .param("after")
                    .and_then(|a| a.parse::<u64>().ok())
                    .unwrap_or(0);
                let rows: Vec<Value> = st
                    .audit
                    .iter()
                    .filter(|a| a.get("seq").and_then(Value::as_u64).unwrap_or(0) > after)
                    .cloned()
                    .collect();
                return Response::json(200, &json!({"rows": rows}));
            }
            ("GET", ["api", "test", "documents", id, "storage"]) => {
                return match st.docs.get(*id) {
                    Some(_) => Response::json(200, &self.storage(st, id)),
                    None => not_found(),
                };
            }
            ("POST", ["api", "test", "documents", id, "compact"]) => {
                if !st.docs.contains_key(*id) {
                    return not_found();
                }
                self.compact(st, id, true);
                return Response::json(200, &self.storage(st, id));
            }
            ("GET", ["api", "links", link, "images", h]) => {
                return self.link_image(st, link, &h.to_ascii_lowercase(), now);
            }
            ("GET", ["api", "links", link, "document"]) => {
                let Some(l) = self.live_link(st, link, now) else {
                    return not_found();
                };
                let doc = l.doc.clone();
                if !self.has(Fault::NoSealOnRead) {
                    self.seal(st, &doc, "auto");
                }
                let d = &st.docs[&doc];
                return Response::new(200)
                    .with("Content-Type", "application/xml")
                    .with("X-Diagrove-Title", &title_header(&d.title))
                    .body(d.latest().text.clone());
            }
            _ => {}
        }
        let caller = match self.caller(st, r, now) {
            Ok(c) => c,
            Err(resp) => return resp,
        };
        let (user, sid, token) = match &caller {
            Caller::None => return err(401, "unauthenticated", "sign in"),
            Caller::Session(sid, u) => (u.clone(), Some(sid.clone()), None),
            Caller::Token(i) => (st.tokens[*i].user.clone(), None, Some(*i)),
        };
        if let Some(sid) = &sid {
            if !self.csrf_ok(st, r, sid) {
                return err(403, "csrf", "csrf");
            }
        }
        match (m, seg.as_slice()) {
            ("GET", ["api", "me"]) => {
                let u = &st.users[&user];
                let csrf = sid
                    .as_ref()
                    .and_then(|s| st.sessions.get(s))
                    .map(|s| s.csrf.clone());
                let (docs, bytes) = usage(self, st, &user);
                Response::json(
                    200,
                    &json!({"id": u.id, "email": u.email, "name": u.name, "avatar_url": null,
                        "admin": u.admin, "csrf": csrf, "identities": [],
                        "usage": {"documents": docs, "bytes": bytes},
                        "quota": {"documents": self.setup.quota_documents, "bytes": self.setup.quota_bytes}}),
                )
            }
            ("POST", ["auth", "logout"]) => {
                if let Some(s) = &sid {
                    st.sessions.remove(s);
                }
                Response::new(204).with(
                    "Set-Cookie",
                    "diagrove_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0",
                )
            }
            ("DELETE", ["api", "me"]) => {
                if token.is_some() {
                    return err(403, "forbidden", "session only");
                }
                if let Some(u) = st.users.get_mut(&user) {
                    u.disabled = true;
                }
                st.sessions.retain(|_, s| s.user != user);
                Response::new(204)
            }
            ("POST", ["api", "me", "export"]) => {
                if token.is_some() {
                    return err(403, "forbidden", "session only");
                }
                let ids: Vec<String> = st
                    .docs
                    .values()
                    .filter(|d| d.owner == user)
                    .map(|d| d.id.clone())
                    .collect();
                let mut entries = Vec::new();
                for id in ids {
                    if !self.has(Fault::NoSealOnRead) {
                        self.seal(st, &id, "auto");
                    }
                    let d = &st.docs[&id];
                    entries.push((format!("{}.drawio", d.id), d.latest().text.clone()));
                }
                Response::new(200)
                    .with("Content-Type", "application/zip")
                    .body(diagrove_authjudge::zip::write(&entries))
            }
            ("POST", ["api", "tokens"]) => {
                if token.is_some() {
                    return err(403, "forbidden", "session only");
                }
                let v = r.json().unwrap_or(Value::Null);
                let id = random_id(9);
                let secret = format!("dgt_{}", random_id(24));
                let documents = v.get("documents").and_then(Value::as_array).map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                });
                let expires = v
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(diagrove_authjudge::time::parse_rfc3339);
                let k = Token {
                    id: id.clone(),
                    secret: secret.clone(),
                    user: user.clone(),
                    name: v
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("token")
                        .to_owned(),
                    edit: v.get("scope").and_then(Value::as_str) == Some("edit"),
                    documents: documents.clone(),
                    expires,
                    revoked: false,
                };
                let body = json!({"id": id, "name": k.name, "scope": if k.edit {"edit"} else {"read"},
                    "documents": documents, "created_at": rfc3339(now), "last_used_at": null,
                    "expires_at": expires.map(rfc3339), "token": secret});
                st.tokens.push(k);
                Response::json(201, &body)
            }
            ("DELETE", ["api", "tokens", id]) => {
                match st.tokens.iter_mut().find(|k| k.id == *id && k.user == user) {
                    Some(k) => {
                        k.revoked = true;
                        Response::new(204)
                    }
                    None => not_found(),
                }
            }
            ("POST", ["api", "documents"]) => {
                if let Some(i) = token {
                    let k = &st.tokens[i];
                    if !k.edit || k.documents.is_some() {
                        return err(403, "forbidden", "token cannot create");
                    }
                }
                let (docs, bytes) = usage(self, st, &user);
                if docs >= self.setup.quota_documents
                    || bytes + r.body.len() as u64 > self.setup.quota_bytes
                {
                    return err(413, "quota_exceeded", "quota");
                }
                if diagrove_compat_drawio::import(&r.body).is_err() {
                    return err(422, "invalid", "not a diagram");
                }
                let id = random_id(12);
                let title = r
                    .header("x-diagrove-title")
                    .map(http::decode_pct)
                    .unwrap_or_else(|| "Untitled".into());
                st.docs.insert(
                    id.clone(),
                    Doc {
                        id: id.clone(),
                        owner: user.clone(),
                        title,
                        versions: vec![Version {
                            n: 1,
                            kind: "create",
                            name: None,
                            restored_from: None,
                            created_at: now,
                            text: r.body.clone(),
                            authors: vec![Author {
                                user: Some(user.clone()),
                                token: token.map(|i| st.tokens[i].id.clone()),
                            }],
                            images: BTreeSet::new(),
                        }],
                        next_version: 2,
                        updated: now,
                        snapshot: None,
                        snapshot_seq: 0,
                        log: Vec::new(),
                        log_seq: 0,
                        trimmed: None,
                        peers: HashMap::new(),
                        index: Index::default(),
                        authorship: Vec::new(),
                        live: None,
                        first_unsealed: None,
                        readonly: None,
                        uncommitted: Vec::new(),
                        sealed_log_seq: 0,
                        uploads: BTreeSet::new(),
                        image_set: BTreeSet::new(),
                        extra_counted: 0,
                    },
                );
                self.images_after_version(st, &id, false);
                Response::json(201, &json!({"id": id, "version": 1}))
            }
            ("GET", ["api", "images", h]) => {
                let h = h.to_ascii_lowercase();
                let readable = |doc: &str| match token {
                    Some(i) => self.token_role(st, i, doc).is_some(),
                    None => self.role_of(st, doc, &user).is_some(),
                };
                let person = if token.is_none() {
                    Some(user.as_str())
                } else {
                    None
                };
                self.read_image(st, &h, readable, person)
            }
            ("GET", ["api", "documents"]) => {
                let ids: Vec<String> = st.docs.keys().cloned().collect();
                let mut out = Vec::new();
                for id in ids {
                    let role = match token {
                        Some(i) => self.token_role(st, i, &id).map(|r| r.0),
                        None => self.role_of(st, &id, &user),
                    };
                    let Some(role) = role else { continue };
                    if self.has(Fault::ListSeals) {
                        self.seal(st, &id, "auto");
                    }
                    let d = &st.docs[&id];
                    out.push(json!({"id": d.id, "title": d.title, "owner": {"id": d.owner, "name": st.users[&d.owner].name},
                        "role": role.name(), "version": d.latest().n, "updated_at": rfc3339(d.updated),
                        "size": d.latest().text.len()}));
                }
                Response::json(200, &Value::Array(out))
            }
            (_, ["api", "documents", id, rest @ ..]) => {
                let id = (*id).to_owned();
                let role = match token {
                    Some(i) => self.token_role(st, i, &id).map(|r| r.0),
                    None => self.role_of(st, &id, &user),
                };
                let Some(role) = role else {
                    return not_found();
                };
                let edit_token = token.is_none_or(|i| st.tokens[i].edit);
                let caller = Author {
                    user: Some(user.clone()),
                    token: token.map(|i| st.tokens[i].id.clone()),
                };
                self.document_route(
                    st,
                    r,
                    now,
                    &id,
                    rest,
                    role,
                    edit_token,
                    token.is_some(),
                    caller,
                )
            }
            ("POST", ["api", "admin", "users", id, action]) => {
                if !st.users.get(&user).is_some_and(|u| u.admin) || token.is_some() {
                    return err(403, "forbidden", "admin only");
                }
                let disable = *action == "disable";
                match st.users.get_mut(*id) {
                    Some(u) => {
                        u.disabled = disable;
                        let uid = u.id.clone();
                        if disable {
                            st.sessions.retain(|_, s| s.user != uid);
                        }
                        Response::new(204)
                    }
                    None => not_found(),
                }
            }
            ("DELETE", ["api", "admin", "users", id, "content"]) => {
                if !st.users.get(&user).is_some_and(|u| u.admin) || token.is_some() {
                    return err(403, "forbidden", "admin only");
                }
                st.docs.retain(|_, d| d.owner != *id);
                Response::new(204)
            }
            _ => not_found(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn document_route(
        &self,
        st: &mut State,
        r: &Request,
        now: i64,
        id: &str,
        rest: &[&str],
        role: Role,
        edit_token: bool,
        is_token: bool,
        caller: Author,
    ) -> Response {
        let m = r.method.as_str();
        let editor = role >= Role::Editor;
        let seal = |st: &mut State| {
            if !self.has(Fault::NoSealOnRead) {
                self.seal(st, id, "auto");
            }
        };
        match (m, rest) {
            ("GET", []) => {
                seal(st);
                let d = &st.docs[id];
                Response::new(200)
                    .with("Content-Type", "application/xml")
                    .with("ETag", &format!("\"{}\"", d.latest().n))
                    .with("X-Diagrove-Role", role.name())
                    .with("X-Diagrove-Title", &title_header(&d.title))
                    .body(d.latest().text.clone())
            }
            ("GET", ["meta"]) => {
                seal(st);
                let d = &st.docs[id];
                Response::json(200, &meta(st, d, role))
            }
            ("PUT", []) => {
                if !editor || !edit_token {
                    return err(403, "forbidden", "editors only");
                }
                let Some(want) = r
                    .header("if-match")
                    .and_then(|v| v.trim().trim_matches('"').parse::<u64>().ok())
                else {
                    return err(428, "invalid", "If-Match required");
                };
                if r.body.len() > crate::proto::MAX_SEALED {
                    return err(413, "too_large", "over 10 MB");
                }
                if !self.has(Fault::PutIgnoresLiveEdits) {
                    self.seal(st, id, "auto");
                }
                let current = st.docs[id].latest().n;
                if want != current {
                    return Response::json(
                        409,
                        &json!({"error": "conflict", "message": "stale", "current_version": current}),
                    );
                }
                match self.save(st, id, &r.body, caller, "save", None) {
                    Ok(n) => Response::json(200, &json!({"version": n}))
                        .with("ETag", &format!("\"{n}\"")),
                    Err(resp) => resp,
                }
            }
            ("POST", ["images"]) => {
                self.upload(st, r, id, role, edit_token, caller.user.as_deref())
            }
            ("PATCH", []) => {
                if !editor || !edit_token {
                    return err(403, "forbidden", "editors only");
                }
                if let Some(t) = r
                    .json()
                    .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_owned))
                {
                    if let Some(d) = st.docs.get_mut(id) {
                        d.title = t;
                    }
                }
                let d = &st.docs[id];
                Response::json(200, &meta(st, d, role))
            }
            ("DELETE", []) => {
                if role != Role::Owner || is_token {
                    return err(403, "forbidden", "owner only");
                }
                self.images_on_delete(st, id);
                st.docs.remove(id);
                st.grants.retain(|g| g.doc != id);
                Response::new(204)
            }
            ("POST", ["grants"]) => {
                if role != Role::Owner {
                    return err(403, "forbidden", "owner only");
                }
                let v = r.json().unwrap_or(Value::Null);
                let email = v
                    .get("email")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                let Some(grole) = v.get("role").and_then(Value::as_str).and_then(Role::parse)
                else {
                    return err(422, "invalid", "role");
                };
                let Some(uid) = st
                    .users
                    .values()
                    .find(|u| u.email == email)
                    .map(|u| u.id.clone())
                else {
                    return err(422, "invalid", "the stub grants only to existing accounts");
                };
                let gid = random_id(9);
                st.grants.push(Grant {
                    id: gid.clone(),
                    doc: id.to_owned(),
                    user: uid.clone(),
                    role: grole,
                });
                Response::json(
                    201,
                    &json!({"id": gid, "user": {"id": uid}, "email": email, "role": grole.name(), "pending": false}),
                )
            }
            ("PATCH", ["grants", g]) => {
                if role != Role::Owner {
                    return err(403, "forbidden", "owner only");
                }
                let Some(grole) = r
                    .json()
                    .and_then(|v| v.get("role").and_then(Value::as_str).and_then(Role::parse))
                else {
                    return err(422, "invalid", "role");
                };
                match st.grants.iter_mut().find(|x| x.id == *g && x.doc == id) {
                    Some(x) => {
                        x.role = grole;
                        Response::json(200, &json!({"id": g, "role": grole.name()}))
                    }
                    None => not_found(),
                }
            }
            ("DELETE", ["grants", g]) => {
                if role != Role::Owner {
                    return err(403, "forbidden", "owner only");
                }
                let before = st.grants.len();
                st.grants.retain(|x| !(x.id == *g && x.doc == id));
                if st.grants.len() == before {
                    return not_found();
                }
                Response::new(204)
            }
            ("POST", ["links"]) => {
                if role != Role::Owner || is_token {
                    return err(403, "forbidden", "owner only");
                }
                let v = r.json().unwrap_or(Value::Null);
                let lrole = match v.get("role").and_then(Value::as_str) {
                    Some("editor") => Role::Editor,
                    _ => Role::Viewer,
                };
                let expires = v
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(diagrove_authjudge::time::parse_rfc3339);
                let lid = random_id(32);
                st.links.insert(
                    lid.clone(),
                    Link {
                        doc: id.to_owned(),
                        role: lrole,
                        expires,
                        revoked: false,
                    },
                );
                Response::json(
                    201,
                    &json!({"id": lid, "url": format!("{}/s/{lid}", self.setup.public_url), "role": lrole.name(), "expires_at": expires.map(rfc3339), "revoked": false}),
                )
            }
            ("DELETE", ["links", l]) => {
                if role != Role::Owner || is_token {
                    return err(403, "forbidden", "owner only");
                }
                match st.links.get_mut(*l) {
                    Some(x) if x.doc == id => {
                        x.revoked = true;
                        Response::new(204)
                    }
                    _ => not_found(),
                }
            }
            (_, ["versions", ..]) => {
                self.versions_route(st, r, now, id, &rest[1..], editor, edit_token, caller)
            }
            _ => not_found(),
        }
    }

    pub(crate) fn live_link<'a>(&self, st: &'a State, id: &str, now: i64) -> Option<&'a Link> {
        let l = st.links.get(id)?;
        if l.revoked || l.expires.is_some_and(|e| e <= now) || !st.docs.contains_key(&l.doc) {
            return None;
        }
        let d = &st.docs[&l.doc];
        if st.users.get(&d.owner).is_none_or(|u| u.disabled) {
            return None;
        }
        Some(l)
    }

    fn sign_in_start(&self, st: &mut State, r: &Request) -> Response {
        let state = random_id(16);
        let return_to = r.param("return_to").unwrap_or_else(|| "/".into());
        st.pending.insert(state.clone(), return_to);
        let url = format!(
            "{}/authorize?client_id={}&redirect_uri={}&response_type=code&scope=openid%20email&state={}&nonce={}",
            self.setup.oidc_issuer(),
            http::encode(&self.setup.oidc_client_id),
            http::encode(&self.setup.callback(OIDC)),
            state,
            random_id(8)
        );
        Response::redirect(&url)
    }

    fn callback(&self, st: &mut State, r: &Request, now: i64) -> Response {
        let (Some(code), Some(state)) = (r.param("code"), r.param("state")) else {
            return Response::redirect("/auth/refused?reason=state_invalid");
        };
        let Some(return_to) = st.pending.remove(&state) else {
            return Response::redirect("/auth/refused?reason=state_invalid");
        };
        let Some(token_url) = Url::parse(&format!("{}/token", self.setup.oidc_issuer())) else {
            return Response::redirect("/auth/refused?reason=provider_error");
        };
        let body = http::form(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &self.setup.callback(OIDC)),
            ("client_id", &self.setup.oidc_client_id),
            ("client_secret", &self.setup.oidc_client_secret),
        ]);
        let headers = vec![(
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        )];
        let claims = http::send(&token_url, "POST", &headers, body.as_bytes())
            .ok()
            .and_then(|resp| resp.json_body())
            .and_then(|v| v.get("id_token").and_then(Value::as_str).map(str::to_owned))
            .and_then(|t| t.split('.').nth(1).and_then(b64url_decode))
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let Some(claims) = claims else {
            return Response::redirect("/auth/refused?reason=provider_error");
        };
        // As a server does: an ID token issued in the future (beyond a
        // minute of skew) or already expired, by the test clock, is refused.
        let iat = claims.get("iat").and_then(Value::as_i64).unwrap_or(now);
        let exp = claims.get("exp").and_then(Value::as_i64).unwrap_or(now + 1);
        if iat > now + 60 || exp <= now {
            return Response::redirect("/auth/refused?reason=provider_error");
        }
        let email = claims
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        if email.is_empty() || claims.get("email_verified") != Some(&Value::Bool(true)) {
            return Response::redirect("/auth/refused?reason=email_unverified");
        }
        let uid = match st.users.values().find(|u| u.email == email) {
            Some(u) => {
                if u.disabled {
                    return Response::redirect("/auth/refused?reason=disabled");
                }
                u.id.clone()
            }
            None => {
                let id = random_id(9);
                st.users.insert(
                    id.clone(),
                    User {
                        id: id.clone(),
                        email: email.clone(),
                        name: claims
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&email)
                            .to_owned(),
                        admin: email == ADMIN_EMAIL || email == SECOND_ADMIN_EMAIL,
                        disabled: false,
                    },
                );
                id
            }
        };
        let sid = random_id(24);
        st.sessions.insert(
            sid.clone(),
            Session {
                user: uid.clone(),
                created: now,
                last_seen: now,
                csrf: random_id(16),
            },
        );
        self.audit(st, ("user", Some(&uid)), "sign_in", &uid, Value::Null);
        Response::redirect(&return_to).with(
            "Set-Cookie",
            &format!("diagrove_session={sid}; Path=/; HttpOnly; SameSite=Lax"),
        )
    }

    /// Jobs due at the server's clock: checkpoints, thinning, expiries.
    fn jobs(&self, st: &mut State, now: i64) {
        let due: Vec<String> = st
            .docs
            .values()
            .filter(|d| d.first_unsealed.is_some_and(|t| now - t >= 600))
            .map(|d| d.id.clone())
            .collect();
        for id in due {
            self.seal(st, &id, "auto");
        }
        if now - st.last_thin >= 3600 {
            st.last_thin = now;
            let ids: Vec<String> = st.docs.keys().cloned().collect();
            for id in ids {
                self.thin(st, &id, now);
            }
        }
        st.sessions
            .retain(|_, s| now - s.last_seen < IDLE && now - s.created < ABSOLUTE);
    }
}

pub(crate) fn meta(st: &State, d: &Doc, role: Role) -> Value {
    json!({"id": d.id, "title": d.title,
        "owner": {"id": d.owner, "name": st.users.get(&d.owner).map(|u| u.name.clone())},
        "role": role.name(), "version": d.latest().n, "updated_at": rfc3339(d.updated),
        "size": d.latest().text.len()})
}
