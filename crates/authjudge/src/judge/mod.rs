//! The judge: cases S1 to S5 driven through the HTTP API contract of 08, with
//! the audit and leak checks of S6 around each of them.

pub mod browser;
mod s1;
mod s2;
mod s3;
mod s4;
mod s5;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::http::{Response, Url};
use crate::idp::{Profile, Providers};
use crate::jwt::random_id;
use crate::setup::{Setup, ADMIN_EMAIL, GITHUB, OIDC, SECOND_ADMIN_EMAIL};
use crate::time::{parse_rfc3339, system_now};
pub use browser::{Body, Browser};

/// The rows of 12-evals this judge reports.
pub const ROWS: &[(&str, &str)] = &[
    ("S1", "Nobody does more than their role allows"),
    ("S2", "Sign-in cannot be forged or misused"),
    ("S3", "Sessions behave"),
    ("S4", "Limits hold"),
    ("S5", "Leaving works"),
    ("S6", "The record is kept"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail(String),
    /// The contract does not say what should happen; nothing is judged.
    NotJudged(String),
}

impl Outcome {
    pub fn label(&self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Fail(_) => "fail",
            Outcome::NotJudged(_) => "not judged",
        }
    }
    pub fn reason(&self) -> &str {
        match self {
            Outcome::Pass => "",
            Outcome::Fail(r) | Outcome::NotJudged(r) => r,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CaseResult {
    pub row: &'static str,
    pub area: String,
    pub name: String,
    pub cites: String,
    pub outcome: Outcome,
}

pub enum Fail {
    Mismatch(String),
    Skip(String),
}

pub type Check = Result<(), Fail>;

/// Fails the case with a message unless the condition holds.
#[macro_export]
macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err($crate::judge::Fail::Mismatch(format!($($arg)*)));
        }
    };
}

/// Unwraps a setup step: a server that cannot do what a case needs to get
/// started fails the case with the reason.
pub fn need<T>(v: Option<T>, what: &str) -> Result<T, Fail> {
    v.ok_or_else(|| Fail::Mismatch(format!("setup: {what}")))
}

pub type Runner = Box<dyn Fn(&mut T) -> Check + Send + Sync>;

pub struct Case {
    pub row: &'static str,
    pub area: &'static str,
    pub name: String,
    pub cites: &'static str,
    pub run: Runner,
}

pub fn case(
    row: &'static str,
    area: &'static str,
    name: impl Into<String>,
    cites: &'static str,
    run: impl Fn(&mut T) -> Check + Send + Sync + 'static,
) -> Case {
    Case {
        row,
        area,
        name: name.into(),
        cites,
        run: Box::new(run),
    }
}

/// Every case, in the order they run.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    out.extend(s1::cases());
    out.extend(s2::cases());
    out.extend(s3::cases());
    out.extend(s4::cases());
    out.extend(s5::cases());
    out
}

/// Scans every answer from the server for secrets and remembers who saw what.
/// Secrets are looked up whole: text is cut into runs of the characters a
/// secret can hold (letters, digits, `-`, `_`, `.`, `~`), and each run is
/// looked up.
#[derive(Default)]
pub struct Recorder {
    secrets: Mutex<std::collections::HashMap<String, &'static str>>,
    leaks: Mutex<Vec<(String, String)>>,
    current: Mutex<String>,
}

impl Recorder {
    pub fn secret(&self, value: &str, what: &'static str) {
        if value.len() >= 12 {
            self.secrets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(value.to_owned(), what);
        }
    }

    fn set_case(&self, name: &str) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = name.to_owned();
    }

    pub fn found_in(&self, text: &str) -> Vec<&'static str> {
        let secrets = self.secrets.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<&'static str> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~')))
            .filter(|run| run.len() >= 12)
            .filter_map(|run| {
                secrets.get(run).copied().or_else(|| {
                    // A JWT or a dotted value may carry a secret as one part.
                    run.split('.').find_map(|p| secrets.get(p).copied())
                })
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn scan_response(&self, method: &str, path: &str, resp: &Response) {
        let mut text = String::from_utf8_lossy(&resp.body).into_owned();
        for (k, v) in &resp.headers {
            if !k.eq_ignore_ascii_case("set-cookie") {
                text.push('\n');
                text.push_str(v);
            }
        }
        let hits = self.found_in(&text);
        if !hits.is_empty() {
            let case = self
                .current
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            self.leaks.lock().unwrap_or_else(|e| e.into_inner()).push((
                case,
                format!("{method} {path} answered with {}", hits.join(", ")),
            ));
        }
        // A token is shown once, by its creation; from then on it is a secret.
        if method == "POST" && path == "/api/tokens" && resp.status == 201 {
            if let Some(t) = resp
                .json_body()
                .and_then(|v| v.get("token").and_then(Value::as_str).map(str::to_owned))
            {
                self.secret(&t, "an agent token");
            }
        }
        for c in resp.headers_named("set-cookie") {
            if let Some(v) = c.strip_prefix("diagrove_session=") {
                let v = v.split(';').next().unwrap_or("");
                if !v.is_empty() {
                    self.secret(v, "a session id");
                }
            }
        }
    }

    fn take_leaks(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.leaks.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// An audit row a case expects.
#[derive(Clone, Debug)]
pub struct Expect {
    pub actions: Vec<&'static str>,
    pub actor: Option<String>,
    pub target: Option<String>,
    pub ip: Option<String>,
    pub reason: Option<String>,
    /// Exactly this many matching rows, instead of at least one.
    pub exactly: Option<usize>,
}

impl Expect {
    pub fn new(action: &'static str) -> Expect {
        Expect {
            actions: vec![action],
            actor: None,
            target: None,
            ip: None,
            reason: None,
            exactly: None,
        }
    }
    pub fn refusal(reason: &str) -> Expect {
        Expect {
            actions: vec!["sign_in_failed", "signup_refused"],
            reason: Some(reason.to_owned()),
            ..Expect::new("sign_in_failed")
        }
    }
    pub fn actor(mut self, a: &str) -> Self {
        self.actor = Some(a.to_owned());
        self
    }
    pub fn target(mut self, t: &str) -> Self {
        self.target = Some(t.to_owned());
        self
    }
    pub fn ip(mut self, ip: &str) -> Self {
        self.ip = Some(ip.to_owned());
        self
    }
    pub fn exactly(mut self, n: usize) -> Self {
        self.exactly = Some(n);
        self
    }

    fn matches(&self, row: &Value) -> bool {
        let s = |v: &Value| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| (!v.is_null()).then(|| v.to_string()))
        };
        let action = row.get("action").and_then(Value::as_str).unwrap_or("");
        if !self.actions.contains(&action) {
            return false;
        }
        if let Some(a) = &self.actor {
            if row.pointer("/actor/id").and_then(s).as_deref() != Some(a.as_str()) {
                return false;
            }
        }
        if let Some(t) = &self.target {
            if row.get("target").and_then(s).as_deref() != Some(t.as_str()) {
                return false;
            }
        }
        if let Some(ip) = &self.ip {
            if row.get("ip").and_then(Value::as_str) != Some(ip.as_str()) {
                return false;
            }
        }
        if let Some(r) = &self.reason {
            if row.pointer("/detail/reason").and_then(Value::as_str) != Some(r.as_str()) {
                return false;
            }
        }
        true
    }

    fn describe(&self) -> String {
        let mut s = self.actions.join(" or ");
        if let Some(a) = &self.actor {
            s.push_str(&format!(" by {a}"));
        }
        if let Some(t) = &self.target {
            s.push_str(&format!(" on {t}"));
        }
        if let Some(ip) = &self.ip {
            s.push_str(&format!(" from {ip}"));
        }
        if let Some(r) = &self.reason {
            s.push_str(&format!(" for {r}"));
        }
        if let Some(n) = self.exactly {
            s.push_str(&format!(" (exactly {n})"));
        }
        s
    }
}

/// A signed-in person: their browser and who the server says they are.
#[derive(Clone)]
pub struct User {
    pub b: Browser,
    pub id: String,
    pub email: String,
    pub profile: String,
    pub provider: &'static str,
}

/// How a sign-in ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// Redirected to this local target with a session.
    SignedIn(String),
    /// Sent to `/auth/refused` with this reason.
    Refused(String),
    /// Anything else: the status and where it pointed.
    Other(String),
}

/// The steps of one sign-in, so cases can interfere between them.
pub struct Flow {
    pub start: Response,
    pub authorize_url: Option<Url>,
    pub callback_url: Option<Url>,
}

/// Shared by every case of one run.
pub struct Ctx {
    pub setup: Setup,
    pub server: Url,
    pub providers: Arc<Providers>,
    pub rec: Arc<Recorder>,
    pub rate_attempts: u32,
    ip_counter: AtomicU32,
    admin: Mutex<Option<User>>,
    admin_profile: String,
    run_tag: String,
    cursor: Mutex<u64>,
}

/// What a case works with.
pub struct T<'a> {
    pub ctx: &'a Ctx,
    pub expect: Vec<Expect>,
}

impl Ctx {
    pub fn new(
        setup: &Setup,
        providers: Arc<Providers>,
        rate_attempts: u32,
    ) -> Result<Ctx, String> {
        let server =
            Url::parse(&setup.public_url).ok_or("the server URL must be http://host:port")?;
        let rec = Arc::new(Recorder::default());
        for s in setup.secrets() {
            rec.secret(&s, "an OAuth client secret");
        }
        let admin_profile = providers.idp.add(Profile::oidc(ADMIN_EMAIL, true));
        Ok(Ctx {
            setup: setup.clone(),
            server,
            providers,
            rec,
            rate_attempts,
            ip_counter: AtomicU32::new(1),
            admin: Mutex::new(None),
            admin_profile,
            run_tag: random_id(4).to_ascii_lowercase().replace(['-', '_'], "x"),
            cursor: Mutex::new(0),
        })
    }

    /// A client address no other browser of this run uses.
    pub fn ip(&self) -> String {
        let n = self.ip_counter.fetch_add(1, Ordering::SeqCst);
        format!("10.{}.{}.{}", (n >> 16) & 255, (n >> 8) & 255, n & 255)
    }

    pub fn browser(&self) -> Browser {
        Browser::new(&self.server, self.ip(), self.rec.clone())
    }

    pub fn agent(&self, token: &str) -> Browser {
        Browser::agent(&self.server, self.ip(), self.rec.clone(), token)
    }

    /// A fresh email on `domain` (default `judge.test`).
    pub fn email(&self, what: &str, domain: Option<&str>) -> String {
        let what = slug(what);
        let n = self.ip_counter.fetch_add(1, Ordering::SeqCst);
        format!(
            "{what}-{}{n}@{}",
            self.run_tag,
            domain.unwrap_or("judge.test")
        )
    }

    /// A domain no other case uses.
    pub fn domain(&self, what: &str) -> String {
        let what = slug(what);
        let n = self.ip_counter.fetch_add(1, Ordering::SeqCst);
        format!("{what}-{}{n}.test", self.run_tag)
    }

    /// Reads the server's test clock and sets the providers to follow it.
    pub fn sync_clock(&self) -> Result<(), String> {
        let mut b = self.browser();
        let r = b.get("/api/test/clock");
        let now = r
            .json_body()
            .and_then(|v| v.get("now").and_then(Value::as_str).and_then(parse_rfc3339))
            .ok_or_else(|| {
                format!(
                    "GET /api/test/clock answered {}: the server must run with DIAGROVE_TEST_CLOCK=1",
                    r.status
                )
            })?;
        self.providers.idp.set_offset(now - system_now());
        Ok(())
    }

    pub fn advance(&self, seconds: i64) -> Result<(), Fail> {
        let mut b = self.browser();
        let r = b.post("/api/test/clock", &json!({"advance_seconds": seconds}));
        let now = r
            .json_body()
            .and_then(|v| v.get("now").and_then(Value::as_str).and_then(parse_rfc3339));
        let now = need(now, &format!("POST /api/test/clock answered {}", r.status))?;
        self.providers.idp.set_offset(now - system_now());
        Ok(())
    }

    pub fn audit_rows(&self, after: u64) -> Option<Vec<Value>> {
        let mut b = self.browser();
        let r = b.get(&format!("/api/test/audit?after={after}"));
        if r.status != 200 {
            return None;
        }
        r.json_body()?.get("rows")?.as_array().cloned()
    }

    /// The newest audit sequence number, read from where the last read ended.
    fn last_seq(&self) -> u64 {
        let mut cursor = self.cursor.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rows) = self.audit_rows(*cursor) {
            if let Some(m) = rows
                .iter()
                .filter_map(|r| r.get("seq").and_then(Value::as_u64))
                .max()
            {
                *cursor = (*cursor).max(m);
            }
        }
        *cursor
    }

    /// Walks a sign-in up to the callback URL without visiting it.
    pub fn flow(&self, b: &mut Browser, provider: &str, profile: &str, return_to: &str) -> Flow {
        let idp_url = if provider == OIDC {
            Url::parse(&self.setup.oidc_issuer())
        } else {
            Url::parse(&self.setup.github_url())
        }
        .expect("provider URL");
        b.set_cookie(&idp_url, "judge_user", profile);
        let start = b.get(&format!(
            "/auth/{provider}/start?return_to={}",
            crate::http::encode(return_to)
        ));
        let authorize_url = start
            .header("location")
            .and_then(|l| self.server.join(l))
            .filter(|u| u.key() == idp_url.key());
        let callback_url = authorize_url.as_ref().and_then(|u| {
            let r = b.get(&u.to_string_full());
            r.header("location").and_then(|l| self.server.join(l))
        });
        Flow {
            start,
            authorize_url,
            callback_url,
        }
    }

    /// Visits a callback URL and says how the sign-in ended.
    pub fn finish(&self, b: &mut Browser, callback: &Url) -> (Response, Ended) {
        let r = b.get(&callback.target);
        let ended = ended(&self.server, &r);
        (r, ended)
    }

    /// A sign-in made to set a case up: when the server rate-limits it (a
    /// 429 at the start or the callback), waits as `Retry-After` says (at
    /// most 65 seconds) and tries again, twice at most.
    fn setup_sign_in(&self, b: &mut Browser, provider: &str, profile: &str) -> Ended {
        let mut ended = Ended::Other(String::new());
        for _ in 0..3 {
            ended = self.sign_in(b, provider, profile, "/");
            match &ended {
                Ended::Other(m) if m.starts_with(RATE_LIMITED) => {
                    let wait = m
                        .rsplit("Retry-After ")
                        .next()
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .unwrap_or(61)
                        .clamp(1, 65);
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                }
                _ => return ended,
            }
        }
        ended
    }

    /// A whole sign-in.
    pub fn sign_in(
        &self,
        b: &mut Browser,
        provider: &str,
        profile: &str,
        return_to: &str,
    ) -> Ended {
        let f = self.flow(b, provider, profile, return_to);
        if f.start.status == 429 {
            return Ended::Other(format!(
                "{RATE_LIMITED} at the sign-in start, Retry-After {}",
                f.start.header("retry-after").unwrap_or("")
            ));
        }
        match f.callback_url {
            Some(cb) => self.finish(b, &cb).1,
            None => Ended::Other(format!(
                "the sign-in did not reach the callback (start answered {} {})",
                f.start.status,
                f.start.header("location").unwrap_or("")
            )),
        }
    }

    /// Signs in a new person with a verified email and reads `/api/me`.
    pub fn user_with(&self, provider: &'static str, profile: Profile) -> Result<User, Fail> {
        let email = profile.email.clone().unwrap_or_default();
        let pid = self.providers.idp.add(profile);
        let mut b = self.browser();
        match self.setup_sign_in(&mut b, provider, &pid) {
            Ended::SignedIn(_) => {}
            other => {
                return Err(Fail::Mismatch(format!(
                    "setup: signing in {email} with {provider} ended {other:?}"
                )))
            }
        }
        if let Some(s) = b.session() {
            self.rec.secret(&s, "a session id");
        }
        let me = need(b.me(), "GET /api/me after sign-in")?;
        let id = need(
            me.get("id").and_then(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .or_else(|| Some(v.to_string()))
            }),
            "an id in /api/me",
        )?;
        Ok(User {
            b,
            id,
            email,
            profile: pid,
            provider,
        })
    }

    pub fn user(&self, what: &str) -> Result<User, Fail> {
        let email = self.email(what, None);
        self.user_with(OIDC, Profile::oidc(&email, true))
    }

    pub fn github_user(&self, what: &str) -> Result<User, Fail> {
        let email = self.email(what, None);
        self.user_with(GITHUB, Profile::github(&email, true))
    }

    /// The admin, signed in again if its session has ended.
    pub fn admin(&self) -> Result<User, Fail> {
        let mut slot = self.admin.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = slot.as_mut() {
            if a.b.me().is_some() {
                return Ok(a.clone());
            }
        }
        let mut b = self.browser();
        match self.setup_sign_in(&mut b, OIDC, &self.admin_profile) {
            Ended::SignedIn(_) => {}
            other => {
                return Err(Fail::Mismatch(format!(
                    "setup: the admin ({ADMIN_EMAIL}) cannot sign in: {other:?}"
                )))
            }
        }
        if let Some(s) = b.session() {
            self.rec.secret(&s, "a session id");
        }
        let me = need(b.me(), "GET /api/me for the admin")?;
        let id = me
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let a = User {
            b,
            id,
            email: ADMIN_EMAIL.to_owned(),
            profile: self.admin_profile.clone(),
            provider: OIDC,
        };
        *slot = Some(a.clone());
        Ok(a)
    }

    /// The second admin of `DIAGROVE_ADMIN_EMAILS`, signed in afresh, for the
    /// one case that deletes an admin's own account. Not judged when the
    /// environment file does not name it (written before it was added).
    pub fn second_admin(&self) -> Result<User, Fail> {
        if !self.setup.second_admin {
            return Err(Fail::Skip(format!(
                "the environment file's DIAGROVE_ADMIN_EMAILS does not name {SECOND_ADMIN_EMAIL}; write it again with `diagrove-authjudge env`"
            )));
        }
        let mut u = self.user_with(OIDC, Profile::oidc(SECOND_ADMIN_EMAIL, true))?;
        let me = need(u.b.me(), "GET /api/me for the second admin")?;
        if me.get("admin") != Some(&Value::Bool(true)) {
            return Err(Fail::Mismatch(format!(
                "{SECOND_ADMIN_EMAIL} is in DIAGROVE_ADMIN_EMAILS, but /api/me after its first verified sign-in says admin {}",
                me.get("admin").unwrap_or(&Value::Null)
            )));
        }
        Ok(u)
    }

    /// Applies admin settings and returns the previous ones.
    pub fn settings(&self, change: Value) -> Result<Value, Fail> {
        let mut a = self.admin()?;
        let before = need(
            a.b.get("/api/admin/settings").json_body(),
            "GET /api/admin/settings",
        )?;
        let mut next = before.clone();
        if let (Some(n), Some(c)) = (next.as_object_mut(), change.as_object()) {
            for (k, v) in c {
                n.insert(k.clone(), v.clone());
            }
        }
        let r = a.b.put_json("/api/admin/settings", &next);
        ensure!(
            matches!(r.status, 200 | 204),
            "setup: PUT /api/admin/settings answered {}",
            r.status
        );
        Ok(before)
    }

    /// The admin's view of an account, found by email.
    pub fn admin_view(&self, email: &str) -> Result<Option<Value>, Fail> {
        let mut a = self.admin()?;
        let r = a.b.get(&format!(
            "/api/admin/users?q={}",
            crate::http::encode(email)
        ));
        let list = need(
            r.json_body(),
            &format!("GET /api/admin/users answered {}", r.status),
        )?;
        Ok(list
            .as_array()
            .and_then(|l| {
                l.iter().find(|u| {
                    u.get("email")
                        .and_then(Value::as_str)
                        .is_some_and(|e| e.eq_ignore_ascii_case(email))
                })
            })
            .cloned())
    }

    pub fn disable(&self, user_id: &str) -> Check {
        let mut a = self.admin()?;
        let r =
            a.b.post_empty(&format!("/api/admin/users/{user_id}/disable"));
        ensure!(
            r.status == 204,
            "setup: disabling an account answered {}",
            r.status
        );
        Ok(())
    }
}

/// `what` made safe for an email's local part and a domain label: lowercase
/// letters, digits and `-`, anything else turned into `-`.
pub fn slug(what: &str) -> String {
    let s: String = what
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-').to_owned();
    if s.is_empty() {
        "user".into()
    } else {
        s
    }
}

/// How an `Ended::Other` begins when the server answered 429: the sign-in was
/// rate-limited, not refused.
pub const RATE_LIMITED: &str = "rate-limited (429)";

/// Where a callback answer leads.
pub fn ended(server: &Url, r: &Response) -> Ended {
    if r.status == 429 {
        return Ended::Other(format!(
            "{RATE_LIMITED} at the callback, Retry-After {}",
            r.header("retry-after").unwrap_or("")
        ));
    }
    let has_session = r
        .headers_named("set-cookie")
        .iter()
        .any(|c| c.starts_with("diagrove_session=") && !c.starts_with("diagrove_session=;"));
    match r.header("location") {
        Some(l) if r.is_redirect() => {
            let local = server
                .join(l)
                .filter(|u| u.key() == server.key())
                .map(|u| u.target);
            match local {
                Some(t) if t.starts_with("/auth/refused") => {
                    Ended::Refused(server.with_target(&t).param("reason").unwrap_or_default())
                }
                Some(t) if has_session => Ended::SignedIn(t),
                _ => Ended::Other(format!("{} to {l}", r.status)),
            }
        }
        _ => Ended::Other(format!("{} without a redirect", r.status)),
    }
}

impl T<'_> {
    pub fn expect(&mut self, e: Expect) {
        self.expect.push(e);
    }
}

/// The text of a minimal `.drawio` file, `pad` bytes long or longer.
pub fn drawio(label: &str, pad: usize) -> Vec<u8> {
    let head = format!(
        "<mxfile><diagram id=\"p\" name=\"Page-1\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"2\" value=\"{label}\" vertex=\"1\" parent=\"1\" data=\""
    );
    let tail = "\"><mxGeometry x=\"10\" y=\"10\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell></root></mxGraphModel></diagram></mxfile>";
    let fill = pad.saturating_sub(head.len() + tail.len());
    let mut out = head.into_bytes();
    out.extend(std::iter::repeat_n(b'x', fill));
    out.extend_from_slice(tail.as_bytes());
    out
}

/// A tiny distinct PNG-looking image (the signature and an IHDR are enough to
/// be recognised; the judge never decodes it).
pub fn png(seed: &str, size: usize) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00".to_vec();
    out.extend_from_slice(seed.as_bytes());
    while out.len() < size {
        out.push((out.len() % 251) as u8);
    }
    out
}

/// A run's results, in case order.
pub struct Run {
    pub server: String,
    pub results: Vec<CaseResult>,
}

/// Runs every case (or those whose name contains `filter`) against the server.
pub fn run(
    ctx: &Ctx,
    filter: Option<&str>,
    server_log: Option<&dyn Fn() -> Option<String>>,
    progress: bool,
) -> Result<Run, String> {
    ctx.sync_clock()?;
    let mut results = Vec::new();
    let mut leak_cases: BTreeSet<String> = BTreeSet::new();
    let all = cases();
    let total = all.len();
    for (i, c) in all.into_iter().enumerate() {
        if filter.is_some_and(|f| !c.name.contains(f) && c.row != f && c.area != f) {
            continue;
        }
        if progress {
            eprint!("\r[{}/{}] {:60}", i + 1, total, truncate(&c.name, 60));
        }
        ctx.rec.set_case(&c.name);
        let before = ctx.last_seq();
        let mut t = T {
            ctx,
            expect: Vec::new(),
        };
        let outcome = match (c.run)(&mut t) {
            Ok(()) => Outcome::Pass,
            Err(Fail::Mismatch(m)) => Outcome::Fail(m),
            Err(Fail::Skip(m)) => Outcome::NotJudged(m),
        };
        results.push(CaseResult {
            row: c.row,
            area: c.area.to_owned(),
            name: c.name.clone(),
            cites: c.cites.to_owned(),
            outcome,
        });
        if !t.expect.is_empty() {
            let outcome = match ctx.audit_rows(before) {
                None => Outcome::Fail("GET /api/test/audit did not answer with rows".into()),
                Some(rows) => {
                    let missing: Vec<String> = t
                        .expect
                        .iter()
                        .filter(|e| {
                            let n = rows.iter().filter(|r| e.matches(r)).count();
                            match e.exactly {
                                Some(k) => n != k,
                                None => n == 0,
                            }
                        })
                        .map(Expect::describe)
                        .collect();
                    if missing.is_empty() {
                        Outcome::Pass
                    } else {
                        Outcome::Fail(format!("missing audit rows: {}", missing.join("; ")))
                    }
                }
            };
            results.push(CaseResult {
                row: "S6",
                area: "audit".into(),
                name: format!("audit after {}", c.name),
                cites: "08 Audit: an append-only audit table: sign-in success and failure (with reason), sign-out, account linked, signup refused, account disabled and deleted, grant and link changes, token created, used (first use per day) and revoked, admin actions".into(),
                outcome,
            });
        }
        for (case, _) in ctx
            .rec
            .leaks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            leak_cases.insert(case.clone());
        }
    }
    if progress {
        eprintln!();
    }
    ctx.rec.set_case("after the cases");
    // S6: secrets in responses, audit rows and the log.
    for s in ctx.providers.idp.issued() {
        ctx.rec.secret(&s, "a provider access or ID token");
    }
    let leaks = ctx.rec.take_leaks();
    results.push(CaseResult {
        row: "S6",
        area: "leaks".into(),
        name: "no token or secret in any response".into(),
        cites: "08 Security: agent tokens are stored hashed; a token never appears in logs or the audit table; client secrets only in the environment".into(),
        outcome: if leaks.is_empty() {
            Outcome::Pass
        } else {
            Outcome::Fail(
                leaks
                    .iter()
                    .take(10)
                    .map(|(c, w)| format!("{c}: {w}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        },
    });
    let audit = ctx.audit_rows(0);
    results.push(CaseResult {
        row: "S6",
        area: "leaks".into(),
        name: "no token or secret in any audit row".into(),
        cites: "08 Security: a token never appears in logs or the audit table".into(),
        outcome: match audit {
            None => Outcome::Fail("GET /api/test/audit did not answer with rows".into()),
            Some(rows) => {
                let hits: Vec<String> = rows
                    .iter()
                    .filter_map(|r| {
                        let h = ctx.rec.found_in(&r.to_string());
                        (!h.is_empty()).then(|| {
                            format!(
                                "row {} ({}) holds {}",
                                r.get("seq").map(Value::to_string).unwrap_or_default(),
                                r.get("action").and_then(Value::as_str).unwrap_or("?"),
                                h.join(", ")
                            )
                        })
                    })
                    .collect();
                if hits.is_empty() {
                    Outcome::Pass
                } else {
                    Outcome::Fail(hits.into_iter().take(10).collect::<Vec<_>>().join("; "))
                }
            }
        },
    });
    let log = server_log.and_then(|f| f());
    results.push(CaseResult {
        row: "S6",
        area: "leaks".into(),
        name: "no token or secret in the server log".into(),
        cites: "08 Security: a token never appears in logs or the audit table".into(),
        outcome: match log {
            None => Outcome::NotJudged("no server log given (--server-log)".into()),
            Some(text) => {
                let hits: Vec<String> = text
                    .lines()
                    .enumerate()
                    .filter_map(|(i, l)| {
                        let h = ctx.rec.found_in(l);
                        (!h.is_empty()).then(|| format!("line {} holds {}", i + 1, h.join(", ")))
                    })
                    .collect();
                if hits.is_empty() {
                    Outcome::Pass
                } else {
                    Outcome::Fail(hits.into_iter().take(10).collect::<Vec<_>>().join("; "))
                }
            }
        },
    });
    let _ = leak_cases;
    Ok(Run {
        server: ctx.setup.public_url.clone(),
        results,
    })
}

fn truncate(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn slugs_are_safe_in_emails_and_domains() {
        assert_eq!(super::slug("other saver"), "other-saver");
        assert_eq!(super::slug("A.b+c@d"), "a-b-c-d");
        assert_eq!(super::slug(" "), "user");
    }
}
