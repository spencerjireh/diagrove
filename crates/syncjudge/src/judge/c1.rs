//! C1: replicas converge. Randomised runs (12-evals "Randomised runs"):
//! clients of mixed roles edit through fault proxies while frames are
//! duplicated, reordered and replayed, imports are shuffled, groups are
//! partitioned, the server is killed and restarted, and roles, saves and
//! restores change things over HTTP; then the faults stop, every client
//! reconnects, and the oracles O1 to O6 judge the end state.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use diagrove_authjudge::judge::User;
use serde_json::{json, Value};

use super::hostile::{nums, Forge};
use super::proxy::{Plan, Proxy};
use super::{case, docs, Case, Check, Ctx, Fail};
use crate::client::{holds_all, holds_any, Answer, Client, ConnectError, Spans};
use crate::gen::Gen;
use crate::rng::Rng;

const RUNS: &str = "12-evals Randomised runs (C1), oracles O1 to O6; 08 Sync protocol contract";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Editor,
    Agent,
    Tab,
    Viewer,
    Commenter,
    Anonymous,
    ReadToken,
    Hostile,
}

impl Kind {
    fn writes(self) -> bool {
        matches!(self, Kind::Editor | Kind::Agent | Kind::Tab | Kind::Hostile)
    }
}

fn mix(n: usize) -> Vec<Kind> {
    use Kind::*;
    let base = [
        Editor, Agent, Viewer, Hostile, Tab, Commenter, Anonymous, ReadToken,
    ];
    match n {
        2 => vec![Editor, Agent],
        5 => vec![Editor, Agent, Viewer, Hostile, Tab],
        _ => (0..n)
            .map(|i| {
                if i < base.len() {
                    base[i]
                } else {
                    [Editor, Agent, Viewer, Editor, Tab][i % 5]
                }
            })
            .collect(),
    }
}

struct Member {
    kind: Kind,
    client: Client,
    proxy: Proxy,
    /// Never reset (O6 applies).
    reset_ever: bool,
    /// The first `sent` index after the last reset (replays come from here).
    epoch: usize,
    /// Rejected updates (O5).
    rejected: Vec<(usize, Spans)>,
    cut_until: Option<Instant>,
    grant: Option<String>,
    lowered: bool,
}

struct Run<'a> {
    ctx: &'a Ctx,
    rng: Rng,
    owner: User,
    doc: String,
    members: Vec<Member>,
    log: String,
    faults: BTreeMap<&'static str, usize>,
    operations: usize,
    initial: diagrove_model::Document,
}

fn corpus() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/roundtrip");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    // Files with XML comments are left out: deleting an element in one
    // rewrites its passthrough, which V4 refuses. So are bare
    // `<mxGraphModel>` files: the exporter keeps that form, which has no
    // page name, so a rename never reaches a sealed text (see the README).
    // So are files with an element whose id repeats an earlier one's: 08
    // (seventh amendment) keeps those as written and outside the rule that a
    // version's import equals the live document, so a save of one cannot be
    // judged by reading it back.
    out.retain(|p| {
        p.extension().is_some_and(|e| e == "drawio")
            && std::fs::read(p).is_ok_and(|b| {
                !b.windows(4).any(|w| w == b"<!--")
                    && b.windows(7).any(|w| w == b"<mxfile")
                    && b.len() < 400_000
                    && !repeats_an_id(&b)
            })
    });
    out.sort();
    out
}

impl Run<'_> {
    fn note(&mut self, s: String) {
        let _ = writeln!(self.log, "{s}");
    }

    fn fault(&mut self, k: &'static str) {
        *self.faults.entry(k).or_default() += 1;
    }

    fn connect(&mut self, i: usize) {
        let m = &mut self.members[i];
        if m.client.is_open() {
            return;
        }
        if m.client.replica.is_some()
            && m.client
                .last_close()
                .is_some_and(|c| c.code == 4409 && (c.reason == "reset" || c.reason == "peer"))
        {
            m.client.reset();
            m.reset_ever = true;
            m.epoch = m.client.sent.len();
        }
        let before = m.client.sent.len();
        match m.client.connect() {
            Ok(()) => {
                let name = m.client.name.clone();
                // Replay an old update of this epoch now and then.
                if m.kind.writes()
                    && !m.client.readonly()
                    && self.rng.chance(0.2)
                    && before > m.epoch
                {
                    let j = m.epoch + self.rng.below(before - m.epoch);
                    if !m.client.sent[j].hostile {
                        let b = m.client.sent[j].bytes.clone();
                        m.client.send_update(b, false, true);
                        self.fault("replays");
                    }
                }
                self.note(format!(
                    "{name} connected (socket {})",
                    self.members[i].client.socket()
                ));
            }
            Err(ConnectError::Closed(c)) if c.code == 4409 => {
                m.client.reset();
                m.reset_ever = true;
                m.epoch = m.client.sent.len();
            }
            Err(_) => {}
        }
    }

    fn hostile_update(&mut self, i: usize) {
        let kind = self.rng.below(4);
        let m = &mut self.members[i];
        let Some(f) = Forge::of(&m.client, None) else {
            return;
        };
        let ok = match kind {
            0 => f.doc.get_map("evil").insert("x", 1).ok(),
            1 => f
                .shape()
                .and_then(|t| f.meta(t).insert("pos", nums(&[1.0, 2.0, 3.0])).ok()),
            2 => f.doc.get_map("meta").insert("schema", 9).ok(),
            _ => f
                .layer()
                .and_then(|l| f.new_node(Some(l), "judge-k9", 9))
                .map(|_| ()),
        };
        if ok.is_none() {
            return;
        }
        let bytes = f.finish();
        if bytes.is_empty() {
            return;
        }
        let j = m.client.send_update(bytes, true, false);
        let sp = m.client.sent[j].spans.clone();
        m.rejected.push((j, sp));
        self.fault("invalid_updates");
    }

    fn step_member(&mut self, i: usize, gen_rng: &mut Rng) {
        if let Some(t) = self.members[i].cut_until {
            if Instant::now() < t {
                return;
            }
            self.members[i].proxy.partition(false);
            self.members[i].cut_until = None;
        }
        if self.members[i].client.needs_resync {
            self.members[i].client.needs_resync = false;
            self.members[i].client.close();
        }
        if !self.members[i].client.is_open() {
            self.connect(i);
            return;
        }
        let kind = self.members[i].kind;
        let writable = kind.writes()
            && !self.members[i].client.readonly()
            && self.members[i].client.welcome.is_some();
        if writable && self.rng.chance(0.6) {
            if kind == Kind::Hostile && self.rng.chance(0.08) {
                self.hostile_update(i);
                return;
            }
            let roll = self.rng.below(100);
            let c = &mut self.members[i].client;
            let did = if roll < 8 {
                c.undo()
            } else if roll < 12 {
                c.redo()
            } else if roll < 17 {
                let r = c.replica.as_ref();
                let a = r.and_then(|r| Gen { rng: gen_rng }.ops(r));
                let b = r.and_then(|r| Gen { rng: gen_rng }.ops(r));
                match (a, b) {
                    (Some(a), Some(b)) => {
                        let ok = c.edit_reordered(a, b);
                        if ok {
                            *self.faults.entry("reorders").or_default() += 1;
                        }
                        ok
                    }
                    _ => false,
                }
            } else {
                match c.replica.as_ref().and_then(|r| Gen { rng: gen_rng }.ops(r)) {
                    Some(ops) => c.edit(ops),
                    None => false,
                }
            };
            if did {
                self.operations += 1;
                if self.rng.chance(0.05) {
                    let c = &mut self.members[i].client;
                    if let Some(last) = c
                        .sent
                        .last()
                        .filter(|s| !s.hostile)
                        .map(|s| s.bytes.clone())
                    {
                        c.send_update(last, false, true);
                        self.fault("duplicates");
                    }
                }
            }
        } else if self.rng.chance(0.1) && kind != Kind::Anonymous {
            let x = self.rng.below(800) as f64;
            self.members[i]
                .client
                .presence(json!({"cursor": {"page": "p", "x": x, "y": 1}}));
        }
    }

    fn http_event(&mut self) {
        let roll = self.rng.below(3);
        match roll {
            0 => {
                // Lower an editor to viewer, or raise it back.
                let Some(i) = self
                    .members
                    .iter()
                    .position(|m| m.kind == Kind::Editor && m.grant.is_some())
                else {
                    return;
                };
                let g = self.members[i].grant.clone().unwrap_or_default();
                let to = if self.members[i].lowered {
                    "editor"
                } else {
                    "viewer"
                };
                let d = self.doc.clone();
                if self.ctx.change_grant(&mut self.owner, &d, &g, to).is_ok() {
                    self.members[i].lowered = !self.members[i].lowered;
                    self.fault("role_changes");
                    self.note(format!(
                        "grant of {} set to {to}",
                        self.members[i].client.name
                    ));
                }
            }
            1 => {
                let d = self.doc.clone();
                let Ok((v, text)) = self.ctx.read(&mut self.owner, &d) else {
                    return;
                };
                let Some(doc) = docs::import(&text) else {
                    return;
                };
                // A valid body: one new shape on the first page's first layer
                // (the layer is not always `1` in corpus files).
                let Some(layer) = doc
                    .pages
                    .first()
                    .and_then(|p| p.layers().first().map(|l| l.id.clone()))
                else {
                    return;
                };
                let n = self.faults.get("puts").copied().unwrap_or(0);
                let cell = format!(
                    "<mxCell id=\"saved-by-put-{n}\" value=\"put\" vertex=\"1\" parent=\"{}\"><mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></root>",
                    xml_attr(&layer)
                );
                let body = diagrove_compat_drawio::export(&doc).replacen("</root>", &cell, 1);
                let r = self.ctx.put(&mut self.owner, &d, v, body.as_bytes());
                self.fault("puts");
                self.note(format!("PUT at version {v}: {}", r.status));
            }
            _ => {
                let d = self.doc.clone();
                let r = self
                    .owner
                    .b
                    .post_empty(&format!("/api/documents/{d}/versions/1/restore"));
                self.fault("restores");
                self.note(format!("restore of version 1: {}", r.status));
            }
        }
    }

    fn kill(&mut self) -> bool {
        if self.ctx.control.is_none() {
            return false;
        }
        self.note("kill".into());
        if let Err(super::Fail::Mismatch(e) | super::Fail::Skip(e) | super::Fail::Undecided(e)) =
            self.ctx.restart()
        {
            self.note(format!("restart failed: {e}"));
            return false;
        }
        self.fault("kills");
        true
    }

    fn summary(&self) -> String {
        let mut out = String::new();
        for m in &self.members {
            let c = &m.client;
            let acked = c
                .sent
                .iter()
                .filter(|s| matches!(s.answer, Some((Answer::Ack(_), _))))
                .count();
            let _ = writeln!(
                out,
                "{} {:?}: sockets {}, sent {}, acked {}, broadcasts {}, resets {}, closes {:?}, violations {:?}",
                c.name,
                m.kind,
                c.sockets,
                c.sent.len(),
                acked,
                c.broadcasts.len(),
                c.resets,
                c.closes.iter().map(|(_, cl, _)| cl.code).collect::<Vec<_>>(),
                c.violations
            );
        }
        out
    }
}

fn setup<'a>(ctx: &'a Ctx, n: usize, seed: u64) -> Result<Run<'a>, Fail> {
    let mut rng = Rng::new(seed);
    let files = corpus();
    let text = if rng.chance(0.3) || files.is_empty() {
        docs::base(&format!("run {seed}"))
    } else {
        let p = rng.pick(&files).cloned().unwrap_or_default();
        std::fs::read(&p).unwrap_or_else(|_| docs::base("run"))
    };
    let initial = docs::import(&text)
        .ok_or_else(|| Fail::Mismatch("setup: the start document does not import".into()))?;
    let mut owner = ctx.user(&format!("c1 owner {seed}"))?;
    let doc = ctx.create(&mut owner, &text)?;
    let kinds = mix(n);
    let n_users = (n / 4).clamp(1, 8);
    let mut editors: Vec<User> = Vec::new();
    for k in 0..n_users {
        editors.push(ctx.user(&format!("c1 editor {seed} {k}"))?);
    }
    let mut grants = Vec::new();
    for e in &editors {
        grants.push(ctx.grant(&mut owner, &doc, e, "editor")?);
    }
    let viewer = ctx.user(&format!("c1 viewer {seed}"))?;
    ctx.grant(&mut owner, &doc, &viewer, "viewer")?;
    let commenter = ctx.user(&format!("c1 commenter {seed}"))?;
    ctx.grant(&mut owner, &doc, &commenter, "commenter")?;
    let (_, agent_secret) = ctx.token(&mut editors[0], "edit", None, None)?;
    let (_, read_secret) = ctx.token(&mut owner, "read", None, None)?;
    let link = ctx.link(&mut owner, &doc, "viewer", None)?;
    let mut members = Vec::new();
    let mut lowered_one = false;
    for (i, k) in kinds.iter().enumerate() {
        let proxy = Proxy::with_seed(&ctx.server, rng.next_u64()).map_err(Fail::Mismatch)?;
        let delay_p = if rng.chance(0.7) {
            rng.range(0.05, 0.3)
        } else {
            0.0
        };
        let cut_p = if rng.chance(0.6) {
            rng.range(0.02, 0.08)
        } else {
            0.0
        };
        proxy.set_plan(Plan {
            delay_p,
            delay_max_ms: 500,
            cut_p,
        });
        let u = i % n_users;
        let (mut ep, grant) = match k {
            Kind::Editor | Kind::Hostile => {
                let g = if *k == Kind::Editor && !lowered_one && u > 0 {
                    lowered_one = true;
                    Some(grants[u].clone())
                } else {
                    None
                };
                (ctx.ep_session(&editors[u], &doc), g)
            }
            Kind::Tab => (ctx.ep_session(&editors[0], &doc), None),
            Kind::Agent => (ctx.ep_token(&agent_secret, &doc), None),
            Kind::Viewer => (ctx.ep_session(&viewer, &doc), None),
            Kind::Commenter => (ctx.ep_session(&commenter, &doc), None),
            Kind::Anonymous => (ctx.ep_link(&link), None),
            Kind::ReadToken => (ctx.ep_token(&read_secret, &doc), None),
        };
        ep.via = Some(proxy.addr);
        let mut client = Client::new(&format!("{:?}{i}", k).to_lowercase(), ep);
        if rng.chance(0.3) {
            client.shuffle_imports = Some(Rng::new(rng.next_u64()));
        }
        members.push(Member {
            kind: *k,
            client,
            proxy,
            reset_ever: false,
            epoch: 0,
            rejected: Vec::new(),
            cut_until: None,
            grant,
            lowered: false,
        });
    }
    // The lowered editor must be a separate user (only its grant changes).
    if !lowered_one {
        if let Some(m) = members.iter_mut().find(|m| m.kind == Kind::Editor) {
            m.grant = None;
        }
    }
    Ok(Run {
        ctx,
        rng,
        owner,
        doc,
        members,
        log: String::new(),
        faults: BTreeMap::new(),
        operations: 0,
        initial,
    })
}

/// One randomised run. Returns the reasons it failed, if any.
fn one_run(ctx: &Ctx, n: usize, seed: u64, steps: usize) -> Result<(), Fail> {
    let mut run = setup(ctx, n, seed)?;
    let mut gen_rng = Rng::new(seed ^ 0x9e37_79b9);
    let started = Instant::now();
    for i in 0..run.members.len() {
        run.connect(i);
    }
    let kills = if ctx.control.is_some() && run.rng.chance(0.6) {
        1 + run.rng.below(2)
    } else {
        0
    };
    let kill_at: Vec<usize> = (0..kills).map(|_| run.rng.below(steps)).collect();
    let long_partition = ctx.opts.slow && run.rng.chance(0.3);
    for step in 0..steps {
        for i in 0..run.members.len() {
            run.step_member(i, &mut gen_rng);
        }
        let wait = Duration::from_millis(if n > 10 { 2 } else { 8 });
        for m in run.members.iter_mut() {
            m.client.pump(wait);
        }
        if kill_at.contains(&step) {
            run.kill();
        }
        if run.rng.chance(0.03) {
            run.http_event();
        }
        if run.rng.chance(0.03) {
            // A partition: a group cut off while the rest keep editing.
            let k = 1 + run.rng.below((run.members.len() / 2).max(1));
            let secs = if long_partition && !run.faults.contains_key("long_partitions") {
                run.fault("long_partitions");
                11.0
            } else {
                run.rng.range(0.5, 2.5)
            };
            for _ in 0..k {
                let i = run.rng.below(run.members.len());
                run.members[i].proxy.partition(true);
                run.members[i].cut_until = Some(Instant::now() + Duration::from_secs_f64(secs));
            }
            run.fault("partitions");
        }
    }
    // Raise a lowered editor again so that its held changes can go out.
    for i in 0..run.members.len() {
        if run.members[i].lowered {
            if let Some(g) = run.members[i].grant.clone() {
                let d = run.doc.clone();
                let _ = ctx.change_grant(&mut run.owner, &d, &g, "editor");
                run.members[i].lowered = false;
            }
        }
    }
    // Quiescence: the faults stop and every client reconnects (12-evals
    // "Randomised runs"). A socket that looks open may be a dead half of a
    // cut or partitioned connection, so each is closed and opened again;
    // its unacknowledged changes are resent after the new handshake.
    for m in run.members.iter_mut() {
        m.proxy.set_plan(Plan::default());
        m.proxy.partition(false);
        m.cut_until = None;
        m.client.pump(Duration::from_millis(20));
        m.client.close();
        m.client.abort();
    }
    let q = Instant::now();
    let deadline = q + Duration::from_secs(90);
    loop {
        for i in 0..run.members.len() {
            if run.members[i].client.needs_resync {
                run.members[i].client.needs_resync = false;
                run.members[i].client.close();
            }
            if !run.members[i].client.is_open() || run.members[i].client.welcome.is_none() {
                run.connect(i);
            }
        }
        let mut all = true;
        for m in run.members.iter_mut() {
            if !m.client.settle(Duration::from_millis(300)) || !m.client.is_open() {
                all = false;
            }
        }
        if all || Instant::now() >= deadline {
            break;
        }
    }
    // No frame sent for 2 s; the replicas catch up on what others sent.
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        for m in run.members.iter_mut() {
            m.client.pump(Duration::from_millis(100));
        }
        let first = run.members[0].client.vv();
        if run.members.iter().all(|m| m.client.vv() == first) || Instant::now() >= end {
            break;
        }
    }
    std::thread::sleep(Duration::from_secs(2));
    for m in run.members.iter_mut() {
        m.client.pump(Duration::from_millis(50));
    }
    let converge_ms = q.elapsed().as_secs_f64() * 1000.0;
    let fresh = ctx.connect("fresh", ctx.ep_session(&run.owner, &run.doc))?;
    let verdict = oracles(ctx, &mut run, &fresh);
    {
        let mut m = ctx.metrics();
        m.runs += 1;
        m.operations += run.operations;
        m.converge_ms.push(converge_ms);
        for (k, v) in &run.faults {
            *m.faults.entry((*k).to_owned()).or_default() += v;
        }
        let (cuts, delays) = run.members.iter().fold((0, 0), |(c, d), m| {
            (c + m.proxy.cuts(), d + m.proxy.delays())
        });
        *m.faults.entry("cuts".into()).or_default() += cuts;
        *m.faults.entry("delays".into()).or_default() += delays;
        if let Err(Fail::Mismatch(e)) = &verdict {
            m.failed_runs.push(format!("{n} sockets, seed {seed}: {e}"));
        }
    }
    if let Err(Fail::Mismatch(e)) = &verdict {
        let text = format!(
            "seed {seed}, {n} sockets, {steps} steps, {:.1} s\nfailed: {e}\nfaults: {:?}\n\n{}\n{}",
            started.elapsed().as_secs_f64(),
            run.faults,
            run.summary(),
            run.log
        );
        if let Ok(mut l) = ctx.logs.lock() {
            l.push((format!("c1-{n}-{seed}"), text));
        }
    }
    verdict
}

fn oracles(ctx: &Ctx, run: &mut Run, fresh: &Client) -> Check {
    let fr = super::need(fresh.replica.as_ref(), "the fresh client's replica")?;
    let fv = super::need(fresh.vv(), "the fresh client's vv")?;
    let fdoc = fr.document().clone();
    // O1.
    for m in &run.members {
        let r = super::need(m.client.replica.as_ref(), "a replica")?;
        super::ensure!(
            r.same_state(fr),
            "O1: {} ({:?}) did not converge with the fresh client (open {}, vv {:?}, fresh vv {:?}; {})",
            m.client.name,
            m.kind,
            m.client.is_open(),
            m.client.vv(),
            fresh.vv(),
            docs::difference(r.document(), &fdoc)
        );
        super::ensure!(
            docs::same(r.document(), &fdoc),
            "O1: {}'s document differs: {}",
            m.client.name,
            docs::difference(r.document(), &fdoc)
        );
    }
    // O2.
    let d = run.doc.clone();
    let (etag, text) = ctx.read(&mut run.owner, &d)?;
    let got = super::need(docs::import(&text), "O2: the read imports")?;
    let versions = ctx.versions(&mut run.owner, &d)?;
    if !docs::same(&got, &fdoc) {
        let kinds: Vec<String> = versions
            .iter()
            .map(|v| format!("{}:{}", v["version"], v["kind"].as_str().unwrap_or("?")))
            .collect();
        return super::fail(format!(
            "O2: the read (version {etag}; versions {}) differs from the converged document: {}; storage {}",
            kinds.join(" "),
            docs::difference(&got, &fdoc),
            ctx.storage(&d).map(|v| v.to_string()).unwrap_or_default()
        ));
    }
    let latest = versions
        .iter()
        .find(|v| v["version"].as_u64() == Some(etag))
        .cloned()
        .unwrap_or(Value::Null);
    let kind = latest["kind"].as_str().unwrap_or("");
    if kind != "create" && kind != "save" {
        super::ensure!(
            text == diagrove_compat_drawio::export(&fdoc).into_bytes(),
            "O2: the latest version ({kind}) is not the exporter's output byte for byte"
        );
    }
    super::ensure!(
        ctx.meta_version(&mut run.owner, &d)? == etag,
        "O2: meta's version differs from the ETag"
    );
    let st = ctx.storage(&d)?;
    super::ensure!(
        st["version"].as_u64() == Some(etag) && st["unsealed"] == false,
        "O2: storage {st} disagrees with ETag {etag}"
    );
    // O3.
    for p in &fdoc.pages {
        let before: Vec<String> = run
            .initial
            .pages
            .iter()
            .find(|q| q.id == p.id)
            .map(|q| q.validate().iter().map(|x| format!("{x:?}")).collect())
            .unwrap_or_default();
        let bad: Vec<String> = p
            .validate()
            .iter()
            .filter(|x| !matches!(x, diagrove_model::Invalid::DanglingTerminal { .. }))
            .map(|x| format!("{x:?}"))
            .filter(|x| !before.contains(x))
            .collect();
        super::ensure!(
            bad.is_empty(),
            "O3: page {:?} breaks the invariants: {}",
            p.id,
            bad.join(", ")
        );
    }
    super::ensure!(
        docs::same(&fr.rebuilt_document(), &fdoc),
        "O3: rebuilt_document() differs from document()"
    );
    // O5 by content: nothing any forged update wrote is in the fresh
    // client's state or any replica, whatever the server answered.
    if run.members.iter().any(|m| !m.rejected.is_empty()) {
        if let Some(what) = forged_content(&fr.snapshot()) {
            return super::fail(format!(
                "O5: the fresh client's state holds {what}, written only by a refused update"
            ));
        }
        for m in &run.members {
            if let Some(what) = m
                .client
                .replica
                .as_ref()
                .and_then(|r| forged_content(&r.snapshot()))
            {
                return super::fail(format!(
                    "O5: {}'s state holds {what}, written only by a refused update",
                    m.client.name
                ));
            }
        }
    }
    // O4, O5, O6.
    for m in &run.members {
        let c = &m.client;
        for s in &c.sent {
            if !s.hostile && matches!(s.answer, Some((Answer::Ack(_), _))) {
                super::ensure!(
                    holds_all(&fv, &s.spans),
                    "O4: an acknowledged update of {} (seq {} on socket {}) is missing",
                    c.name,
                    s.seq,
                    s.socket
                );
            }
        }
        for (j, sp) in &m.rejected {
            let s = &c.sent[*j];
            if let Some((Answer::Ack(_), _)) = &s.answer {
                return super::fail(format!(
                    "O5: an invalid update of {} was acknowledged",
                    c.name
                ));
            }
            // Spans are judged only for an update the server answered with
            // `reject`: the forged update used the client's peer and next
            // counters, so when it never reached the server, or its answer
            // was lost to a cut or a kill, the client legitimately sends
            // honest changes under the same (peer, counter) span. What the
            // forged update wrote is judged by content below either way.
            if !matches!(s.answer, Some((Answer::Reject(..), _))) {
                continue;
            }
            super::ensure!(
                !holds_any(&fv, sp),
                "O5: a refused update of {} landed in the fresh client's state",
                c.name
            );
            for o in &run.members {
                super::ensure!(
                    !o.client.vv().is_some_and(|v| holds_any(&v, sp)),
                    "O5: a refused update of {} reached {}",
                    c.name,
                    o.client.name
                );
            }
            // The 4409 must follow; a socket the proxy or a kill cut first
            // (1006) cannot show it (C7 judges the close without faults).
            let code = c
                .closes
                .iter()
                .find(|(sock, _, _)| *sock == s.socket)
                .map(|(_, cl, _)| cl.code);
            super::ensure!(
                matches!(code, Some(4409) | Some(1006)),
                "O5: {}'s socket closed {:?} after a reject (expected 4409)",
                c.name,
                code
            );
        }
        if !m.reset_ever && m.kind.writes() {
            for sp in &c.made {
                super::ensure!(
                    holds_all(&fv, sp),
                    "O6: a change {} made (never reset) is missing",
                    c.name
                );
            }
        }
        super::ensure!(
            c.violations.is_empty(),
            "{}: frames the contract does not allow: {}",
            c.name,
            c.violations.join("; ")
        );
    }
    Ok(())
}

/// Whether the importer met an element whose id repeats an earlier
/// element's on the same page (it reports each as a warning and keeps the
/// element out of the model).
fn repeats_an_id(text: &[u8]) -> bool {
    diagrove_compat_drawio::import(text).is_ok_and(|i| {
        i.warnings
            .iter()
            .any(|w| w.message.starts_with("duplicate cell id"))
    })
}

/// `s` escaped for an XML attribute value.
fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// What a forged update of `hostile_update` writes, if a state holds any of
/// it: a root map `evil`, `meta.schema` 9, a node `judge-k9`, or a `pos` of
/// three numbers. No honest client writes any of these.
fn forged_content(snapshot: &[u8]) -> Option<String> {
    use loro::{LoroDoc, LoroValue};
    fn walk(v: &LoroValue, key: Option<&str>) -> Option<String> {
        match v {
            LoroValue::Map(m) => m.iter().find_map(|(k, x)| walk(x, Some(k.as_str()))),
            LoroValue::List(l) => {
                if key == Some("pos") && l.len() == 3 {
                    return Some("a pos of three numbers".into());
                }
                l.iter().find_map(|x| walk(x, None))
            }
            LoroValue::String(t) if t.as_str() == "judge-k9" => Some("the node judge-k9".into()),
            _ => None,
        }
    }
    let doc = LoroDoc::from_snapshot(snapshot).ok()?;
    let root = doc.get_deep_value();
    let LoroValue::Map(m) = &root else {
        return None;
    };
    if m.contains_key("evil") {
        return Some("the root map evil".into());
    }
    if let Some(LoroValue::Map(meta)) = m.get("meta") {
        if matches!(meta.get("schema"), Some(LoroValue::I64(9))) {
            return Some("meta.schema 9".into());
        }
    }
    walk(&root, None)
}

fn runs_case(n: usize, slow: bool) -> Case {
    let c = case(
        "C1",
        "converge",
        format!("randomised runs with {n} sockets converge (O1 to O6)"),
        RUNS,
        move |ctx| {
            let steps = match n {
                2 => 80,
                5 => 60,
                20 => 40,
                _ => 25,
            };
            let mut failed = Vec::new();
            for r in 0..ctx.opts.runs.max(1) {
                let seed = ctx
                    .opts
                    .seed
                    .wrapping_mul(1000)
                    .wrapping_add((n * 100 + r) as u64);
                match one_run(ctx, n, seed, steps) {
                    Ok(()) => {}
                    Err(Fail::Mismatch(e)) => failed.push(format!("seed {seed}: {e}")),
                    Err(other) => return Err(other),
                }
            }
            super::ensure!(
                failed.is_empty(),
                "{} of {} runs failed: {}",
                failed.len(),
                ctx.opts.runs.max(1),
                failed.join(" | ")
            );
            Ok(())
        },
    );
    if slow {
        c.slow()
    } else {
        c
    }
}

pub fn cases() -> Vec<Case> {
    vec![
        runs_case(2, false),
        runs_case(5, false),
        case(
            "C1",
            "converge",
            "randomised runs with 20 sockets converge (O1 to O6)",
            RUNS,
            |ctx| {
                if !ctx.opts.heavy {
                    return Err(Fail::Skip(
                        "the 20 and 50 socket mixes run with --heavy".into(),
                    ));
                }
                (runs_case(20, false).run)(ctx)
            },
        ),
        case(
            "C1",
            "converge",
            "randomised runs with 50 sockets converge (O1 to O6)",
            RUNS,
            |ctx| {
                if !ctx.opts.heavy {
                    return Err(Fail::Skip(
                        "the 20 and 50 socket mixes run with --heavy".into(),
                    ));
                }
                (runs_case(50, false).run)(ctx)
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_repeated_id_is_seen() {
        let page = |cells: &str| {
            format!("<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>")
        };
        let cell =
            "<mxCell id=\"a\" vertex=\"1\" parent=\"1\"><mxGeometry as=\"geometry\"/></mxCell>";
        assert!(!super::repeats_an_id(page(cell).as_bytes()));
        assert!(super::repeats_an_id(
            page(&format!("{cell}{cell}")).as_bytes()
        ));
    }
}
