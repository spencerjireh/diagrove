//! The reference stub: an in-memory server that implements the HTTP API
//! contract of 08 as the judge reads it, written only to prove the judge.
//! With no fault switched on it must pass every case; with any one switched
//! on, at least one case must fail. It is not a model for the real server:
//! no database, no persistence, one lock around everything.

pub mod fault;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

pub use fault::{Fault, FAULTS};

use crate::http::{self, Request, Response, Server, Url};
use crate::jwt::{self, pkce_challenge, random_id, sha256_hex};
use crate::setup::{Setup, ADMIN_EMAIL, GITHUB, OIDC, SECOND_ADMIN_EMAIL};
use crate::time::{rfc3339, system_now, DAY};
use crate::zip;

pub const MAX_DOCUMENT: usize = 10 * 1024 * 1024;
const IDLE: i64 = 14 * DAY;
const ABSOLUTE: i64 = 30 * DAY;
const RETENTION: i64 = 30 * DAY;
const SESSION_COOKIE: &str = "diagrove_session";
const AUTH_COOKIE: &str = "diagrove_auth";

/// Requests per minute per bucket in the stub.
const LIMITS: &[(&str, u32)] = &[
    ("signin", 300),
    ("callback", 300),
    ("save", 30),
    ("upload", 30),
    ("share", 30),
    ("token", 50),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Role {
    Viewer,
    Commenter,
    Editor,
    Owner,
}

impl Role {
    fn name(self) -> &'static str {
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

struct User {
    id: String,
    email: String,
    name: String,
    admin: bool,
    disabled: bool,
    deleted_at: Option<i64>,
    created_at: i64,
}

struct Identity {
    provider: String,
    subject: String,
    email: Option<String>,
    user: String,
}

struct Session {
    user: String,
    created: i64,
    last_seen: i64,
    csrf: String,
}

struct Pending {
    provider: String,
    verifier: Option<String>,
    nonce: String,
    return_to: String,
    link_user: Option<String>,
    created: i64,
}

struct Doc {
    id: String,
    owner: String,
    title: String,
    version: u64,
    versions: Vec<Vec<u8>>,
    updated: i64,
    images: Vec<String>,
}

impl Doc {
    fn text(&self) -> &[u8] {
        self.versions.last().map_or(&[][..], Vec::as_slice)
    }
    fn etag(&self) -> String {
        self.version.to_string()
    }
}

struct Grant {
    id: String,
    doc: String,
    user: Option<String>,
    email: String,
    role: String,
}

struct Link {
    id: String,
    doc: String,
    role: String,
    expires_at: Option<i64>,
    revoked: bool,
}

struct Token {
    id: String,
    user: String,
    name: String,
    edit: bool,
    docs: Option<Vec<String>>,
    hash: String,
    created: i64,
    last_used: Option<i64>,
    expires_at: Option<i64>,
    revoked: bool,
    audit_day: Option<i64>,
    /// Kept only when the token-in-response fault is on.
    shown: Option<String>,
}

struct Invite {
    id: String,
    email: String,
    created: i64,
    used: Option<i64>,
}

struct Image {
    bytes: Vec<u8>,
    kind: &'static str,
}

#[derive(Default)]
struct State {
    offset: i64,
    users: BTreeMap<String, User>,
    identities: Vec<Identity>,
    sessions: HashMap<String, Session>,
    pending: HashMap<String, Pending>,
    docs: BTreeMap<String, Doc>,
    grants: BTreeMap<String, Grant>,
    links: BTreeMap<String, Link>,
    tokens: BTreeMap<String, Token>,
    images: HashMap<String, Image>,
    signup: String,
    signup_allow: Vec<String>,
    public_links: bool,
    blocked: BTreeMap<String, i64>,
    invites: BTreeMap<String, Invite>,
    audit: Vec<Value>,
    rate: HashMap<(String, String), (i64, u32)>,
    log: Vec<String>,
    seq: u64,
}

pub struct Stub {
    setup: Setup,
    faults: HashSet<Fault>,
    state: Mutex<State>,
}

/// A running stub; dropping it stops the server.
pub struct Running {
    pub stub: Arc<Stub>,
    _server: Server,
}

#[derive(Clone, PartialEq, Eq)]
enum Caller {
    Anon,
    Session(String),
    Token(String),
}

fn err(status: u16, code: &str, message: &str) -> Response {
    Response::json(status, &json!({"error": code, "message": message}))
}

fn not_found() -> Response {
    err(404, "not_found", "not found")
}

fn local_path(p: &str) -> bool {
    p.starts_with('/') && !p.starts_with("//") && !p.starts_with("/\\") && !p.contains("://")
}

fn email_domain(email: &str) -> String {
    email.rsplit('@').next().unwrap_or("").to_ascii_lowercase()
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).contains("<svg") {
        Some("image/svg+xml")
    } else {
        None
    }
}

impl Stub {
    /// Starts a stub for `setup` (whose public URL names the stub's own port).
    pub fn start(setup: &Setup, faults: &[Fault]) -> Result<Running, String> {
        let url = Url::parse(&setup.public_url).ok_or("public URL is not http://")?;
        let listener = std::net::TcpListener::bind(format!(
            "{}:{}",
            url.host.trim_matches(['[', ']']),
            url.port
        ))
        .map_err(|e| format!("stub cannot listen on {}: {e}", setup.public_url))?;
        Stub::serve(setup, listener, faults)
    }

    /// Starts a stub on a listener already bound to the port `setup`'s public
    /// URL names.
    pub fn serve(
        setup: &Setup,
        listener: std::net::TcpListener,
        faults: &[Fault],
    ) -> Result<Running, String> {
        let stub = Arc::new(Stub {
            setup: setup.clone(),
            faults: faults.iter().copied().collect(),
            state: Mutex::new(State {
                signup: "open".into(),
                public_links: true,
                ..Default::default()
            }),
        });
        let s = stub.clone();
        let server = Server::serve(listener, Arc::new(move |r| s.handle(r)))
            .map_err(|e| format!("stub cannot listen on {}: {e}", setup.public_url))?;
        Ok(Running {
            stub,
            _server: server,
        })
    }

    fn has(&self, f: Fault) -> bool {
        self.faults.contains(&f)
    }

    /// The stub's log, one line per request.
    pub fn log(&self) -> String {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.log.join("\n")
    }

    fn handle(&self, r: Request) -> Response {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = system_now() + st.offset;
        self.purge(&mut st, now);
        let ip = client_ip(&r);
        let mut resp = self.route(&mut st, &r, now, &ip);
        resp.headers
            .push(("X-Content-Type-Options".into(), "nosniff".into()));
        resp.headers
            .push(("Referrer-Policy".into(), "no-referrer".into()));
        let mut line = format!("{} {} {} {}", ip, r.method, r.path(), resp.status);
        if self.has(Fault::TokenInLog) {
            if let Some(a) = r.header("authorization") {
                line.push_str(&format!(" auth={a}"));
            }
        }
        st.log.push(line);
        resp
    }

    #[allow(clippy::too_many_arguments)]
    fn audit(
        &self,
        st: &mut State,
        now: i64,
        ip: &str,
        actor: (&str, Option<&str>),
        action: &str,
        target: Option<&str>,
        detail: Value,
    ) {
        st.seq += 1;
        let row = json!({
            "seq": st.seq,
            "time": rfc3339(now),
            "actor": {"kind": actor.0, "id": actor.1},
            "ip": ip,
            "action": action,
            "target": target,
            "detail": detail,
        });
        st.audit.push(row);
    }

    fn purge(&self, st: &mut State, now: i64) {
        if self.has(Fault::NoPurge) {
            return;
        }
        let retention = if self.has(Fault::PurgeEarly) {
            DAY
        } else {
            RETENTION
        };
        let due: Vec<String> = st
            .users
            .values()
            .filter(|u| u.deleted_at.is_some_and(|t| now >= t + retention))
            .map(|u| u.id.clone())
            .collect();
        for u in due {
            delete_content(st, &u);
        }
    }

    /// Fixed one-minute windows per (bucket, key). `Err` is the 429.
    fn limit(&self, st: &mut State, now: i64, bucket: &str, key: &str) -> Result<(), Response> {
        if bucket == "save" && self.has(Fault::NoRateLimit) {
            return Ok(());
        }
        let max = LIMITS
            .iter()
            .find(|(b, _)| *b == bucket)
            .map_or(u32::MAX, |(_, m)| *m);
        let window = now.div_euclid(60);
        let e = st
            .rate
            .entry((bucket.to_owned(), key.to_owned()))
            .or_insert((window, 0));
        if e.0 != window {
            *e = (window, 0);
        }
        e.1 += 1;
        if e.1 > max {
            let mut resp = err(429, "rate_limited", "too many requests");
            if !self.has(Fault::NoRetryAfter) {
                let wait = 60 - now.rem_euclid(60);
                resp.headers.push(("Retry-After".into(), wait.to_string()));
            }
            return Err(resp);
        }
        Ok(())
    }

    fn session_cookie(&self, sid: &str) -> String {
        let http_only = if self.has(Fault::CookieNotHttpOnly) {
            ""
        } else {
            " HttpOnly;"
        };
        format!("{SESSION_COOKIE}={sid};{http_only} Secure; SameSite=Lax; Path=/")
    }

    /// Who is calling: a token, a session or nobody. `Err` is the answer to a
    /// credential that does not work.
    fn caller(&self, st: &mut State, r: &Request, now: i64) -> Result<Caller, Response> {
        if let Some(auth) = r.header("authorization") {
            let Some(token) = auth.strip_prefix("Bearer ") else {
                return Err(err(401, "unauthenticated", "bad authorization"));
            };
            let hash = sha256_hex(token.trim().as_bytes());
            let Some(id) = st
                .tokens
                .values()
                .find(|t| t.hash == hash)
                .map(|t| t.id.clone())
            else {
                return Err(err(401, "unauthenticated", "unknown token"));
            };
            let t = &st.tokens[&id];
            let user_ok = st.users.get(&t.user).is_some_and(|u| {
                !u.disabled
                    || (self.has(Fault::DeletionKeepsTokens) && u.deleted_at.is_some())
                    || (self.has(Fault::DisabledUserTokenWorks) && u.deleted_at.is_none())
            });
            if (t.revoked && !self.has(Fault::RevokedTokenWorks))
                || (t.expires_at.is_some_and(|e| now >= e) && !self.has(Fault::ExpiredTokenWorks))
            {
                return Err(err(401, "unauthenticated", "token not valid"));
            }
            if !user_ok {
                return Err(err(403, "disabled", "account disabled"));
            }
            return Ok(Caller::Token(id));
        }
        let Some(sid) = r.cookie(SESSION_COOKIE) else {
            return Ok(Caller::Anon);
        };
        let Some(s) = st.sessions.get(&sid) else {
            return Ok(Caller::Anon);
        };
        let idle = now - s.last_seen > IDLE && !self.has(Fault::NoIdleExpiry);
        let old = now - s.created > ABSOLUTE && !self.has(Fault::NoAbsoluteExpiry);
        let disabled = st.users.get(&s.user).is_none_or(|u| u.disabled)
            && !self.has(Fault::DisableKeepsSessions);
        if idle || old || disabled {
            st.sessions.remove(&sid);
            return Ok(Caller::Anon);
        }
        let s = st.sessions.get_mut(&sid).expect("present");
        s.last_seen = now;
        Ok(Caller::Session(sid))
    }

    fn csrf_ok(&self, st: &State, r: &Request, sid: &str) -> bool {
        if matches!(r.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
            return true;
        }
        let header_ok = self.has(Fault::CsrfNotChecked)
            || r.header("x-diagrove-csrf") == st.sessions.get(sid).map(|s| s.csrf.as_str());
        let origin_ok = self.has(Fault::OriginNotChecked)
            || r.header("origin")
                .is_none_or(|o| o.trim_end_matches('/') == self.setup.public_url);
        header_ok && origin_ok
    }

    fn route(&self, st: &mut State, r: &Request, now: i64, ip: &str) -> Response {
        if r.body.len() > MAX_DOCUMENT && !self.has(Fault::NoSizeCap) {
            return err(413, "too_large", "request body over 10 MB");
        }
        let path = r.path().to_owned();
        let seg: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let m = r.method.as_str();
        // Routes that need no caller ignore Authorization (08 fourth amendment).
        let public = matches!(
            (m, seg.as_slice()),
            ("GET", ["healthz" | "version.json"])
                | ("GET", ["auth", "providers"])
                | ("GET", ["auth", _, "start"])
                | ("GET", ["s", _])
                | ("GET", ["api", "links", _, "document"])
        );
        if public
            && r.header("authorization").is_some()
            && self.has(Fault::PublicRouteRefusesDeadToken)
        {
            if let Err(resp) = self.caller(st, r, now) {
                return resp;
            }
        }
        match (m, seg.as_slice()) {
            ("GET", ["healthz"]) => return Response::text(200, "ok"),
            ("GET", ["version.json"]) => {
                return Response::json(200, &json!({"commit": "stub", "built": rfc3339(now)}))
            }
            ("GET", ["auth", "providers"]) => {
                return Response::json(
                    200,
                    &json!([{"id": OIDC, "name": "Judge OIDC"}, {"id": GITHUB, "name": "Judge GitHub"}]),
                )
            }
            ("GET", ["auth", "refused"]) => return editor_page(),
            ("GET", ["auth", p, "start"]) => return self.sign_in_start(st, r, now, ip, p, None),
            ("GET", ["auth", p, "callback"]) => return self.callback(st, r, now, ip, p),
            ("GET", ["api", "test", "clock"]) => {
                return Response::json(200, &json!({"now": rfc3339(now)}))
            }
            ("POST", ["api", "test", "clock"]) => {
                let n = r
                    .json()
                    .and_then(|v| v.get("advance_seconds").and_then(Value::as_i64))
                    .unwrap_or(-1);
                if n < 0 {
                    return err(400, "invalid", "advance_seconds");
                }
                st.offset += n;
                let now = now + n;
                self.purge(st, now);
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
                    .filter(|row| row["seq"].as_u64().unwrap_or(0) > after)
                    .cloned()
                    .collect();
                return Response::json(200, &json!({"rows": rows}));
            }
            ("GET", ["s", link]) => return self.share_link(st, r, now, ip, link),
            ("GET", ["api", "links", link, "document"]) => {
                let link = link.to_string();
                return match self.live_link(st, &link, now) {
                    Some(l)
                        if l.role == "viewer"
                            && (st.public_links || self.has(Fault::PublicLinksIgnored)) =>
                    {
                        let d = &st.docs[&l.doc];
                        Response::new(200)
                            .with("Content-Type", "application/xml")
                            .with("X-Diagrove-Title", &title_header(&d.title))
                            .body(d.text().to_vec())
                    }
                    _ => not_found(),
                };
            }
            _ => {}
        }

        let caller = match self.caller(st, r, now) {
            Ok(c) => c,
            Err(resp) => return resp,
        };
        let (user, token) = match caller {
            Caller::Anon => return err(401, "unauthenticated", "sign in"),
            Caller::Session(sid) => {
                if !self.csrf_ok(st, r, &sid) {
                    return err(403, "csrf", "missing or wrong CSRF header or Origin");
                }
                (st.sessions[&sid].user.clone(), None)
            }
            Caller::Token(tid) => {
                let tid = tid.as_str();
                if let Err(resp) = self.limit(st, now, "token", tid) {
                    return resp;
                }
                let t = st.tokens.get_mut(tid).expect("token");
                t.last_used = Some(now);
                let day = now.div_euclid(DAY);
                let first_today = t.audit_day != Some(day);
                t.audit_day = Some(day);
                let user = t.user.clone();
                if first_today {
                    self.audit(
                        st,
                        now,
                        ip,
                        ("token", Some(tid)),
                        "token_used",
                        Some(tid),
                        json!({}),
                    );
                }
                (user, Some(tid.to_owned()))
            }
        };
        let session_only = |stub: &Stub| token.is_some() && !stub.has(Fault::TokenOnSessionRoutes);
        let actor_kind = if token.is_some() { "token" } else { "user" };
        let actor_id = token.clone().unwrap_or_else(|| user.clone());
        let ctx = Ctx {
            user: &user,
            token: token.as_deref(),
            now,
            ip,
            actor: (actor_kind, actor_id.as_str()),
        };

        match (m, seg.as_slice()) {
            ("POST", ["auth", p, "link", "start"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                let resp = self.sign_in_start(st, r, now, ip, p, Some(user.clone()));
                if !resp.is_redirect() {
                    return resp;
                }
                let url = resp.header("location").unwrap_or_default().to_owned();
                let cookies: Vec<String> = resp
                    .headers_named("set-cookie")
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                let mut out = Response::json(200, &json!({"url": url}));
                for c in cookies {
                    out = out.with("Set-Cookie", &c);
                }
                out
            }
            ("POST", ["auth", "logout"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                if let Some(sid) = r.cookie(SESSION_COOKIE) {
                    if !self.has(Fault::LogoutKeepsSession) {
                        st.sessions.remove(&sid);
                    }
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "sign_out",
                    Some(&user),
                    json!({}),
                );
                Response::new(204).with(
                    "Set-Cookie",
                    &format!(
                        "{SESSION_COOKIE}=; Max-Age=0; HttpOnly; Secure; SameSite=Lax; Path=/"
                    ),
                )
            }
            ("GET", ["api", "me"]) => self.me(st, &ctx, r),
            ("POST", ["api", "me", "export"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                self.export(st, &user)
            }
            ("DELETE", ["api", "me"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                let confirm = r
                    .json()
                    .and_then(|v| {
                        v.get("confirm_email")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let u = st.users.get_mut(&user).expect("user");
                if !confirm.eq_ignore_ascii_case(&u.email) {
                    return err(400, "invalid", "confirm_email does not match");
                }
                u.disabled = true;
                u.deleted_at = Some(now);
                st.sessions.retain(|_, s| s.user != user);
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "account_deleted",
                    Some(&user),
                    json!({}),
                );
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "account_disabled",
                    Some(&user),
                    json!({}),
                );
                Response::new(204)
            }
            ("GET", ["api", "documents"]) => self.list(st, &ctx, r),
            ("POST", ["api", "documents"]) => self.create(st, &ctx, r),
            ("GET", ["api", "documents", id]) => {
                let role = match self.need(st, &ctx, id, Role::Viewer, false) {
                    Ok(r) => r,
                    Err(e) => return e,
                };
                let d = &st.docs[*id];
                Response::new(200)
                    .with("Content-Type", "application/xml")
                    .with("ETag", &format!("\"{}\"", d.etag()))
                    .with("X-Diagrove-Role", role.name())
                    .with("X-Diagrove-Title", &title_header(&d.title))
                    .body(d.text().to_vec())
            }
            ("GET", ["api", "documents", id, "meta"]) => {
                match self.need(st, &ctx, id, Role::Viewer, false) {
                    Ok(role) => Response::json(200, &meta(st, id, role)),
                    Err(e) => e,
                }
            }
            ("PUT", ["api", "documents", id]) => self.save(st, &ctx, r, id),
            ("PATCH", ["api", "documents", id]) => {
                if token.is_some() && self.has(Fault::TokenMayNotRename) {
                    return err(403, "forbidden", "tokens cannot rename");
                }
                let role = match self.need(st, &ctx, id, Role::Editor, true) {
                    Ok(r) => r,
                    Err(e) => return e,
                };
                let Some(title) = r
                    .json()
                    .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_owned))
                else {
                    return err(400, "invalid", "title");
                };
                let d = st.docs.get_mut(*id).expect("doc");
                d.title = title;
                d.updated = now;
                Response::json(200, &meta(st, id, role))
            }
            ("DELETE", ["api", "documents", id]) => {
                if token.is_some() && !self.has(Fault::TokenMayDelete) {
                    return err(403, "forbidden", "tokens cannot delete documents");
                }
                if let Err(e) = self.need(st, &ctx, id, Role::Owner, true) {
                    return e;
                }
                remove_doc(st, id);
                Response::new(204)
            }
            ("POST", ["api", "documents", id, "images"]) => self.upload(st, &ctx, r, id),
            ("GET", ["api", "images", hash]) => {
                let hash = hash.to_string();
                let Some(img) = st.images.get(&hash) else {
                    return not_found();
                };
                let refs: Vec<String> = st
                    .docs
                    .values()
                    .filter(|d| d.images.contains(&hash))
                    .map(|d| d.id.clone())
                    .collect();
                let readable = self.has(Fault::ImageReadableByAnyone)
                    || refs.iter().any(|d| self.role(st, &ctx, d).is_some());
                if !readable {
                    return not_found();
                }
                let mut resp = Response::new(200)
                    .with("Content-Type", img.kind)
                    .body(img.bytes.clone());
                if img.kind == "image/svg+xml" && !self.has(Fault::SvgWithoutCsp) {
                    resp = resp.with("Content-Security-Policy", "sandbox");
                }
                resp
            }
            ("GET", ["api", "documents", id, "grants"]) => {
                if token.is_some() && !self.has(Fault::TokenMayReadGrants) {
                    return err(403, "forbidden", "tokens cannot read grants");
                }
                if let Err(e) = self.need(st, &ctx, id, Role::Editor, false) {
                    return e;
                }
                let list: Vec<Value> = st
                    .grants
                    .values()
                    .filter(|g| g.doc == *id)
                    .map(|g| grant_json(st, g))
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["api", "documents", id, "grants"]) => self.add_grant(st, &ctx, r, id),
            ("PATCH", ["api", "documents", id, "grants", g]) => {
                if let Err(e) = self.owner_session(st, &ctx, id) {
                    return e;
                }
                if let Err(e) = self.limit(st, now, "share", &user) {
                    return e;
                }
                let Some(role) = r
                    .json()
                    .and_then(|v| v.get("role").and_then(Value::as_str).map(str::to_owned))
                    .filter(|r| Role::parse(r).is_some())
                else {
                    return err(422, "invalid", "role");
                };
                match st.grants.get_mut(*g).filter(|x| x.doc == *id) {
                    Some(gr) => gr.role = role,
                    None => return not_found(),
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "grant_changed",
                    Some(id),
                    json!({"grant": g}),
                );
                Response::json(200, &grant_json(st, &st.grants[*g]))
            }
            ("DELETE", ["api", "documents", id, "grants", g]) => {
                if let Err(e) = self.owner_session(st, &ctx, id) {
                    return e;
                }
                if let Err(e) = self.limit(st, now, "share", &user) {
                    return e;
                }
                if st.grants.get(*g).is_none_or(|x| x.doc != *id) {
                    return not_found();
                }
                st.grants.remove(*g);
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "grant_removed",
                    Some(id),
                    json!({"grant": g}),
                );
                Response::new(204)
            }
            ("GET", ["api", "documents", id, "links"]) => {
                if token.is_some() && !self.has(Fault::TokenMayReadLinks) {
                    return err(403, "forbidden", "tokens cannot read links");
                }
                if let Err(e) = self.owner_role(st, &ctx, id) {
                    return e;
                }
                let list: Vec<Value> = st
                    .links
                    .values()
                    .filter(|l| l.doc == *id)
                    .map(|l| self.link_json(l))
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["api", "documents", id, "links"]) => {
                if let Err(e) = self.owner_session(st, &ctx, id) {
                    return e;
                }
                if let Err(e) = self.limit(st, now, "share", &user) {
                    return e;
                }
                let body = r.json().unwrap_or(Value::Null);
                let role = body.get("role").and_then(Value::as_str).unwrap_or("");
                if role != "viewer" && role != "editor" {
                    return err(422, "invalid", "role");
                }
                let expires_at = match body.get("expires_at") {
                    None | Some(Value::Null) => None,
                    Some(v) => match v.as_str().and_then(crate::time::parse_rfc3339) {
                        Some(t) => Some(t),
                        None => return err(422, "invalid", "expires_at"),
                    },
                };
                let link = Link {
                    id: jwt::b64url(&jwt::random_bytes(32)),
                    doc: id.to_string(),
                    role: role.to_owned(),
                    expires_at,
                    revoked: false,
                };
                let out = self.link_json(&link);
                st.links.insert(link.id.clone(), link);
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "link_created",
                    Some(id),
                    json!({}),
                );
                Response::json(201, &out)
            }
            ("DELETE", ["api", "documents", id, "links", l]) => {
                if let Err(e) = self.owner_session(st, &ctx, id) {
                    return e;
                }
                if let Err(e) = self.limit(st, now, "share", &user) {
                    return e;
                }
                match st.links.get_mut(*l).filter(|x| x.doc == *id) {
                    Some(link) => link.revoked = true,
                    None => return not_found(),
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "link_revoked",
                    Some(id),
                    json!({}),
                );
                Response::new(204)
            }
            ("GET", ["api", "tokens"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                let list: Vec<Value> = st
                    .tokens
                    .values()
                    .filter(|t| t.user == user && !t.revoked)
                    .map(|t| self.token_json(t, None))
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["api", "tokens"]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                self.create_token(st, &ctx, r)
            }
            ("DELETE", ["api", "tokens", t]) => {
                if session_only(self) {
                    return err(403, "forbidden", "session only");
                }
                match st
                    .tokens
                    .get_mut(*t)
                    .filter(|x| x.user == user && !x.revoked)
                {
                    Some(tok) => tok.revoked = true,
                    None => return not_found(),
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&user)),
                    "token_revoked",
                    Some(t),
                    json!({}),
                );
                Response::new(204)
            }
            (_, ["api", "admin", ..]) => {
                if token.is_some() {
                    return err(403, "forbidden", "admin routes take a session");
                }
                if !st.users[&user].admin && !self.has(Fault::AdminNotChecked) {
                    return err(403, "forbidden", "admins only");
                }
                self.admin(st, &ctx, r, &seg[2..])
            }
            _ => not_found(),
        }
    }

    fn me(&self, st: &State, ctx: &Ctx, r: &Request) -> Response {
        let u = &st.users[ctx.user];
        let csrf = r
            .cookie(SESSION_COOKIE)
            .filter(|_| ctx.token.is_none())
            .and_then(|sid| st.sessions.get(&sid).map(|s| s.csrf.clone()));
        let identities: Vec<Value> = st
            .identities
            .iter()
            .filter(|i| i.user == u.id)
            .map(|i| json!({"provider": i.provider, "email": i.email}))
            .collect();
        let (docs, bytes) = usage(st, &u.id);
        Response::json(
            200,
            &json!({
                "id": u.id, "email": u.email, "name": u.name, "avatar_url": null,
                "admin": u.admin, "csrf": csrf, "identities": identities,
                "usage": {"documents": docs, "bytes": bytes},
                "quota": {"documents": self.setup.quota_documents, "bytes": self.setup.quota_bytes},
            }),
        )
    }

    /// The caller's role on a document, after token restrictions.
    fn role(&self, st: &State, ctx: &Ctx, id: &str) -> Option<Role> {
        let d = st.docs.get(id)?;
        let owner_ok = st.users.get(&d.owner).is_some_and(|u| !u.disabled);
        if !owner_ok && !self.has(Fault::DisabledOwnerDocsReadable) {
            return None;
        }
        if let Some(tid) = ctx.token {
            let t = &st.tokens[tid];
            if let Some(list) = &t.docs {
                if !list.iter().any(|x| x == id) && !self.has(Fault::TokensNotScoped) {
                    return None;
                }
            }
        }
        if d.owner == ctx.user {
            return Some(Role::Owner);
        }
        st.grants
            .values()
            .filter(|g| g.doc == id && g.user.as_deref() == Some(ctx.user))
            .filter_map(|g| Role::parse(&g.role))
            .max()
    }

    fn need(
        &self,
        st: &State,
        ctx: &Ctx,
        id: &str,
        min: Role,
        write: bool,
    ) -> Result<Role, Response> {
        let Some(role) = self.role(st, ctx, id) else {
            if self.has(Fault::ForbiddenInsteadOfNotFound) && st.docs.contains_key(id) {
                return Err(err(403, "forbidden", "not allowed"));
            }
            return Err(not_found());
        };
        let viewer_may_save = (self.has(Fault::ViewerMaySave)
            || (self.has(Fault::CommenterMaySave) && role == Role::Commenter))
            && min == Role::Editor;
        if role < min && !viewer_may_save {
            return Err(err(403, "forbidden", "role too weak"));
        }
        if write {
            if let Some(tid) = ctx.token {
                if !st.tokens[tid].edit && !self.has(Fault::ReadTokenMayWrite) {
                    return Err(err(403, "forbidden", "read token"));
                }
            }
        }
        Ok(role)
    }

    /// Grant and link management: the owner, through a session.
    fn owner_session(&self, st: &State, ctx: &Ctx, id: &str) -> Result<(), Response> {
        self.owner_role(st, ctx, id)?;
        if ctx.token.is_some() {
            return Err(err(403, "forbidden", "tokens cannot manage sharing"));
        }
        Ok(())
    }

    /// The caller owns the document (whatever the credential).
    fn owner_role(&self, st: &State, ctx: &Ctx, id: &str) -> Result<(), Response> {
        let role = self.need(st, ctx, id, Role::Viewer, false)?;
        let allowed =
            role == Role::Owner || (self.has(Fault::EditorMayShare) && role == Role::Editor);
        if !allowed {
            return Err(err(403, "forbidden", "owner only"));
        }
        Ok(())
    }

    fn list(&self, st: &State, ctx: &Ctx, r: &Request) -> Response {
        let scope = r.param("scope");
        let mut out: Vec<(&Doc, Role)> = Vec::new();
        for d in st.docs.values() {
            let Some(role) = self.role(st, ctx, &d.id) else {
                continue;
            };
            let owned = role == Role::Owner;
            let keep = match scope.as_deref() {
                Some("owned") => owned,
                Some("shared") => !owned,
                _ => true,
            };
            if keep {
                out.push((d, role));
            }
        }
        out.sort_by(|a, b| b.0.updated.cmp(&a.0.updated).then(b.0.id.cmp(&a.0.id)));
        let list: Vec<Value> = out.iter().map(|(d, role)| meta(st, &d.id, *role)).collect();
        Response::json(200, &Value::Array(list))
    }

    fn check_size(&self, len: usize) -> Result<(), Response> {
        if len > MAX_DOCUMENT && !self.has(Fault::NoSizeCap) {
            return Err(err(413, "too_large", "over 10 MB"));
        }
        Ok(())
    }

    fn create(&self, st: &mut State, ctx: &Ctx, r: &Request) -> Response {
        if let Some(tid) = ctx.token {
            if !st.tokens[tid].edit && !self.has(Fault::ReadTokenMayWrite) {
                return err(403, "forbidden", "read token");
            }
            if st.tokens[tid].docs.is_some() && !self.has(Fault::ScopedTokenMayCreate) {
                return err(
                    403,
                    "forbidden",
                    "a token for a list of documents cannot create",
                );
            }
        }
        if let Err(e) = self.check_size(r.body.len()) {
            return e;
        }
        let (docs, bytes) = usage(st, ctx.user);
        let over = (docs >= self.setup.quota_documents && !self.has(Fault::QuotaNotEnforced))
            || (bytes + r.body.len() as u64 > self.setup.quota_bytes
                && !self.has(Fault::ByteQuotaNotEnforced));
        if over && !self.has(Fault::QuotaRefusalChanges) {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        let id = format!("d_{}", random_id(9));
        let title = r
            .header("x-diagrove-title")
            .map(http::decode_pct)
            .unwrap_or_else(|| "Untitled".to_owned());
        st.docs.insert(
            id.clone(),
            Doc {
                id: id.clone(),
                owner: ctx.user.to_owned(),
                title,
                version: 1,
                versions: vec![r.body.clone()],
                updated: ctx.now,
                images: Vec::new(),
            },
        );
        if over {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        Response::json(201, &json!({"id": id, "version": 1}))
    }

    fn save(&self, st: &mut State, ctx: &Ctx, r: &Request, id: &str) -> Response {
        if let Err(e) = self.need(st, ctx, id, Role::Editor, true) {
            return e;
        }
        let key = ctx.token.unwrap_or(ctx.user).to_owned();
        if ctx.token.is_none() {
            if let Err(e) = self.limit(st, ctx.now, "save", &key) {
                return e;
            }
        }
        let Some(if_match) = r.header("if-match") else {
            return err(428, "invalid", "If-Match required");
        };
        let current = st.docs[id].etag();
        if if_match.trim().trim_matches('"') != current && !self.has(Fault::StaleSaveAccepted) {
            return Response::json(
                409,
                &json!({"error": "conflict", "message": "stale version", "current_version": st.docs[id].version}),
            );
        }
        if let Err(e) = self.check_size(r.body.len()) {
            return e;
        }
        let owner = st.docs[id].owner.clone();
        let (_, bytes) = usage(st, &owner);
        let old = st.docs[id].text().len() as u64;
        if bytes - old + r.body.len() as u64 > self.setup.quota_bytes
            && !self.has(Fault::ByteQuotaNotEnforced)
        {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        let d = st.docs.get_mut(id).expect("doc");
        d.version += 1;
        d.versions.push(r.body.clone());
        d.updated = ctx.now;
        Response::json(200, &json!({"version": d.version}))
    }

    fn upload(&self, st: &mut State, ctx: &Ctx, r: &Request, id: &str) -> Response {
        if let Err(e) = self.need(st, ctx, id, Role::Editor, true) {
            return e;
        }
        if ctx.token.is_none() {
            if let Err(e) = self.limit(st, ctx.now, "upload", ctx.user) {
                return e;
            }
        }
        if let Err(e) = self.check_size(r.body.len()) {
            return e;
        }
        let Some(kind) = sniff(&r.body) else {
            return err(422, "invalid", "not an image");
        };
        let owner = st.docs[id].owner.clone();
        let hash = sha256_hex(&r.body);
        let (_, bytes) = usage(st, &owner);
        let counted = st.docs[id].images.contains(&hash);
        if !counted
            && bytes + r.body.len() as u64 > self.setup.quota_bytes
            && !self.has(Fault::ByteQuotaNotEnforced)
        {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        st.images.insert(
            hash.clone(),
            Image {
                bytes: r.body.clone(),
                kind,
            },
        );
        let d = st.docs.get_mut(id).expect("doc");
        if !counted {
            d.images.push(hash.clone());
        }
        Response::json(
            201,
            &json!({"hash": hash, "url": format!("/api/images/{hash}")}),
        )
    }

    fn add_grant(&self, st: &mut State, ctx: &Ctx, r: &Request, id: &str) -> Response {
        if let Err(e) = self.owner_session(st, ctx, id) {
            return e;
        }
        if let Err(e) = self.limit(st, ctx.now, "share", ctx.user) {
            return e;
        }
        let body = r.json().unwrap_or(Value::Null);
        let email = body
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let role = body.get("role").and_then(Value::as_str).unwrap_or("");
        if !email.contains('@') || Role::parse(role).is_none() {
            return err(422, "invalid", "email and role");
        }
        if !self.has(Fault::GrantConflictsAccepted) {
            let owner_email = &st.users[&st.docs[id].owner].email;
            let dup = st
                .grants
                .values()
                .any(|g| g.doc == id && g.email.eq_ignore_ascii_case(&email));
            if owner_email.eq_ignore_ascii_case(&email) || dup {
                return err(409, "conflict", "already has access");
            }
        }
        let user = st
            .users
            .values()
            .find(|u| u.email.eq_ignore_ascii_case(&email))
            .map(|u| u.id.clone());
        let g = Grant {
            id: format!("g_{}", random_id(9)),
            doc: id.to_owned(),
            user,
            email,
            role: role.to_owned(),
        };
        let out = grant_json(st, &g);
        st.grants.insert(g.id.clone(), g);
        self.audit(
            st,
            ctx.now,
            ctx.ip,
            ("user", Some(ctx.user)),
            "grant_added",
            Some(id),
            json!({}),
        );
        Response::json(201, &out)
    }

    fn create_token(&self, st: &mut State, ctx: &Ctx, r: &Request) -> Response {
        let body = r.json().unwrap_or(Value::Null);
        let scope = body.get("scope").and_then(Value::as_str).unwrap_or("");
        if scope != "read" && scope != "edit" {
            return err(422, "invalid", "scope");
        }
        let docs = match body.get("documents") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => Some(
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ),
            _ => return err(422, "invalid", "documents"),
        };
        let expires_at = match body.get("expires_at") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_str().and_then(crate::time::parse_rfc3339) {
                Some(t) => Some(t),
                None => return err(422, "invalid", "expires_at"),
            },
        };
        let secret = format!("dgv_{}", jwt::b64url(&jwt::random_bytes(32)));
        let t = Token {
            id: format!("t_{}", random_id(9)),
            user: ctx.user.to_owned(),
            name: body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("token")
                .to_owned(),
            edit: scope == "edit",
            docs,
            hash: sha256_hex(secret.as_bytes()),
            created: ctx.now,
            last_used: None,
            expires_at,
            revoked: false,
            audit_day: None,
            shown: self.has(Fault::TokenInResponse).then(|| secret.clone()),
        };
        let out = self.token_json(&t, Some(&secret));
        let detail = if self.has(Fault::TokenInAudit) {
            json!({"token": secret})
        } else {
            json!({})
        };
        let tid = t.id.clone();
        st.tokens.insert(tid.clone(), t);
        self.audit(
            st,
            ctx.now,
            ctx.ip,
            ("user", Some(ctx.user)),
            "token_created",
            Some(&tid),
            detail,
        );
        Response::json(201, &out)
    }

    fn token_json(&self, t: &Token, secret: Option<&str>) -> Value {
        let mut v = json!({
            "id": t.id, "name": t.name, "scope": if t.edit { "edit" } else { "read" },
            "documents": t.docs, "created_at": rfc3339(t.created),
            "last_used_at": t.last_used.map(rfc3339), "expires_at": t.expires_at.map(rfc3339),
        });
        if let Some(s) = secret {
            v["token"] = json!(s);
        } else if let Some(s) = &t.shown {
            v["token"] = json!(s);
        }
        v
    }

    fn link_json(&self, l: &Link) -> Value {
        json!({
            "id": l.id, "url": format!("{}/s/{}", self.setup.public_url, l.id), "role": l.role,
            "expires_at": l.expires_at.map(rfc3339), "revoked": l.revoked,
        })
    }

    fn live_link<'a>(&self, st: &'a State, id: &str, now: i64) -> Option<&'a Link> {
        let l = st.links.get(id)?;
        let revoked = l.revoked && !self.has(Fault::ViewLinkAfterRevoke);
        let expired = l.expires_at.is_some_and(|e| now >= e);
        let d = st.docs.get(&l.doc)?;
        let owner_ok = st.users.get(&d.owner).is_some_and(|u| !u.disabled);
        (!revoked && !expired && owner_ok).then_some(l)
    }

    fn share_link(&self, st: &mut State, r: &Request, now: i64, ip: &str, id: &str) -> Response {
        let Some(link) = self.live_link(st, id, now) else {
            return not_found();
        };
        let (doc, role) = (link.doc.clone(), link.role.clone());
        if role == "viewer" {
            return editor_page();
        }
        let user = match self.caller(st, r, now) {
            Ok(Caller::Session(sid)) => st.sessions[&sid].user.clone(),
            _ => {
                return Response::redirect(&format!("/?signin=1&return_to=/s/{id}"));
            }
        };
        let ctx = Ctx {
            user: &user,
            token: None,
            now,
            ip,
            actor: ("user", &user),
        };
        let current = self.role(st, &ctx, &doc);
        if current.is_none_or(|r| r < Role::Editor) {
            let email = st.users[&user].email.clone();
            let role = if self.has(Fault::EditLinkGivesViewer) {
                "viewer"
            } else {
                "editor"
            };
            let g = Grant {
                id: format!("g_{}", random_id(9)),
                doc: doc.clone(),
                user: Some(user.clone()),
                email,
                role: role.to_owned(),
            };
            st.grants.insert(g.id.clone(), g);
            self.audit(
                st,
                now,
                ip,
                ("user", Some(&user)),
                "grant_added",
                Some(&doc),
                json!({"via": "link"}),
            );
        }
        Response::redirect(&format!("/?doc={doc}"))
    }

    fn export(&self, st: &State, user: &str) -> Response {
        let mut entries = Vec::new();
        let mut images = BTreeSet::new();
        for d in st.docs.values().filter(|d| d.owner == user) {
            let text = if self.has(Fault::ExportStale) {
                d.versions.first().cloned().unwrap_or_default()
            } else {
                d.text().to_vec()
            };
            entries.push((format!("{}.drawio", d.id), text));
            images.extend(d.images.iter().cloned());
        }
        for h in images {
            if let Some(img) = st.images.get(&h) {
                entries.push((format!("images/{h}"), img.bytes.clone()));
            }
        }
        Response::new(200)
            .with("Content-Type", "application/zip")
            .body(zip::write(&entries))
    }

    fn admin(&self, st: &mut State, ctx: &Ctx, r: &Request, seg: &[&str]) -> Response {
        let (now, ip, me) = (ctx.now, ctx.ip, ctx.user);
        match (r.method.as_str(), seg) {
            ("GET", ["users"]) => {
                let q = r.param("q").unwrap_or_default().to_ascii_lowercase();
                let list: Vec<Value> = st
                    .users
                    .values()
                    .filter(|u| {
                        q.is_empty()
                            || u.email.to_ascii_lowercase().contains(&q)
                            || u.name.to_ascii_lowercase().contains(&q)
                    })
                    .map(|u| {
                        let (docs, bytes) = usage(st, &u.id);
                        json!({"id": u.id, "email": u.email, "name": u.name, "admin": u.admin,
                               "disabled": u.disabled, "created_at": rfc3339(u.created_at),
                               "usage": {"documents": docs, "bytes": bytes}})
                    })
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["users", id, action]) if *action == "disable" || *action == "enable" => {
                let Some(u) = st.users.get_mut(*id) else {
                    return not_found();
                };
                let disable = *action == "disable";
                u.disabled = disable;
                if !disable {
                    u.deleted_at = None;
                }
                if disable && !self.has(Fault::DisableKeepsSessions) {
                    st.sessions.retain(|_, s| s.user != *id);
                }
                let action = if disable {
                    "account_disabled"
                } else {
                    "account_enabled"
                };
                self.audit(st, now, ip, ("user", Some(me)), action, Some(id), json!({}));
                Response::new(204)
            }
            ("DELETE", ["users", id, "content"]) => {
                if !st.users.contains_key(*id) {
                    return not_found();
                }
                delete_content(st, id);
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "admin_content_deleted",
                    Some(id),
                    json!({}),
                );
                Response::new(204)
            }
            ("GET", ["settings"]) => Response::json(
                200,
                &json!({"signup": st.signup, "signup_allow": st.signup_allow, "public_links": st.public_links}),
            ),
            ("PUT", ["settings"]) => {
                let body = r.json().unwrap_or(Value::Null);
                if let Some(s) = body.get("signup").and_then(Value::as_str) {
                    if !["open", "invite", "allowlist"].contains(&s) {
                        return err(422, "invalid", "signup");
                    }
                    st.signup = s.to_owned();
                }
                if let Some(a) = body.get("signup_allow").and_then(Value::as_array) {
                    st.signup_allow = a
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_ascii_lowercase)
                        .collect();
                }
                if let Some(p) = body.get("public_links").and_then(Value::as_bool) {
                    st.public_links = p;
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "admin_settings_changed",
                    Some("settings"),
                    json!({}),
                );
                Response::json(
                    200,
                    &json!({"signup": st.signup, "signup_allow": st.signup_allow, "public_links": st.public_links}),
                )
            }
            ("GET", ["blocked-domains"]) => {
                let list: Vec<Value> = st
                    .blocked
                    .iter()
                    .map(|(d, at)| json!({"domain": d, "created_at": rfc3339(*at)}))
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("GET", ["invites"]) => {
                let list: Vec<Value> = st.invites.values().map(invite_json).collect();
                Response::json(200, &Value::Array(list))
            }
            ("POST", ["invites"]) => {
                let Some(email) = r
                    .json()
                    .and_then(|v| {
                        v.get("email")
                            .and_then(Value::as_str)
                            .map(|e| e.trim().to_ascii_lowercase())
                    })
                    .filter(|e| e.contains('@'))
                else {
                    return err(422, "invalid", "email");
                };
                let inv = Invite {
                    id: format!("i_{}", random_id(9)),
                    email,
                    created: now,
                    used: None,
                };
                let out = invite_json(&inv);
                let id = inv.id.clone();
                st.invites.insert(id.clone(), inv);
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "invite_created",
                    Some(&id),
                    json!({}),
                );
                Response::json(201, &out)
            }
            ("DELETE", ["invites", id]) => {
                if self.has(Fault::DeletedInviteAdmits) {
                    if !st.invites.contains_key(*id) {
                        return not_found();
                    }
                } else if st.invites.remove(*id).is_none() {
                    return not_found();
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "invite_deleted",
                    Some(id),
                    json!({}),
                );
                Response::new(204)
            }
            ("POST", ["blocked-domains"]) => {
                let Some(domain) = r
                    .json()
                    .and_then(|v| {
                        v.get("domain")
                            .and_then(Value::as_str)
                            .map(str::to_ascii_lowercase)
                    })
                    .filter(|d| !d.is_empty())
                else {
                    return err(422, "invalid", "domain");
                };
                st.blocked.entry(domain.clone()).or_insert(now);
                if !self.has(Fault::BlockedDomainIgnored) {
                    let hit: Vec<String> = st
                        .users
                        .values()
                        .filter(|u| email_domain(&u.email) == domain && !u.disabled)
                        .map(|u| u.id.clone())
                        .collect();
                    for u in &hit {
                        if let Some(x) = st.users.get_mut(u) {
                            x.disabled = true;
                        }
                        st.sessions.retain(|_, s| s.user != *u);
                        self.audit(
                            st,
                            now,
                            ip,
                            ("user", Some(me)),
                            "account_disabled",
                            Some(u),
                            json!({"reason": "domain_blocked"}),
                        );
                    }
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "admin_domain_blocked",
                    Some(&domain),
                    json!({}),
                );
                Response::json(
                    201,
                    &json!({"domain": domain, "created_at": rfc3339(st.blocked[&domain])}),
                )
            }
            ("DELETE", ["blocked-domains", d]) => {
                let d = http::decode(d).to_ascii_lowercase();
                if st.blocked.remove(&d).is_none() {
                    return not_found();
                }
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(me)),
                    "admin_domain_unblocked",
                    Some(&d),
                    json!({}),
                );
                Response::new(204)
            }
            _ => not_found(),
        }
    }

    fn sign_in_start(
        &self,
        st: &mut State,
        r: &Request,
        now: i64,
        ip: &str,
        provider: &str,
        link_user: Option<String>,
    ) -> Response {
        if provider != OIDC && provider != GITHUB {
            return not_found();
        }
        if let Err(e) = self.limit(st, now, "signin", ip) {
            return e;
        }
        let return_to = r.param("return_to").unwrap_or_else(|| "/".to_owned());
        if !local_path(&return_to) && !self.has(Fault::OpenReturnTo) {
            return err(400, "invalid", "return_to must be a local path");
        }
        let state = random_id(24);
        let nonce = random_id(16);
        let verifier = (!self.has(Fault::NoPkce)).then(|| random_id(32));
        let s = &self.setup;
        let (base, client, scope) = if provider == OIDC {
            (
                format!("{}/authorize", s.oidc_issuer()),
                &s.oidc_client_id,
                "openid email profile",
            )
        } else {
            (
                format!("{}/login/oauth/authorize", s.github_url()),
                &s.github_client_id,
                "read:user user:email",
            )
        };
        let mut params = vec![
            ("response_type", "code".to_owned()),
            ("client_id", client.clone()),
            ("redirect_uri", s.callback(provider)),
            ("scope", scope.to_owned()),
            ("state", state.clone()),
        ];
        if provider == OIDC {
            params.push(("nonce", nonce.clone()));
        }
        if let Some(v) = &verifier {
            params.push(("code_challenge", pkce_challenge(v)));
            params.push(("code_challenge_method", "S256".to_owned()));
        }
        let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        st.pending.insert(
            state.clone(),
            Pending {
                provider: provider.to_owned(),
                verifier,
                nonce,
                return_to,
                link_user,
                created: now,
            },
        );
        Response::redirect(&format!("{base}?{}", http::form(&pairs))).with(
            "Set-Cookie",
            &format!(
                "{AUTH_COOKIE}={state}; HttpOnly; Secure; SameSite=Lax; Path=/auth; Max-Age=600"
            ),
        )
    }

    fn refuse(
        &self,
        st: &mut State,
        now: i64,
        ip: &str,
        reason: &str,
        signup: bool,
        user: Option<&str>,
    ) -> Response {
        if !self.has(Fault::AuditMissesSignInFailure) {
            let action = if signup {
                "signup_refused"
            } else {
                "sign_in_failed"
            };
            self.audit(
                st,
                now,
                ip,
                ("anonymous", None),
                action,
                user,
                json!({"reason": reason}),
            );
        }
        Response::redirect(&format!("/auth/refused?reason={reason}")).with(
            "Set-Cookie",
            &format!("{AUTH_COOKIE}=; Max-Age=0; HttpOnly; Secure; SameSite=Lax; Path=/auth"),
        )
    }

    fn callback(
        &self,
        st: &mut State,
        r: &Request,
        now: i64,
        ip: &str,
        provider: &str,
    ) -> Response {
        if provider != OIDC && provider != GITHUB {
            return not_found();
        }
        if let Err(e) = self.limit(st, now, "callback", ip) {
            return e;
        }
        let state = r.param("state").unwrap_or_default();
        let cookie = r.cookie(AUTH_COOKIE);
        let cookie_ok =
            self.has(Fault::StateNotChecked) || cookie.as_deref() == Some(state.as_str());
        let pending = if self.has(Fault::StateReusable) {
            st.pending.get(&state).map(|p| Pending {
                provider: p.provider.clone(),
                verifier: p.verifier.clone(),
                nonce: p.nonce.clone(),
                return_to: p.return_to.clone(),
                link_user: p.link_user.clone(),
                created: p.created,
            })
        } else {
            st.pending.remove(&state)
        };
        let pending = match pending {
            Some(p) if cookie_ok && p.provider == provider && now - p.created < 600 => p,
            Some(p) if self.has(Fault::StateNotChecked) && p.provider == provider => p,
            None if self.has(Fault::StateNotChecked) && !state.is_empty() => Pending {
                provider: provider.to_owned(),
                verifier: None,
                nonce: String::new(),
                return_to: "/".to_owned(),
                link_user: None,
                created: now,
            },
            _ => return self.refuse(st, now, ip, "state_invalid", false, None),
        };
        if r.param("error").is_some() {
            return self.refuse(st, now, ip, "provider_error", false, None);
        }
        let Some(code) = r.param("code") else {
            return self.refuse(st, now, ip, "provider_error", false, None);
        };
        let who = if provider == OIDC {
            self.oidc_identity(&code, &pending, now)
        } else {
            self.github_identity(&code, &pending)
        };
        let (subject, email, name) = match who {
            Ok(x) => x,
            Err(reason) => return self.refuse(st, now, ip, reason, false, None),
        };
        let email = email.map(|e| e.to_ascii_lowercase());

        let existing = st
            .identities
            .iter()
            .find(|i| i.provider == provider && i.subject == subject)
            .map(|i| i.user.clone());
        let user = if let Some(u) = existing {
            u
        } else if let Some(l) = pending.link_user.clone() {
            let Some(e) = email.clone() else {
                return self.refuse(st, now, ip, "email_unverified", false, Some(&l));
            };
            st.identities.push(Identity {
                provider: provider.to_owned(),
                subject,
                email: Some(e),
                user: l.clone(),
            });
            self.audit(
                st,
                now,
                ip,
                ("user", Some(&l)),
                "account_linked",
                Some(&l),
                json!({"provider": provider}),
            );
            l
        } else {
            let Some(e) = email.clone() else {
                return self.refuse(st, now, ip, "email_unverified", true, None);
            };
            let matching = (!self.has(Fault::NoEmailLinking))
                .then(|| {
                    st.users
                        .values()
                        .find(|u| u.email == e)
                        .map(|u| u.id.clone())
                })
                .flatten();
            if let Some(u) = matching {
                st.identities.push(Identity {
                    provider: provider.to_owned(),
                    subject,
                    email: Some(e),
                    user: u.clone(),
                });
                self.audit(
                    st,
                    now,
                    ip,
                    ("user", Some(&u)),
                    "account_linked",
                    Some(&u),
                    json!({"provider": provider}),
                );
                u
            } else {
                if st.blocked.contains_key(&email_domain(&e))
                    && !self.has(Fault::BlockedDomainIgnored)
                {
                    return self.refuse(st, now, ip, "domain_blocked", true, None);
                }
                if !self.admitted(st, &e) {
                    return self.refuse(st, now, ip, "signup_closed", true, None);
                }
                for inv in st.invites.values_mut() {
                    if inv.email.eq_ignore_ascii_case(&e) && inv.used.is_none() {
                        inv.used = Some(now);
                    }
                }
                let id = format!("u_{}", random_id(9));
                st.users.insert(
                    id.clone(),
                    User {
                        id: id.clone(),
                        email: e.clone(),
                        name: name.clone(),
                        admin: false,
                        disabled: false,
                        deleted_at: None,
                        created_at: now,
                    },
                );
                st.identities.push(Identity {
                    provider: provider.to_owned(),
                    subject,
                    email: Some(e),
                    user: id.clone(),
                });
                id
            }
        };
        let (disabled, uemail) = {
            let u = &st.users[&user];
            (u.disabled, u.email.clone())
        };
        if st.blocked.contains_key(&email_domain(&uemail)) && !self.has(Fault::BlockedDomainIgnored)
        {
            return self.refuse(st, now, ip, "domain_blocked", false, Some(&user));
        }
        if disabled {
            return self.refuse(st, now, ip, "disabled", false, Some(&user));
        }
        if let Some(e) = &email {
            if self.is_admin_email(e) && *e == uemail {
                st.users.get_mut(&user).expect("user").admin = true;
            }
            if !self.has(Fault::PendingGrantNotClaimed) {
                for g in st.grants.values_mut() {
                    if g.user.is_none() && g.email == *e {
                        g.user = Some(user.clone());
                    }
                }
            }
        }
        let sid = jwt::b64url(&jwt::random_bytes(32));
        st.sessions.insert(
            sid.clone(),
            Session {
                user: user.clone(),
                created: now,
                last_seen: now,
                csrf: random_id(24),
            },
        );
        self.audit(
            st,
            now,
            ip,
            ("user", Some(&user)),
            "sign_in",
            Some(&user),
            json!({"provider": provider}),
        );
        let mut resp =
            Response::redirect(&pending.return_to).with("Set-Cookie", &self.session_cookie(&sid));
        if !self.has(Fault::StateReusable) {
            resp = resp.with(
                "Set-Cookie",
                &format!("{AUTH_COOKIE}=; Max-Age=0; HttpOnly; Secure; SameSite=Lax; Path=/auth"),
            );
        }
        resp
    }

    /// `DIAGROVE_ADMIN_EMAILS`.
    fn is_admin_email(&self, email: &str) -> bool {
        email.eq_ignore_ascii_case(ADMIN_EMAIL)
            || (self.setup.second_admin && email.eq_ignore_ascii_case(SECOND_ADMIN_EMAIL))
    }

    fn admitted(&self, st: &State, email: &str) -> bool {
        if self.has(Fault::SignupModeIgnored) || st.signup == "open" {
            return true;
        }
        let invited = self.is_admin_email(email)
            || st
                .grants
                .values()
                .any(|g| g.user.is_none() && g.email == email)
            || st
                .invites
                .values()
                .any(|i| i.email.eq_ignore_ascii_case(email));
        if invited {
            return true;
        }
        if st.signup == "allowlist" {
            let domain = format!("@{}", email_domain(email));
            return st
                .signup_allow
                .iter()
                .any(|a| a.eq_ignore_ascii_case(email) || a.eq_ignore_ascii_case(&domain));
        }
        false
    }

    /// Redeems the code and checks the ID token. Returns (subject, verified
    /// email, name) or a refusal reason.
    fn oidc_identity(
        &self,
        code: &str,
        p: &Pending,
        now: i64,
    ) -> Result<(String, Option<String>, String), &'static str> {
        let s = &self.setup;
        let mut fields = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", code.to_owned()),
            ("redirect_uri", s.callback(OIDC)),
            ("client_id", s.oidc_client_id.clone()),
            ("client_secret", s.oidc_client_secret.clone()),
        ];
        if let Some(v) = &p.verifier {
            fields.push(("code_verifier", v.clone()));
        }
        let pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let url = Url::parse(&format!("{}/token", s.oidc_issuer())).ok_or("provider_error")?;
        let resp = http::send(
            &url,
            "POST",
            &[(
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            )],
            http::form(&pairs).as_bytes(),
        )
        .map_err(|_| "provider_error")?;
        let body = resp.json_body().ok_or("provider_error")?;
        if resp.status != 200 {
            return Err("provider_error");
        }
        let token = body
            .get("id_token")
            .and_then(Value::as_str)
            .ok_or("provider_error")?;
        let claims = if self.has(Fault::SignatureNotChecked) {
            jwt::claims(token).ok_or("provider_error")?
        } else {
            let jwks_url =
                Url::parse(&format!("{}/jwks", s.oidc_issuer())).ok_or("provider_error")?;
            let jwks = http::send(&jwks_url, "GET", &[], b"")
                .ok()
                .and_then(|r| r.json_body())
                .ok_or("provider_error")?;
            jwt::verify(&jwks, token).map_err(|_| "provider_error")?
        };
        let str_claim = |k: &str| claims.get(k).and_then(Value::as_str).map(str::to_owned);
        if str_claim("iss").as_deref() != Some(s.oidc_issuer().as_str())
            && !self.has(Fault::IssuerNotChecked)
        {
            return Err("provider_error");
        }
        let aud_ok = match claims.get("aud") {
            Some(Value::String(a)) => *a == s.oidc_client_id,
            Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(&s.oidc_client_id)),
            _ => false,
        };
        if !aud_ok && !self.has(Fault::AudienceNotChecked) {
            return Err("provider_error");
        }
        let exp = claims.get("exp").and_then(Value::as_i64).unwrap_or(0);
        if exp <= now && !self.has(Fault::ExpiryNotChecked) {
            return Err("provider_error");
        }
        if str_claim("nonce").as_deref() != Some(p.nonce.as_str())
            && !self.has(Fault::NonceNotChecked)
        {
            return Err("provider_error");
        }
        let subject = str_claim("sub").ok_or("provider_error")?;
        let verified = claims.get("email_verified").and_then(Value::as_bool) == Some(true)
            || self.has(Fault::UnverifiedEmailAccepted);
        let email = str_claim("email").filter(|_| verified);
        let name = str_claim("name").unwrap_or_default();
        Ok((subject, email, name))
    }

    fn github_identity(
        &self,
        code: &str,
        p: &Pending,
    ) -> Result<(String, Option<String>, String), &'static str> {
        let s = &self.setup;
        let mut fields = vec![
            ("code", code.to_owned()),
            ("redirect_uri", s.callback(GITHUB)),
            ("client_id", s.github_client_id.clone()),
            ("client_secret", s.github_client_secret.clone()),
        ];
        if let Some(v) = &p.verifier {
            fields.push(("code_verifier", v.clone()));
        }
        let pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let url = Url::parse(&format!("{}/login/oauth/access_token", s.github_url()))
            .ok_or("provider_error")?;
        let resp = http::send(
            &url,
            "POST",
            &[
                (
                    "Content-Type".into(),
                    "application/x-www-form-urlencoded".into(),
                ),
                ("Accept".into(), "application/json".into()),
            ],
            http::form(&pairs).as_bytes(),
        )
        .map_err(|_| "provider_error")?;
        let token = resp
            .json_body()
            .and_then(|b| {
                b.get("access_token")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .ok_or("provider_error")?;
        let get = |path: &str| -> Result<Value, &'static str> {
            let url =
                Url::parse(&format!("{}{path}", s.github_api_url())).ok_or("provider_error")?;
            let resp = http::send(
                &url,
                "GET",
                &[
                    ("Authorization".into(), format!("Bearer {token}")),
                    ("Accept".into(), "application/vnd.github+json".into()),
                ],
                b"",
            )
            .map_err(|_| "provider_error")?;
            if resp.status != 200 {
                return Err("provider_error");
            }
            resp.json_body().ok_or("provider_error")
        };
        let user = get("/user")?;
        let emails = get("/user/emails")?;
        let subject = user
            .get("id")
            .map(|v| v.to_string().trim_matches('"').to_owned())
            .ok_or("provider_error")?;
        let pick = |e: &&Value| {
            let verified = e.get("verified").and_then(Value::as_bool) == Some(true)
                || self.has(Fault::UnverifiedEmailAccepted);
            let primary = e.get("primary").and_then(Value::as_bool) == Some(true)
                || self.has(Fault::GithubAnyVerifiedEmail);
            verified && primary
        };
        let email = emails
            .as_array()
            .and_then(|a| a.iter().find(pick))
            .and_then(|e| e.get("email").and_then(Value::as_str))
            .map(str::to_owned);
        let name = user
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        Ok((subject, email, name))
    }
}

struct Ctx<'a> {
    user: &'a str,
    token: Option<&'a str>,
    now: i64,
    ip: &'a str,
    #[allow(dead_code)]
    actor: (&'a str, &'a str),
}

fn client_ip(r: &Request) -> String {
    if r.peer.is_loopback() {
        if let Some(x) = r.header("x-forwarded-for") {
            if let Some(first) = x.split(',').next() {
                let first = first.trim();
                if !first.is_empty() {
                    return first.to_owned();
                }
            }
        }
    }
    r.peer.to_string()
}

/// `X-Diagrove-Title` is percent-encoded UTF-8; plain ASCII passes unchanged.
fn title_header(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if (0x20..0x7f).contains(&b) && b != b'%' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The editor's page (its `index.html`), served for `/auth/refused` and view
/// links alike; it reads what it needs from the address.
fn editor_page() -> Response {
    Response::new(200)
        .with("Content-Type", "text/html; charset=utf-8")
        .body(
            b"<!DOCTYPE html><title>Diagrove</title><script src=\"/assets/app.js\"></script>"
                .to_vec(),
        )
}

fn usage(st: &State, user: &str) -> (u64, u64) {
    let mut docs = 0;
    let mut bytes = 0u64;
    let mut images = BTreeSet::new();
    for d in st.docs.values().filter(|d| d.owner == user) {
        docs += 1;
        bytes += d.text().len() as u64;
        images.extend(d.images.iter());
    }
    for h in images {
        bytes += st.images.get(h).map_or(0, |i| i.bytes.len() as u64);
    }
    (docs, bytes)
}

fn meta(st: &State, id: &str, role: Role) -> Value {
    let d = &st.docs[id];
    let owner = &st.users[&d.owner];
    json!({
        "id": d.id, "title": d.title, "owner": {"id": owner.id, "name": owner.name},
        "role": role.name(), "version": d.version, "updated_at": rfc3339(d.updated),
        "size": d.text().len(),
    })
}

fn invite_json(i: &Invite) -> Value {
    json!({"id": i.id, "email": i.email, "created_at": rfc3339(i.created), "used_at": i.used.map(rfc3339)})
}

fn grant_json(st: &State, g: &Grant) -> Value {
    let user = g
        .user
        .as_ref()
        .and_then(|u| st.users.get(u))
        .map(|u| json!({"id": u.id, "name": u.name, "email": u.email}));
    json!({"id": g.id, "user": user, "email": g.email, "role": g.role, "pending": g.user.is_none()})
}

fn remove_doc(st: &mut State, id: &str) {
    st.docs.remove(id);
    st.grants.retain(|_, g| g.doc != id);
    st.links.retain(|_, l| l.doc != id);
}

fn delete_content(st: &mut State, user: &str) {
    let ids: Vec<String> = st
        .docs
        .values()
        .filter(|d| d.owner == user)
        .map(|d| d.id.clone())
        .collect();
    for id in ids {
        remove_doc(st, &id);
    }
}
