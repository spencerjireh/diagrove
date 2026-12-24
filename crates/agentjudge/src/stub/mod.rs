//! The reference stub: an in-memory server that implements the agent API
//! contract of 09 and just enough of 08 for the judge to drive it (sign-in
//! against the judge's fake OIDC provider, documents, grants, tokens, the
//! test routes, a small sync socket, presence and version history). It is
//! written only to prove the judge: with no fault switched on it must pass
//! every case; with any one switched on, at least one case must fail. One
//! lock around everything; nothing is stored outside the process.

mod agent;
pub mod fault;
mod layout;
mod mcp;
mod net;
mod sock;

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use diagrove_authjudge::http::{self, Request, Response, Url};
use diagrove_authjudge::jwt::{b64url_decode, random_id};
use diagrove_authjudge::setup::{Setup, ADMIN_EMAIL, OIDC, SECOND_ADMIN_EMAIL};
use diagrove_authjudge::time::{parse_rfc3339, rfc3339, system_now};
use diagrove_replica::Replica;
use serde_json::{json, Value};

pub use fault::{Fault, FAULTS};

use crate::setup::SAVE_RATE_COUNT;

/// 08 "Limits": the sealed text of a document.
const MAX_SEALED: usize = 10 * 1024 * 1024;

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
    pub csrf: String,
}

pub(crate) struct Grant {
    pub id: String,
    pub doc: String,
    pub user: String,
    pub role: Role,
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

/// Who made a change: a user, and the token when an agent made it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Author {
    pub user: String,
    pub token: Option<String>,
}

pub(crate) struct Version {
    pub n: u64,
    pub kind: &'static str,
    pub created_at: i64,
    pub text: Vec<u8>,
    pub authors: Vec<Author>,
}

pub(crate) struct Doc {
    pub id: String,
    pub owner: String,
    pub title: String,
    pub versions: Vec<Version>,
    /// The live document, as a snapshot of its replica.
    pub snapshot: Vec<u8>,
    pub log_seq: u64,
    pub unsealed: bool,
    pub pending: BTreeSet<Author>,
    pub readonly: bool,
    pub updated: i64,
}

impl Doc {
    /// A replica of the live document (it never writes under this peer
    /// unless the caller commits what it did).
    pub(crate) fn replica(&self, peer: u64) -> Option<Replica> {
        Replica::load(&self.snapshot, peer).ok()
    }
}

/// Something to send to one socket.
pub(crate) enum Out {
    Text(String),
    Binary(Vec<u8>),
}

pub(crate) struct Sock {
    pub doc: String,
    pub session: String,
    pub participant: Value,
    pub author: Author,
    pub readonly: bool,
    pub welcomed: bool,
    pub tx: Sender<Out>,
}

/// A token listed as an agent on a document (09 "Presence and attribution").
pub(crate) struct Seat {
    pub doc: String,
    pub token: String,
    pub session: String,
    pub participant: Value,
    pub last: i64,
}

pub(crate) struct State {
    pub offset: i64,
    pub users: HashMap<String, User>,
    pub sessions: HashMap<String, Session>,
    pub pending: HashMap<String, String>,
    pub docs: HashMap<String, Doc>,
    pub grants: Vec<Grant>,
    pub tokens: Vec<Token>,
    pub audit: Vec<Value>,
    pub sockets: HashMap<u64, Sock>,
    pub seats: Vec<Seat>,
    pub rate: HashMap<String, VecDeque<Instant>>,
    pub next_socket: u64,
    pub next_peer: u64,
}

impl State {
    pub(crate) fn now(&self) -> i64 {
        system_now() + self.offset
    }
    pub(crate) fn new_peer(&mut self) -> u64 {
        self.next_peer += 1;
        0x00a9_e000_0000_0000 + self.next_peer
    }
}

pub(crate) enum Caller {
    None,
    Session { sid: String, user: String },
    Token(usize),
}

pub struct Stub {
    pub setup: Setup,
    pub(crate) faults: HashSet<Fault>,
    pub(crate) st: Mutex<State>,
    pub(crate) down: AtomicBool,
    pub(crate) layout_calls: std::sync::atomic::AtomicUsize,
    pub(crate) public: Url,
}

pub(crate) fn err(status: u16, code: &str, message: &str) -> Response {
    Response::json(status, &json!({"error": code, "message": message}))
}

pub(crate) fn not_found() -> Response {
    err(404, "not_found", "not found")
}

pub(crate) fn invalid(message: &str) -> Response {
    err(400, "invalid", message)
}

const BLANK: &str = "<mxfile><diagram id=\"page-1\" name=\"Page-1\"><mxGraphModel><root>\
<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>";

impl Stub {
    pub fn serve(
        setup: &Setup,
        listener: TcpListener,
        faults: &[Fault],
    ) -> Result<Arc<Stub>, String> {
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
                tokens: Vec::new(),
                audit: Vec::new(),
                sockets: HashMap::new(),
                seats: Vec::new(),
                rate: HashMap::new(),
                next_socket: 1,
                next_peer: 0,
            }),
            down: AtomicBool::new(false),
            layout_calls: std::sync::atomic::AtomicUsize::new(0),
            public,
        });
        net::serve(stub.clone(), listener)?;
        sock::start_ticker(stub.clone());
        Ok(stub)
    }

    /// Stops answering; open sockets end.
    pub fn stop(&self) {
        self.down.store(true, Ordering::SeqCst);
        self.lock().sockets.clear();
    }

    pub(crate) fn is_down(&self) -> bool {
        self.down.load(Ordering::SeqCst)
    }

    pub(crate) fn has(&self, f: Fault) -> bool {
        self.faults.contains(&f)
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn handle(&self, r: &Request) -> Response {
        let mut st = self.lock();
        self.route(&mut st, r)
    }

    pub(crate) fn audit(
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
    /// token or a disabled user (08 "HTTP API contract", conventions).
    pub(crate) fn caller(&self, st: &State, r: &Request) -> Result<Caller, Response> {
        let now = st.now();
        if let Some(t) = r
            .header("authorization")
            .and_then(|a| a.strip_prefix("Bearer "))
        {
            let Some(i) = st.tokens.iter().position(|k| k.secret == t.trim()) else {
                return Err(err(401, "unauthenticated", "unknown token"));
            };
            let k = &st.tokens[i];
            if k.revoked && !self.has(Fault::RevokedTokenWorks) {
                return Err(err(401, "unauthenticated", "revoked token"));
            }
            if k.expires.is_some_and(|e| e <= now) && !self.has(Fault::ExpiredTokenWorks) {
                return Err(err(401, "unauthenticated", "expired token"));
            }
            if st.users.get(&k.user).is_none_or(|u| u.disabled)
                && !self.has(Fault::DisabledUserWorks)
            {
                return Err(err(403, "disabled", "account disabled"));
            }
            return Ok(Caller::Token(i));
        }
        let Some(sid) = r.cookie("diagrove_session") else {
            return Ok(Caller::None);
        };
        let Some(s) = st.sessions.get(&sid) else {
            return Ok(Caller::None);
        };
        if st.users.get(&s.user).is_none_or(|u| u.disabled) {
            return Ok(Caller::None);
        }
        Ok(Caller::Session {
            sid,
            user: s.user.clone(),
        })
    }

    /// A user's role on a document (08 "Roles and sharing").
    pub(crate) fn role_of(&self, st: &State, doc: &str, user: &str) -> Option<Role> {
        let d = st.docs.get(doc)?;
        let lenient = self.has(Fault::DisabledUserWorks);
        if st.users.get(&d.owner).is_none_or(|u| u.disabled) && !lenient {
            return None;
        }
        if st.users.get(user).is_none_or(|u| u.disabled) && !lenient {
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

    /// The caller's role on a document and whether it may write there, or
    /// the refusal (08 "Not found and not allowed"; 09 "Tokens").
    pub(crate) fn access(
        &self,
        st: &State,
        c: &Caller,
        doc: &str,
    ) -> Result<(Role, bool), Response> {
        let hidden = || {
            if self.has(Fault::StrangerForbidden) && st.docs.contains_key(doc) {
                err(403, "forbidden", "no access")
            } else {
                not_found()
            }
        };
        let (role, mut write) = match c {
            Caller::None => return Err(err(401, "unauthenticated", "sign in")),
            Caller::Session { user, .. } => {
                let role = self.role_of(st, doc, user).ok_or_else(hidden)?;
                (role, role >= Role::Editor)
            }
            Caller::Token(i) => {
                let k = &st.tokens[*i];
                if k.documents
                    .as_ref()
                    .is_some_and(|ds| !ds.iter().any(|d| d == doc))
                    && !self.has(Fault::TokenBeyondDocuments)
                {
                    return Err(hidden());
                }
                let role = self.role_of(st, doc, &k.user).ok_or_else(hidden)?;
                let scope = k.edit || self.has(Fault::ReadTokenMayWrite);
                let by_role = role >= Role::Editor || self.has(Fault::TokenBeyondUser);
                (role, scope && by_role)
            }
        };
        if self.has(Fault::ViewerMayWrite) && matches!(c, Caller::Session { .. }) {
            write = true;
        }
        Ok((role, write))
    }

    /// The CSRF header and `Origin` of a state-changing session request.
    pub(crate) fn csrf_ok(&self, st: &State, r: &Request, sid: &str) -> bool {
        let Some(s) = st.sessions.get(sid) else {
            return false;
        };
        if r.header("x-diagrove-csrf") != Some(s.csrf.as_str()) {
            return false;
        }
        r.header("origin").is_none_or(|o| o == self.public.origin())
    }

    /// Counts one request in a bucket of `limit` a minute; false when over.
    pub(crate) fn rate(&self, st: &mut State, bucket: String, limit: usize) -> bool {
        let q = st.rate.entry(bucket).or_default();
        let now = Instant::now();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t).as_secs() >= 60)
        {
            q.pop_front();
        }
        if q.len() >= limit {
            return false;
        }
        q.push_back(now);
        true
    }

    /// Seals the live state into an `auto` version when it has unsealed
    /// edits (08 "Version history").
    pub(crate) fn seal(&self, st: &mut State, doc: &str) {
        let now = st.now();
        let Some(d) = st.docs.get_mut(doc) else {
            return;
        };
        if !d.unsealed {
            return;
        }
        let Some(r) = d.replica(1) else { return };
        let text = diagrove_compat_drawio::export(r.document()).into_bytes();
        let n = d.versions.last().map(|v| v.n).unwrap_or(0) + 1;
        d.readonly = text.len() > MAX_SEALED;
        d.versions.push(Version {
            n,
            kind: "auto",
            created_at: now,
            text,
            authors: std::mem::take(&mut d.pending).into_iter().collect(),
        });
        d.unsealed = false;
        d.updated = now;
    }

    fn meta(&self, st: &State, d: &Doc, role: Role) -> Value {
        let owner = st.users.get(&d.owner);
        let v = d.versions.last();
        json!({
            "id": d.id, "title": d.title,
            "owner": {"id": d.owner, "name": owner.map(|u| u.name.clone())},
            "role": role.name(),
            "version": v.map(|v| v.n),
            "updated_at": rfc3339(d.updated),
            "size": v.map(|v| v.text.len()),
        })
    }

    pub(crate) fn author_json(&self, st: &State, a: &Author) -> Value {
        let user = st
            .users
            .get(&a.user)
            .map(|u| json!({"id": u.id, "name": u.name}));
        let token = a
            .token
            .as_ref()
            .and_then(|t| st.tokens.iter().find(|k| &k.id == t))
            .map(|k| json!({"id": k.id, "name": k.name}));
        json!({"user": user, "token": token, "agent": a.token.is_some()})
    }

    /// Creates a document from `.drawio` text; `Err` when it does not import.
    pub(crate) fn create_document(
        &self,
        st: &mut State,
        owner: &str,
        title: &str,
        text: &[u8],
    ) -> Result<String, Response> {
        let text: Vec<u8> = if text.is_empty() {
            BLANK.as_bytes().to_vec()
        } else {
            text.to_vec()
        };
        let Ok(import) = diagrove_compat_drawio::import(&text) else {
            return Err(err(422, "invalid", "not a .drawio document"));
        };
        let peer = st.new_peer();
        let Ok(replica) = Replica::from_document(&import.document, peer) else {
            return Err(err(422, "invalid", "the document cannot be stored"));
        };
        let id = random_id(9);
        let now = st.now();
        st.docs.insert(
            id.clone(),
            Doc {
                id: id.clone(),
                owner: owner.to_owned(),
                title: title.to_owned(),
                versions: vec![Version {
                    n: 1,
                    kind: "create",
                    created_at: now,
                    text,
                    authors: vec![Author {
                        user: owner.to_owned(),
                        token: None,
                    }],
                }],
                snapshot: replica.snapshot(),
                log_seq: 0,
                unsealed: false,
                pending: BTreeSet::new(),
                readonly: false,
                updated: now,
            },
        );
        Ok(id)
    }

    pub(crate) fn route(&self, st: &mut State, r: &Request) -> Response {
        let path = r.path().to_owned();
        let seg: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let m = r.method.as_str();
        let now = st.now();
        // Public and test routes.
        match (m, seg.as_slice()) {
            ("GET", ["healthz"]) => return Response::text(200, "ok"),
            ("GET", ["auth", p, "start"]) if *p == OIDC => return self.sign_in_start(st, r),
            ("GET", ["auth", p, "callback"]) if *p == OIDC => return self.callback(st, r),
            ("GET", ["api", "test", "clock"]) => {
                return Response::json(200, &json!({"now": rfc3339(now)}))
            }
            ("POST", ["api", "test", "clock"]) => {
                let n = r
                    .json()
                    .and_then(|v| v.get("advance_seconds").and_then(Value::as_i64))
                    .unwrap_or(0);
                st.offset += n.max(0);
                self.jobs(st);
                return Response::json(200, &json!({"now": rfc3339(st.now())}));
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
                let Some(d) = st.docs.get(*id) else {
                    return not_found();
                };
                let sockets = st.sockets.values().filter(|s| s.doc == *id).count();
                return Response::json(
                    200,
                    &json!({
                        "log_seq": d.log_seq, "snapshot_seq": 0, "log_rows": d.log_seq,
                        "log_bytes": 0, "snapshot_bytes": d.snapshot.len(), "trimmed": false,
                        "sockets": sockets,
                        "version": d.versions.last().map(|v| v.n),
                        "unsealed": d.unsealed,
                    }),
                );
            }
            ("POST" | "GET" | "DELETE", ["mcp"]) => return self.mcp(st, r),
            _ => {}
        }
        let caller = match self.caller(st, r) {
            Ok(c) => c,
            Err(resp) => return resp,
        };
        // The agent routes of 09.
        if let ["api", "documents", id, rest @ ..] = seg.as_slice() {
            let agent = matches!(
                (m, rest),
                ("GET", ["pages"])
                    | ("GET", ["pages", _, "outline" | "elements" | "image"])
                    | ("GET", ["export"])
                    | ("POST", ["ops"])
            );
            if agent {
                return self.agent_route(st, r, &caller, id, rest);
            }
        }
        let (user, sid) = match &caller {
            Caller::None => return err(401, "unauthenticated", "sign in"),
            Caller::Session { sid, user } => (user.clone(), Some(sid.clone())),
            Caller::Token(i) => (st.tokens[*i].user.clone(), None),
        };
        if let Some(sid) = &sid {
            if !matches!(m, "GET" | "HEAD") && !self.csrf_ok(st, r, sid) {
                return err(403, "csrf", "the CSRF header or Origin is missing");
            }
        }
        let session_only = || err(403, "forbidden", "a signed-in session only");
        match (m, seg.as_slice()) {
            ("GET", ["api", "me"]) => {
                let Some(u) = st.users.get(&user) else {
                    return err(401, "unauthenticated", "sign in");
                };
                let csrf = sid
                    .as_ref()
                    .and_then(|s| st.sessions.get(s))
                    .map(|s| s.csrf.clone());
                Response::json(
                    200,
                    &json!({
                        "id": u.id, "email": u.email, "name": u.name, "avatar_url": null,
                        "admin": u.admin, "csrf": csrf, "identities": [],
                        "usage": {"documents": 0, "bytes": 0},
                        "quota": {"documents": self.setup.quota_documents, "bytes": self.setup.quota_bytes},
                    }),
                )
            }
            ("GET", ["api", "documents"]) => {
                let mut list: Vec<(i64, Value)> = Vec::new();
                for d in st.docs.values() {
                    let Ok((role, _)) = self.access(st, &caller, &d.id) else {
                        continue;
                    };
                    list.push((d.updated, self.meta(st, d, role)));
                }
                list.sort_by_key(|(t, _)| -t);
                Response::json(
                    200,
                    &Value::Array(list.into_iter().map(|(_, v)| v).collect()),
                )
            }
            ("POST", ["api", "documents"]) => {
                if let Caller::Token(i) = &caller {
                    let k = &st.tokens[*i];
                    if !k.edit || k.documents.is_some() {
                        return err(403, "forbidden", "an edit token for all documents");
                    }
                }
                let title = r
                    .header("x-diagrove-title")
                    .map(http::decode_pct)
                    .unwrap_or_else(|| "Untitled".into());
                match self.create_document(st, &user, &title, &r.body) {
                    Ok(id) => Response::json(201, &json!({"id": id, "version": 1})),
                    Err(resp) => resp,
                }
            }
            ("GET", ["api", "documents", id]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                self.seal(st, id);
                let d = &st.docs[*id];
                let v = d.versions.last().map(|v| (v.n, v.text.clone()));
                let (n, text) = v.unwrap_or_default();
                Response::new(200)
                    .with("Content-Type", "application/xml")
                    .with("ETag", &format!("\"{n}\""))
                    .with("X-Diagrove-Role", role.name())
                    .with("X-Diagrove-Title", &http::encode(&d.title))
                    .body(text)
            }
            ("GET", ["api", "documents", id, "meta"]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                self.seal(st, id);
                Response::json(200, &self.meta(st, &st.docs[*id], role))
            }
            ("DELETE", ["api", "documents", id]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                if sid.is_none() || role != Role::Owner {
                    return err(403, "forbidden", "the owner's session only");
                }
                st.docs.remove(*id);
                Response::new(204)
            }
            ("GET", ["api", "documents", id, "versions"]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                if role < Role::Editor {
                    return err(403, "forbidden", "editors and up");
                }
                self.seal(st, id);
                let d = &st.docs[*id];
                let list: Vec<Value> = d
                    .versions
                    .iter()
                    .rev()
                    .map(|v| {
                        json!({
                            "version": v.n, "kind": v.kind, "name": null, "restored_from": null,
                            "created_at": rfc3339(v.created_at), "size": v.text.len(),
                            "authors": v.authors.iter().map(|a| self.author_json(st, a)).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["api", "documents", id, "grants"]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                if sid.is_none() || role != Role::Owner {
                    return err(403, "forbidden", "the owner's session only");
                }
                let body = r.json().unwrap_or(Value::Null);
                let email = body
                    .get("email")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                let Some(role) = body
                    .get("role")
                    .and_then(Value::as_str)
                    .and_then(Role::parse)
                else {
                    return err(422, "invalid", "role");
                };
                let Some(to) = st.users.values().find(|u| u.email == email) else {
                    return err(422, "invalid", "the stub grants to existing accounts only");
                };
                let to = to.id.clone();
                let gid = random_id(9);
                st.grants.push(Grant {
                    id: gid.clone(),
                    doc: (*id).to_owned(),
                    user: to,
                    role,
                });
                Response::json(
                    201,
                    &json!({"id": gid, "user": null, "email": email, "role": role.name(), "pending": false}),
                )
            }
            ("DELETE", ["api", "documents", id, "grants", grant]) => {
                let role = match self.access(st, &caller, id) {
                    Ok((role, _)) => role,
                    Err(resp) => return resp,
                };
                if sid.is_none() || role != Role::Owner {
                    return err(403, "forbidden", "the owner's session only");
                }
                let before = st.grants.len();
                st.grants.retain(|g| !(g.doc == *id && g.id == *grant));
                if st.grants.len() == before {
                    return not_found();
                }
                Response::new(204)
            }
            ("POST", ["api", "tokens"]) => {
                if sid.is_none() {
                    return session_only();
                }
                let body = r.json().unwrap_or(Value::Null);
                let scope = body.get("scope").and_then(Value::as_str).unwrap_or("");
                if !matches!(scope, "read" | "edit") {
                    return err(422, "invalid", "scope");
                }
                let documents = body.get("documents").and_then(Value::as_array).map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                });
                let expires = body
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339);
                let id = random_id(9);
                let secret = format!("dgv_{}", random_id(32));
                let name = body
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("token")
                    .to_owned();
                st.tokens.push(Token {
                    id: id.clone(),
                    secret: secret.clone(),
                    user,
                    name: name.clone(),
                    edit: scope == "edit",
                    documents: documents.clone(),
                    expires,
                    revoked: false,
                });
                Response::json(
                    201,
                    &json!({
                        "id": id, "name": name, "scope": scope, "documents": documents,
                        "created_at": rfc3339(now), "last_used_at": null,
                        "expires_at": expires.map(rfc3339), "token": secret,
                    }),
                )
            }
            ("DELETE", ["api", "tokens", id]) => {
                if sid.is_none() {
                    return session_only();
                }
                match st.tokens.iter_mut().find(|k| k.id == *id && k.user == user) {
                    Some(k) => {
                        k.revoked = true;
                        Response::new(204)
                    }
                    None => not_found(),
                }
            }
            ("POST", ["api", "admin", "users", id, "disable"]) => {
                if sid.is_none() || st.users.get(&user).is_none_or(|u| !u.admin) {
                    return err(403, "forbidden", "an admin's session only");
                }
                match st.users.get_mut(*id) {
                    Some(u) => {
                        u.disabled = true;
                        Response::new(204)
                    }
                    None => not_found(),
                }
            }
            _ => not_found(),
        }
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

    fn callback(&self, st: &mut State, r: &Request) -> Response {
        let refused = |why: &str| Response::redirect(&format!("/auth/refused?reason={why}"));
        let (Some(code), Some(state)) = (r.param("code"), r.param("state")) else {
            return refused("state_invalid");
        };
        let Some(return_to) = st.pending.remove(&state) else {
            return refused("state_invalid");
        };
        let Some(token_url) = Url::parse(&format!("{}/token", self.setup.oidc_issuer())) else {
            return refused("provider_error");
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
            return refused("provider_error");
        };
        let email = claims
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        if email.is_empty() || claims.get("email_verified") != Some(&Value::Bool(true)) {
            return refused("email_unverified");
        }
        let uid = match st.users.values().find(|u| u.email == email) {
            Some(u) => {
                if u.disabled {
                    return refused("disabled");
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
                user: uid,
                csrf: random_id(16),
            },
        );
        Response::redirect(&return_to).with(
            "Set-Cookie",
            &format!("diagrove_session={sid}; Path=/; HttpOnly; SameSite=Lax"),
        )
    }

    /// The batch buckets of 08 "Limits": one save per batch, per user and
    /// per token.
    pub(crate) fn batch_rate(&self, st: &mut State, user: &str, token: Option<&str>) -> bool {
        if self.has(Fault::NoRateLimit) {
            return true;
        }
        let mut ok = self.rate(st, format!("save:{user}"), SAVE_RATE_COUNT);
        if let Some(t) = token {
            ok &= self.rate(st, format!("token:{t}"), 600);
        }
        ok
    }
}
