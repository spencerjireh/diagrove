//! The judge: groups G1 to G8 of 12-evals ("Agent API", rows A2 and A3),
//! each case citing the sentence of 09 "Agent API contract (M4)" (or of 08)
//! it checks. Sign-ins go through the auth judge's fake OpenID Connect
//! provider and sockets through the sync judge's client, so the three judges
//! share one launch arrangement.

pub mod fixtures;
mod g1;
mod g2;
mod g3;
mod g4;
mod g5;
mod g6;
mod g7;
mod g8;
pub mod mcp;

use std::time::{Duration, Instant};

use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::{Body, Browser, User};
use diagrove_syncjudge::judge::Ctx as SyncCtx;
use serde_json::{json, Value};

pub use diagrove_syncjudge::judge::{fail, need, CaseResult, Check, Fail, Outcome};

/// The groups of 12-evals this judge reports (A2: G1 to G7; A3: G8).
pub const ROWS: &[(&str, &str)] = &[
    ("G1", "Pages and elements"),
    ("G2", "Outline"),
    ("G3", "Image and export"),
    ("G4", "Batch"),
    ("G5", "Layout"),
    ("G6", "Live effects"),
    ("G7", "MCP"),
    ("G8", "Permissions"),
];

/// "Within 1 s", with the 250 ms margin of 12-evals.
pub const WITHIN: Duration = Duration::from_millis(1250);
/// How long a case waits for something that should come at once.
pub const PATIENCE: Duration = Duration::from_secs(5);

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if $cond {
        } else {
            return Err($crate::judge::Fail::Mismatch(format!($($arg)*)));
        }
    };
}
pub(crate) use ensure;

pub type Runner = Box<dyn Fn(&Ctx) -> Check + Send + Sync>;

pub struct Case {
    pub row: &'static str,
    pub area: &'static str,
    pub name: String,
    pub cites: &'static str,
    /// Waits in real time (the 30 s of an agent's presence); left out with `--fast`.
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
        slow: false,
        run: Box::new(run),
    }
}

impl Case {
    pub fn slow(mut self) -> Case {
        self.slow = true;
        self
    }
}

/// Every case, in the order they run.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    out.extend(g1::cases());
    out.extend(g2::cases());
    out.extend(g3::cases());
    out.extend(g4::cases());
    out.extend(g5::cases());
    out.extend(g6::cases());
    out.extend(g7::cases());
    out.extend(g8::cases());
    out
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Run the real-time cases.
    pub slow: bool,
    /// How many batches the rate-limit case sends before it gives up on a 429.
    pub rate_attempts: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            slow: true,
            rate_attempts: 400,
        }
    }
}

pub struct Ctx {
    pub sync: SyncCtx,
    pub opts: Options,
}

/// A document with its owner and an agent of the owner.
pub struct Scene {
    pub owner: User,
    pub doc: String,
    /// The owner's `edit` token for all documents, as an agent presents it.
    pub agent: Browser,
    pub token_id: String,
    pub token: String,
}

impl Ctx {
    pub fn new(sync: SyncCtx, opts: Options) -> Ctx {
        Ctx { sync, opts }
    }

    /// A caller presenting only this token.
    pub fn agent(&self, token: &str) -> Browser {
        self.sync.auth.agent(token)
    }

    /// A new person, a document of theirs with this text, and their agent.
    pub fn scene(&self, what: &str, text: &[u8]) -> Result<Scene, Fail> {
        let mut owner = self.sync.user(what)?;
        let doc = self.create(&mut owner, what, text)?;
        let (token_id, token) = self.sync.token(&mut owner, "edit", None, None)?;
        let agent = self.agent(&token);
        Ok(Scene {
            owner,
            doc,
            agent,
            token_id,
            token,
        })
    }

    /// Creates a document with a title.
    pub fn create(&self, u: &mut User, title: &str, text: &[u8]) -> Result<String, Fail> {
        let r = u.b.send(
            "POST",
            "/api/documents",
            &[("X-Diagrove-Title", title)],
            Body::Xml(text),
        );
        ensure!(
            r.status == 201,
            "setup: creating a document answered {} {}",
            r.status,
            short(&r)
        );
        need(
            r.json_body().and_then(|v| {
                v.get("id").map(|i| {
                    i.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| i.to_string())
                })
            }),
            "a document id",
        )
    }
}

/// The start of a response body, for messages.
pub fn short(r: &Response) -> String {
    let t = r.text_body();
    match t.char_indices().nth(300) {
        Some((i, _)) => format!("{}...", &t[..i]),
        None => t,
    }
}

pub fn page_path(doc: &str, page: &str, what: &str) -> String {
    format!(
        "/api/documents/{doc}/pages/{}/{what}",
        diagrove_authjudge::http::encode(page)
    )
}

/// `POST /api/documents/{id}/ops` with these operations.
pub fn ops(b: &mut Browser, doc: &str, ops: Value) -> Response {
    b.post(&format!("/api/documents/{doc}/ops"), &json!({"ops": ops}))
}

/// A batch that must be applied; returns its answer.
pub fn ops_ok(b: &mut Browser, doc: &str, list: Value) -> Result<Value, Fail> {
    let r = ops(b, doc, list);
    ensure!(
        r.status == 200,
        "the batch answered {} {} (expected 200)",
        r.status,
        short(&r)
    );
    need(r.json_body(), "a JSON body from the batch")
}

/// A batch that must be refused as 422 `invalid` with `op` and `code`.
pub fn ops_refused(b: &mut Browser, doc: &str, list: Value, op: u64, code: &str) -> Check {
    let r = ops(b, doc, list);
    ensure!(
        r.status == 422,
        "the batch answered {} {} (expected 422 with code {code})",
        r.status,
        short(&r)
    );
    let v = need(r.json_body(), "a JSON body from the refused batch")?;
    ensure!(
        v.get("error").and_then(Value::as_str) == Some("invalid"),
        "the refusal's error is {} (expected \"invalid\")",
        v.get("error").unwrap_or(&Value::Null)
    );
    ensure!(
        v.get("code").and_then(Value::as_str) == Some(code),
        "the refusal's code is {} (expected {code:?}): {}",
        v.get("code").unwrap_or(&Value::Null),
        short(&r)
    );
    ensure!(
        v.get("op").and_then(Value::as_u64) == Some(op),
        "the refusal's op is {} (expected {op}, counted from 0)",
        v.get("op").unwrap_or(&Value::Null)
    );
    ensure!(
        v.get("message").is_some_and(Value::is_string),
        "the refusal has no message"
    );
    Ok(())
}

/// `GET .../elements`: the body.
pub fn elements_body(b: &mut Browser, doc: &str, page: &str) -> Result<Value, Fail> {
    let r = b.get(&page_path(doc, page, "elements"));
    ensure!(
        r.status == 200,
        "GET elements of page {page} answered {} {}",
        r.status,
        short(&r)
    );
    need(r.json_body(), "a JSON body from elements")
}

/// The elements of a page, in the order the server lists them.
pub fn elements(b: &mut Browser, doc: &str, page: &str) -> Result<Vec<Value>, Fail> {
    let v = elements_body(b, doc, page)?;
    need(
        v.get("elements").and_then(Value::as_array).cloned(),
        "an `elements` array",
    )
}

pub fn find<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter()
        .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
}

/// One element by id, through the whole list.
pub fn element(b: &mut Browser, doc: &str, page: &str, id: &str) -> Result<Value, Fail> {
    let list = elements(b, doc, page)?;
    need(
        find(&list, id).cloned(),
        &format!("element {id} in elements"),
    )
}

/// Whether the page has no element with this id (`?ids=` answers 404).
pub fn absent(b: &mut Browser, doc: &str, page: &str, id: &str) -> Result<bool, Fail> {
    let list = elements(b, doc, page)?;
    Ok(find(&list, id).is_none())
}

pub fn outline(b: &mut Browser, doc: &str, page: &str) -> Result<String, Fail> {
    let r = b.get(&page_path(doc, page, "outline"));
    ensure!(
        r.status == 200,
        "GET outline of page {page} answered {} {}",
        r.status,
        short(&r)
    );
    Ok(r.text_body())
}

/// The live state, from the outline's `X-Diagrove-State`.
pub fn state(b: &mut Browser, doc: &str) -> Result<String, Fail> {
    let r = b.get(&page_path(doc, "@1", "outline"));
    ensure!(r.status == 200, "GET outline answered {}", r.status);
    need(
        r.header("x-diagrove-state").map(str::to_owned),
        "the X-Diagrove-State header on the outline",
    )
}

pub fn pages(b: &mut Browser, doc: &str) -> Result<Vec<Value>, Fail> {
    let r = b.get(&format!("/api/documents/{doc}/pages"));
    ensure!(
        r.status == 200,
        "GET pages answered {} {}",
        r.status,
        short(&r)
    );
    need(
        r.json_body().and_then(|v| v.as_array().cloned()),
        "an array of pages",
    )
}

/// Whether a JSON id (08: "Ids are opaque strings"; a number is read as its
/// digits) is this id.
pub fn id_is(v: &Value, id: &str) -> bool {
    match v {
        Value::String(s) => s == id,
        Value::Number(n) => n.to_string() == id,
        _ => false,
    }
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// A box `{x, y, width, height}` as numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box4 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Box4 {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn near(&self, x: f64, y: f64, w: f64, h: f64) -> bool {
        close(self.x, x) && close(self.y, y) && close(self.w, w) && close(self.h, h)
    }
}

pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01
}

pub fn box_of(v: &Value) -> Option<Box4> {
    let b = Box4 {
        x: v.get("x")?.as_f64()?,
        y: v.get("y")?.as_f64()?,
        w: v.get("width")?.as_f64()?,
        h: v.get("height")?.as_f64()?,
    };
    Some(b)
}

/// An element's `bounds`.
pub fn bounds(e: &Value) -> Result<Box4, Fail> {
    need(
        e.get("bounds").and_then(box_of),
        &format!("bounds of element {}", str_of(e, "id")),
    )
}

/// An element's stored `geometry` box.
pub fn geometry(e: &Value) -> Result<Box4, Fail> {
    need(
        e.get("geometry").and_then(box_of),
        &format!("geometry of element {}", str_of(e, "id")),
    )
}

/// A style string as its segments, empty ones dropped.
pub fn style(e: &Value) -> Vec<String> {
    str_of(e, "style")
        .split(';')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn style_value(e: &Value, key: &str) -> Option<String> {
    style(e).iter().rev().find_map(|s| {
        s.split_once('=')
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v.to_owned())
    })
}

/// The ids of `changed` in a batch answer.
pub fn changed(v: &Value) -> Vec<String> {
    v.get("changed")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The id `created` gives for operation `op`.
pub fn created(v: &Value, op: u64) -> Option<String> {
    v.get("created")?
        .as_array()?
        .iter()
        .find(|c| c.get("op").and_then(Value::as_u64) == Some(op))?
        .get("id")?
        .as_str()
        .map(str::to_owned)
}

/// The width and height in a PNG's header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let n = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    Some((n(16), n(20)))
}

/// Expects an error of the contract: the status and `error` code.
pub fn expect_error(r: &Response, status: u16, code: &str, what: &str) -> Check {
    ensure!(
        r.status == status,
        "{what}: answered {} {} (expected {status} {code})",
        r.status,
        short(r)
    );
    ensure!(
        r.error_code().as_deref() == Some(code),
        "{what}: the error code is {:?} (expected {code:?})",
        r.error_code()
    );
    Ok(())
}

/// A run's results, in case order.
pub struct Run {
    pub server: String,
    pub results: Vec<CaseResult>,
}

/// Runs every case (or those matching `filter`: part of a name, a group or
/// an area).
pub fn run(ctx: &Ctx, filter: Option<&str>, progress: bool) -> Result<Run, String> {
    ctx.sync.auth.sync_clock()?;
    let all = cases();
    let total = all.len();
    let mut results = Vec::new();
    for (i, c) in all.into_iter().enumerate() {
        if filter.is_some_and(|f| !c.name.contains(f) && c.row != f && c.area != f) {
            continue;
        }
        if progress {
            eprint!("\r[{}/{}] {:70}", i + 1, total, truncate(&c.name, 70));
        }
        let _ = ctx.sync.auth.sync_clock();
        let started = Instant::now();
        let outcome = if c.slow && !ctx.opts.slow {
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
    Ok(Run {
        server: ctx.sync.auth.setup.public_url.clone(),
        results,
    })
}

fn truncate(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}
