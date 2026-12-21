//! The judge: cases C1 to C11 of 12-evals ("Collaborative editor with
//! server"), each citing the section of 08 it checks. Sign-ins go through the
//! auth judge's fake OpenID Connect provider (`diagrove-authjudge`), so the
//! same environment file and launch arrangement serve both judges.

mod c1;
mod c10;
mod c11;
mod c13;
mod c2;
mod c3;
mod c4;
mod c5;
mod c6;
mod c7;
mod c8;
mod c9;
pub mod docs;
pub mod hostile;
pub mod proxy;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use diagrove_authjudge::http::{Response, Url};
use diagrove_authjudge::judge::{Body, Ctx as AuthCtx, Fail as AuthFail, User};
use diagrove_authjudge::time::{rfc3339, system_now};
use diagrove_geom::Rect;
use diagrove_replica::{ElementInit, Op, Place};
use serde_json::{json, Value};

use crate::client::{Client, ConnectError, Endpoint};

/// The rows of 12-evals this judge reports.
pub const ROWS: &[(&str, &str)] = &[
    ("C1", "Replicas converge"),
    ("C2", "Merges keep what people meant"),
    ("C3", "Nothing acknowledged is lost; the server holds up"),
    ("C4", "Shared content cannot attack a reader (server side)"),
    ("C5", "History is trustworthy"),
    ("C6", "The handshake and frames are as written"),
    ("C7", "Refused updates never land"),
    ("C8", "Access changes reach open sockets"),
    ("C9", "Presence is ephemeral and honest"),
    ("C10", "Limits hold"),
    ("C11", "Saves and live sessions agree"),
    ("C13", "A document's images follow it"),
];

/// "Within 1 s", with the 250 ms margin of 12-evals.
pub const WITHIN: Duration = Duration::from_millis(1250);
/// How long a case waits for something that should come at once.
pub const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail(String),
    /// The contract does not say what should happen; nothing is judged.
    NotJudged(String),
    /// Not run here (a real-time or server-control case the run left out).
    Skipped(String),
}

impl Outcome {
    pub fn label(&self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Fail(_) => "fail",
            Outcome::NotJudged(_) => "not judged",
            Outcome::Skipped(_) => "skipped",
        }
    }
    pub fn reason(&self) -> &str {
        match self {
            Outcome::Pass => "",
            Outcome::Fail(r) | Outcome::NotJudged(r) | Outcome::Skipped(r) => r,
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
    pub seconds: f64,
}

pub enum Fail {
    Mismatch(String),
    /// The contract does not decide this outcome.
    Undecided(String),
    Skip(String),
}

impl From<AuthFail> for Fail {
    fn from(f: AuthFail) -> Fail {
        match f {
            AuthFail::Mismatch(m) => Fail::Mismatch(m),
            AuthFail::Skip(m) => Fail::Undecided(m),
        }
    }
}

pub type Check = Result<(), Fail>;

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err($crate::judge::Fail::Mismatch(format!($($arg)*)));
        }
    };
}
pub(crate) use ensure;

pub fn need<T>(v: Option<T>, what: &str) -> Result<T, Fail> {
    v.ok_or_else(|| Fail::Mismatch(format!("setup: {what}")))
}

pub fn fail<T>(m: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Mismatch(m.into()))
}

pub type Runner = Box<dyn Fn(&Ctx) -> Check + Send + Sync>;

pub struct Case {
    pub row: &'static str,
    pub area: &'static str,
    pub name: String,
    pub cites: &'static str,
    /// Needs to kill and restart the server.
    pub kills: bool,
    /// Takes long in real time; left out unless `--slow`.
    pub slow: bool,
    pub run: Runner,
}

pub fn case(
    row: &'static str,
    area: &'static str,
    name: impl Into<String>,
    cites: &'static str,
    run: impl Fn(&Ctx) -> Check + Send + Sync + 'static,
) -> Case {
    Case {
        row,
        area,
        name: name.into(),
        cites,
        kills: false,
        slow: false,
        run: Box::new(run),
    }
}

impl Case {
    pub fn kills(mut self) -> Case {
        self.kills = true;
        self
    }
    pub fn slow(mut self) -> Case {
        self.slow = true;
        self
    }
}

/// Every case, in the order they run.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    out.extend(c6::cases());
    out.extend(c7::cases());
    out.extend(c8::cases());
    out.extend(c9::cases());
    out.extend(c10::cases());
    out.extend(c11::cases());
    out.extend(c5::cases());
    out.extend(c13::cases());
    out.extend(c4::cases());
    out.extend(c2::cases());
    out.extend(c3::cases());
    out.extend(c1::cases());
    out
}

/// Kills and restarts the server under test.
pub trait Control: Send + Sync {
    fn kill(&self) -> Result<(), String>;
    fn start(&self) -> Result<(), String>;
}

/// Per-run settings.
#[derive(Clone, Debug)]
pub struct Options {
    pub seed: u64,
    /// Randomised runs per client mix.
    pub runs: usize,
    /// Include the 20 and 50 socket mixes.
    pub heavy: bool,
    /// Run the real-time cases (hello timeout, keepalive, stalls).
    pub slow: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            seed: 1,
            runs: 2,
            heavy: false,
            slow: true,
        }
    }
}

/// Measurements reported beside the cases (C3: latency; C1: counts).
#[derive(Default, Debug, Clone)]
pub struct Metrics {
    pub ack_ms: Vec<f64>,
    pub broadcast_ms: Vec<f64>,
    pub runs: usize,
    pub operations: usize,
    pub faults: std::collections::BTreeMap<String, usize>,
    pub converge_ms: Vec<f64>,
    pub failed_runs: Vec<String>,
}

pub struct Ctx {
    pub auth: AuthCtx,
    pub server: Url,
    pub control: Option<Arc<dyn Control>>,
    pub opts: Options,
    pub metrics: Mutex<Metrics>,
    /// Frame logs of failing randomised runs.
    pub logs: Mutex<Vec<(String, String)>>,
}

impl Ctx {
    pub fn new(auth: AuthCtx, control: Option<Arc<dyn Control>>, opts: Options) -> Ctx {
        let server = auth.server.clone();
        Ctx {
            auth,
            server,
            control,
            opts,
            metrics: Mutex::new(Metrics::default()),
            logs: Mutex::new(Vec::new()),
        }
    }

    pub fn metrics(&self) -> std::sync::MutexGuard<'_, Metrics> {
        self.metrics.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A newly signed-in person.
    pub fn user(&self, what: &str) -> Result<User, Fail> {
        let mut u = self.auth.user(what)?;
        need(u.b.me(), "GET /api/me")?;
        Ok(u)
    }

    pub fn admin(&self) -> Result<User, Fail> {
        Ok(self.auth.admin()?)
    }

    pub fn advance(&self, seconds: i64) -> Check {
        Ok(self.auth.advance(seconds)?)
    }

    /// Kills the server and starts it again, then sets the fake providers'
    /// clock to the server's test clock, which need not survive a restart
    /// (08 does not say), so tokens are not issued in the server's future.
    pub fn restart(&self) -> Check {
        let c = self
            .control
            .as_ref()
            .ok_or_else(|| Fail::Skip("needs --server-cmd".into()))?;
        c.kill().map_err(Fail::Mismatch)?;
        c.start().map_err(Fail::Mismatch)?;
        self.auth.sync_clock().map_err(Fail::Mismatch)
    }

    pub fn now(&self) -> Result<i64, Fail> {
        let mut b = self.auth.browser();
        let r = b.get("/api/test/clock");
        need(
            r.json_body().and_then(|v| {
                v.get("now")
                    .and_then(Value::as_str)
                    .and_then(diagrove_authjudge::time::parse_rfc3339)
            }),
            "GET /api/test/clock",
        )
    }

    /// Creates a document owned by `u`.
    pub fn create(&self, u: &mut User, text: &[u8]) -> Result<String, Fail> {
        let r = u.b.send(
            "POST",
            "/api/documents",
            &[("X-Diagrove-Title", "judge")],
            Body::Xml(text),
        );
        ensure!(
            r.status == 201,
            "setup: creating a document answered {} {}",
            r.status,
            r.text_body()
        );
        need(
            r.json_body().and_then(|v| {
                v.get("id").and_then(|i| {
                    i.as_str()
                        .map(str::to_owned)
                        .or_else(|| Some(i.to_string()))
                })
            }),
            "a document id",
        )
    }

    pub fn grant(
        &self,
        owner: &mut User,
        doc: &str,
        to: &User,
        role: &str,
    ) -> Result<String, Fail> {
        let r = owner.b.post(
            &format!("/api/documents/{doc}/grants"),
            &json!({"email": to.email, "role": role}),
        );
        ensure!(
            r.status == 201,
            "setup: a grant answered {} {}",
            r.status,
            r.text_body()
        );
        need(
            r.json_body().and_then(|v| {
                v.get("id").and_then(|i| {
                    i.as_str()
                        .map(str::to_owned)
                        .or_else(|| Some(i.to_string()))
                })
            }),
            "a grant id",
        )
    }

    pub fn change_grant(&self, owner: &mut User, doc: &str, grant: &str, role: &str) -> Check {
        let r = owner.b.patch(
            &format!("/api/documents/{doc}/grants/{grant}"),
            &json!({"role": role}),
        );
        ensure!(
            r.status == 200,
            "setup: changing a grant answered {}",
            r.status
        );
        Ok(())
    }

    /// An agent token: (id, secret).
    pub fn token(
        &self,
        u: &mut User,
        scope: &str,
        docs: Option<Vec<String>>,
        expires_in: Option<i64>,
    ) -> Result<(String, String), Fail> {
        let mut body = json!({"name": "judge agent", "scope": scope, "documents": docs});
        if let Some(s) = expires_in {
            body["expires_at"] = json!(rfc3339(self.now()? + s));
        }
        let r = u.b.post("/api/tokens", &body);
        ensure!(
            r.status == 201,
            "setup: a token answered {} {}",
            r.status,
            r.text_body()
        );
        let v = need(r.json_body(), "a token body")?;
        let id = need(
            v.get("id").map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| i.to_string())
            }),
            "token id",
        )?;
        let secret = need(
            v.get("token").and_then(Value::as_str).map(str::to_owned),
            "token secret",
        )?;
        self.auth.rec.secret(&secret, "an agent token");
        Ok((id, secret))
    }

    pub fn link(
        &self,
        owner: &mut User,
        doc: &str,
        role: &str,
        expires_in: Option<i64>,
    ) -> Result<String, Fail> {
        let mut body = json!({"role": role});
        if let Some(s) = expires_in {
            body["expires_at"] = json!(rfc3339(self.now()? + s));
        }
        let r = owner.b.post(&format!("/api/documents/{doc}/links"), &body);
        ensure!(
            r.status == 201,
            "setup: a link answered {} {}",
            r.status,
            r.text_body()
        );
        need(
            r.json_body()
                .and_then(|v| v.get("id").and_then(Value::as_str).map(str::to_owned)),
            "a link id",
        )
    }

    pub fn storage(&self, doc: &str) -> Result<Value, Fail> {
        let mut b = self.auth.browser();
        let r = b.get(&format!("/api/test/documents/{doc}/storage"));
        ensure!(
            r.status == 200,
            "GET /api/test/documents/{{id}}/storage answered {}",
            r.status
        );
        need(r.json_body(), "a storage body")
    }

    pub fn compact(&self, doc: &str) -> Result<Value, Fail> {
        let mut b = self.auth.browser();
        let r = b.post_empty(&format!("/api/test/documents/{doc}/compact"));
        ensure!(
            r.status == 200,
            "POST /api/test/documents/{{id}}/compact answered {}",
            r.status
        );
        need(r.json_body(), "a storage body")
    }

    /// `GET /api/documents/{id}`: (version from ETag, text).
    pub fn read(&self, u: &mut User, doc: &str) -> Result<(u64, Vec<u8>), Fail> {
        let r = u.b.get(&format!("/api/documents/{doc}"));
        ensure!(
            r.status == 200,
            "GET /api/documents/{{id}} answered {}",
            r.status
        );
        let v = need(etag(&r), "an ETag")?;
        Ok((v, r.body))
    }

    /// `PUT /api/documents/{id}` with `If-Match` of `version`.
    pub fn put(&self, u: &mut User, doc: &str, version: u64, text: &[u8]) -> Response {
        u.b.send(
            "PUT",
            &format!("/api/documents/{doc}"),
            &[("If-Match", &format!("\"{version}\""))],
            Body::Xml(text),
        )
    }

    pub fn meta_version(&self, u: &mut User, doc: &str) -> Result<u64, Fail> {
        let r = u.b.get(&format!("/api/documents/{doc}/meta"));
        ensure!(r.status == 200, "GET meta answered {}", r.status);
        need(
            r.json_body()
                .and_then(|v| v.get("version").and_then(Value::as_u64)),
            "meta.version",
        )
    }

    pub fn versions(&self, u: &mut User, doc: &str) -> Result<Vec<Value>, Fail> {
        let r = u.b.get(&format!("/api/documents/{doc}/versions?limit=200"));
        ensure!(
            r.status == 200,
            "GET versions answered {} {}",
            r.status,
            r.text_body()
        );
        need(
            r.json_body().and_then(|v| v.as_array().cloned()),
            "a version list",
        )
    }

    pub fn audit_rows(&self, after: u64) -> Vec<Value> {
        self.auth.audit_rows(after).unwrap_or_default()
    }

    fn base(&self) -> Endpoint {
        Endpoint {
            host: self.server.host.clone(),
            port: self.server.port,
            via: None,
            target: String::new(),
            cookie: None,
            bearer: None,
            origin: None,
            forwarded_for: Some(self.auth.ip()),
        }
    }

    /// A socket on the document route as a signed-in person.
    pub fn ep_session(&self, u: &User, doc: &str) -> Endpoint {
        let mut e = self.base();
        e.target = format!("/api/documents/{doc}/sync");
        e.cookie = u.b.session().map(|s| format!("diagrove_session={s}"));
        e.origin = Some(self.server.origin());
        e.forwarded_for = Some(u.b.ip.clone());
        e
    }

    pub fn ep_token(&self, secret: &str, doc: &str) -> Endpoint {
        let mut e = self.base();
        e.target = format!("/api/documents/{doc}/sync");
        e.bearer = Some(secret.to_owned());
        e
    }

    pub fn ep_link(&self, link: &str) -> Endpoint {
        let mut e = self.base();
        e.target = format!("/api/links/{link}/sync");
        e.origin = Some(self.server.origin());
        e
    }

    /// A connected client, or the case fails.
    pub fn connect(&self, name: &str, ep: Endpoint) -> Result<Client, Fail> {
        let mut c = Client::new(name, ep);
        match c.connect() {
            Ok(()) => Ok(c),
            Err(e) => fail(format!("{name}: {}", e.describe())),
        }
    }

    pub fn try_connect(&self, name: &str, ep: Endpoint) -> (Client, Result<(), ConnectError>) {
        let mut c = Client::new(name, ep);
        let r = c.connect();
        (c, r)
    }
}

pub fn etag(r: &Response) -> Option<u64> {
    r.header("etag")?.trim().trim_matches('"').parse().ok()
}

/// The first page key and its first layer, in a client's replica.
pub fn page_and_layer(c: &Client) -> Option<(String, String)> {
    let r = c.replica.as_ref()?;
    let page = r.page_keys().next()?.to_owned();
    let layer = r.page(&page)?.layers().first()?.id.clone();
    Some((page, layer))
}

/// Adds a shape with `label` (and id `id` when given) on the first layer.
pub fn add_shape(c: &mut Client, id: Option<&str>, label: &str) -> bool {
    let Some((page, layer)) = page_and_layer(c) else {
        return false;
    };
    c.edit(vec![Op::CreateElement {
        page,
        id: id.map(str::to_owned),
        parent: layer,
        place: Place::Top,
        init: Box::new(ElementInit::shape(
            "rounded=1;",
            label,
            Rect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 40.0,
            },
        )),
    }])
}

pub fn set_label(c: &mut Client, id: &str, text: &str) -> bool {
    let Some((page, _)) = page_and_layer(c) else {
        return false;
    };
    c.edit(vec![Op::SetLabel {
        page,
        id: id.to_owned(),
        text: text.to_owned(),
    }])
}

/// Sends `n` small edits and waits for every answer.
pub fn edits(c: &mut Client, n: usize, tag: &str) -> Check {
    let from = c.sent.len();
    for i in 0..n {
        ensure!(
            add_shape(c, None, &format!("{tag}{i}")),
            "{}: a local edit failed",
            c.name
        );
    }
    ensure!(
        c.settle(PATIENCE * 4),
        "{}: not every update was answered",
        c.name
    );
    let bad: Vec<String> = c.sent[from..]
        .iter()
        .filter(|s| !matches!(s.answer, Some((crate::client::Answer::Ack(_), _))))
        .map(|s| format!("seq {} {:?}", s.seq, s.answer.as_ref().map(|a| &a.0)))
        .collect();
    ensure!(
        bad.is_empty(),
        "{}: updates not acknowledged: {}",
        c.name,
        bad.join(", ")
    );
    Ok(())
}

/// Waits until the client's socket closes and checks the code.
pub fn expect_close(
    c: &mut Client,
    code: u16,
    wait: Duration,
    what: &str,
) -> Result<Duration, Fail> {
    let start = Instant::now();
    match c.wait_close(wait) {
        Some((cl, at)) => {
            ensure!(
                cl.code == code,
                "{what}: closed {} {:?}, expected {code}",
                cl.code,
                cl.reason
            );
            if let Some(n) = crate::proto::close_name(code) {
                ensure!(
                    cl.reason == n
                        || (code == 4409 && (cl.reason == "reset" || cl.reason == "peer")),
                    "{what}: close {code} with reason {:?}, expected {n:?}",
                    cl.reason
                );
            }
            Ok(at.saturating_duration_since(start))
        }
        None => fail(format!(
            "{what}: the socket stayed open {} s (expected close {code})",
            wait.as_secs_f64()
        )),
    }
}

/// A run's results, in case order.
pub struct Run {
    pub server: String,
    pub results: Vec<CaseResult>,
    pub metrics: Metrics,
    pub logs: Vec<(String, String)>,
}

/// Runs every case (or those matching `filter`).
pub fn run(ctx: &Ctx, filter: Option<&str>, progress: bool) -> Result<Run, String> {
    ctx.auth.sync_clock()?;
    let all = cases();
    let total = all.len();
    let mut results = Vec::new();
    for (i, c) in all.into_iter().enumerate() {
        if filter.is_some_and(|f| !c.name.contains(f) && c.row != f && c.area != f) {
            continue;
        }
        if progress {
            eprint!("\r[{}/{}] {:60}", i + 1, total, truncate(&c.name, 60));
        }
        // Each case starts with the providers on the server's clock.
        let _ = ctx.auth.sync_clock();
        let started = Instant::now();
        let outcome = if c.kills && ctx.control.is_none() {
            Outcome::Skipped("needs --server-cmd to kill and restart the server".into())
        } else if c.slow && !ctx.opts.slow {
            Outcome::Skipped("a real-time case; run without --fast".into())
        } else {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (c.run)(ctx)));
            match r {
                Ok(Ok(())) => Outcome::Pass,
                Ok(Err(Fail::Mismatch(m))) => Outcome::Fail(m),
                Ok(Err(Fail::Undecided(m))) => Outcome::NotJudged(m),
                Ok(Err(Fail::Skip(m))) => Outcome::Skipped(m),
                Err(_) => Outcome::Fail("the case panicked (a judge bug)".into()),
            }
        };
        results.push(CaseResult {
            row: c.row,
            area: c.area.to_owned(),
            name: c.name.clone(),
            cites: c.cites.to_owned(),
            outcome,
            seconds: started.elapsed().as_secs_f64(),
        });
    }
    if progress {
        eprintln!();
    }
    let metrics = ctx.metrics().clone();
    let logs = ctx.logs.lock().map(|l| l.clone()).unwrap_or_default();
    Ok(Run {
        server: ctx.auth.setup.public_url.clone(),
        results,
        metrics,
        logs,
    })
}

/// Marks a case "not judged (the contract does not say)".
pub fn undecided(what: &str) -> Check {
    Err(Fail::Undecided(format!(
        "the contract does not say: {what}"
    )))
}

fn truncate(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Seconds since the epoch on this machine (for reports).
pub fn wall() -> i64 {
    system_now()
}
