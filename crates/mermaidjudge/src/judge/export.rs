//! M5: the export of native shapes as a Mermaid flowchart source (06, "Contract (M5,
//! fourth round): export of native shapes"), judged through `diagrove to-mermaid` on
//! `.drawio` files the judge writes itself (`exportpages.rs`) or keeps written by hand
//! (`corpus/judge/mermaid/export`).
//!
//! The contract fixes the bytes, so the main check of a page is exact: the output is
//! the source the judge's own implementation of the rules gives (`stub/export.rs`),
//! which the hand-written files and tables hold to the contract in `cargo test`.

use super::exportpages;
use super::live::{Ctx, Unit};
use super::m1;
use crate::cells;
use crate::corpus::{Corpus, Kind};
use crate::drive::Ran;
use crate::structure::{Diagram, End, Flowchart, Line, Shape};
use crate::stub;
use crate::stub::export::Exported;
use crate::stub::fault::Faulty;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The time an ordinary command of a case gets.
pub const LIMIT: Duration = Duration::from_secs(20);
/// The time a huge page gets.
pub const HUGE_LIMIT: Duration = Duration::from_secs(30);

type Verdict = Result<(), String>;

/// A page with the export the contract gives it.
pub struct Page {
    pub name: String,
    /// The area of the rule the page is about; its exact case is in it.
    pub area: &'static str,
    /// The `.drawio` file.
    pub drawio: String,
    pub expected: Exported,
    /// Whether "What holds" covers the source: it is read back and upstream is its
    /// oracle. Not so for a text with an icon form.
    pub held: bool,
}

/// What the judge's implementation of the contract gives for page `number` of a file.
pub fn contract(drawio: &str, number: usize) -> Result<Exported, String> {
    let file = cells::read_page(drawio.as_bytes(), number)?;
    Ok(stub::export::flowchart(
        &stub::live::collapse(file, Faulty(None)),
        Faulty(None),
    ))
}

/// The areas every page has a case in, after the area of its rule.
pub const PAGE_AREAS: &[&str] = &[
    "x-stderr",
    "x-readback",
    "x-upstream",
    "x-same",
    "x-lines",
    "x-output",
];

/// The hand-written pages: `export/<area>-<name>.drawio` with the source expected in
/// `.mmd` and, when edges are left out, their lines in `.err`. A page that is not in
/// the form Diagrove writes (a live block written by hand) is named `.page` instead:
/// the workspace's corpus test holds every `.drawio` to a byte round trip, which 06
/// promises only for files Diagrove wrote.
pub fn hand(dir: &Path) -> Result<Vec<Page>, String> {
    let at = dir.join("export");
    let mut names: Vec<String> = std::fs::read_dir(&at)
        .map_err(|e| format!("{}: {e}", at.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("drawio" | "page")
            )
            .then(|| p.file_stem().and_then(|s| s.to_str()).map(str::to_owned))
            .flatten()
        })
        .collect();
    names.sort();
    let read =
        |p: PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    let mut out = Vec::new();
    for name in names {
        let file = at.join(format!("{name}.drawio"));
        let drawio = read(if file.exists() {
            file
        } else {
            at.join(format!("{name}.page"))
        })?;
        let source = read(at.join(format!("{name}.mmd")))?;
        let err = at.join(format!("{name}.err"));
        let left_out: Vec<String> = if err.exists() {
            read(err)?
                .lines()
                .map(|l| l.strip_prefix("left out edge ").unwrap_or(l).to_owned())
                .collect()
        } else {
            Vec::new()
        };
        let area = HAND_AREAS
            .iter()
            .find(|a| name.starts_with(&format!("{}-", &a[2..])))
            .ok_or_else(|| format!("export/{name}.drawio: its name starts with no area"))?;
        let ours = contract(&drawio, 1).map_err(|e| format!("export/{name}.drawio: {e}"))?;
        out.push(Page {
            name: format!("hand-{name}"),
            area,
            drawio,
            expected: Exported {
                source,
                left_out,
                structure: ours.structure,
            },
            held: true,
        });
    }
    Ok(out)
}

const HAND_AREAS: &[&str] = &[
    "x-classify",
    "x-ids",
    "x-form",
    "x-shapes",
    "x-links",
    "x-left-out",
    "x-edge-text",
    "x-html",
    "x-space",
    "x-escape",
    "x-mixed",
];

/// Every page: the hand-written ones, then the generated ones.
pub fn pages(dir: &Path) -> Result<Vec<Page>, String> {
    let mut all = hand(dir)?;
    all.extend(exportpages::generated());
    all.extend(exportpages::not_read_back().into_iter().map(|mut p| {
        p.held = false;
        p
    }));
    for (i, p) in all.iter().enumerate() {
        if all[..i].iter().any(|q| q.name == p.name) {
            return Err(format!("two pages are named {}", p.name));
        }
    }
    Ok(all)
}

/// `export/sources.json`: the expected source of every page, which the oracle script
/// gives to upstream Mermaid. Returns how many.
pub fn write_sources(dir: &Path, check: bool) -> Result<usize, String> {
    let all: BTreeMap<String, String> = pages(dir)?
        .into_iter()
        .filter(|p| p.held)
        .map(|p| (p.name, p.expected.source))
        .collect();
    let body = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())? + "\n";
    let at = dir.join("export").join("sources.json");
    if check {
        let had = std::fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        if had != body {
            return Err(format!(
                "{} is not what the pages give; write it again and run scripts/reference/mermaid/run.sh",
                at.display()
            ));
        }
    } else {
        std::fs::write(&at, body).map_err(|e| format!("{}: {e}", at.display()))?;
    }
    Ok(all.len())
}

/// What upstream Mermaid 13.0.0 made of the expected sources (`export/upstream.json`,
/// written by the oracle script from `export/sources.json`).
pub struct Oracle {
    pub sources: BTreeMap<String, String>,
    pub upstream: BTreeMap<String, Value>,
}

pub fn oracle(dir: &Path) -> Result<Oracle, String> {
    let read = |name: &str| {
        let at = dir.join("export").join(name);
        std::fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))
    };
    Ok(Oracle {
        sources: serde_json::from_str(&read("sources.json")?)
            .map_err(|e| format!("export/sources.json: {e}"))?,
        upstream: serde_json::from_str(&read("upstream.json")?)
            .map_err(|e| format!("export/upstream.json: {e}"))?,
    })
}

// ---------------------------------------------------------------------------
// Running and checking.

fn put(ctx: &Ctx, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let at = ctx.dir.join(name);
    std::fs::write(&at, bytes).map_err(|e| format!("cannot run: {}: {e}", at.display()))?;
    Ok(at)
}

fn succeeded(what: &str, ran: &Ran) -> Verdict {
    if ran.timed_out || ran.status != Some(0) {
        return Err(format!("{what}: {}", ran.describe()));
    }
    Ok(())
}

fn shown(text: &str) -> String {
    let short: String = text.chars().take(160).collect();
    format!("{short:?}")
}

/// The output is the expected source, byte for byte.
pub fn same_source(want: &str, got: &[u8]) -> Verdict {
    if got == want.as_bytes() {
        return Ok(());
    }
    let got = String::from_utf8_lossy(got);
    let (w, g): (Vec<&str>, Vec<&str>) = (
        want.split_inclusive('\n').collect(),
        got.split_inclusive('\n').collect(),
    );
    for i in 0..w.len().max(g.len()) {
        match (w.get(i), g.get(i)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => {
                return Err(format!(
                    "line {}: {} where the contract gives {}",
                    i + 1,
                    shown(b),
                    shown(a)
                ))
            }
            (Some(a), None) => {
                return Err(format!(
                    "line {}: missing; the contract gives {}",
                    i + 1,
                    shown(a)
                ))
            }
            (None, Some(b)) => return Err(format!("line {}: not expected: {}", i + 1, shown(b))),
            (None, None) => {}
        }
    }
    Err("the output is not the expected source".to_owned())
}

/// "It is UTF-8, its lines end with `\n`, the last one too, and no line has trailing
/// spaces", and "The first line is `flowchart TB`, always."
pub fn well_formed(bytes: &[u8]) -> Verdict {
    let text = std::str::from_utf8(bytes).map_err(|_| "the source is not UTF-8".to_owned())?;
    if !text.ends_with('\n') {
        return Err("the last line does not end with a line feed".to_owned());
    }
    if text.contains('\r') {
        return Err("a line ends with a carriage return".to_owned());
    }
    for (i, line) in text.lines().enumerate() {
        if i == 0 && line != stub::export::HEADER {
            return Err(format!("the first line is {}", shown(line)));
        }
        if line.ends_with(' ') || line.ends_with('\t') {
            return Err(format!("line {} has trailing spaces", i + 1));
        }
        if line.is_empty() {
            return Err(format!("line {} is empty", i + 1));
        }
    }
    Ok(())
}

/// Standard error is the `left out edge <id>` lines and nothing else.
fn stderr_is(ran: &Ran, left_out: &[String]) -> Verdict {
    let want: String = left_out
        .iter()
        .map(|id| format!("left out edge {id}\n"))
        .collect();
    let got = ran.stderr_text();
    if got == want {
        return Ok(());
    }
    if want.is_empty() {
        return Err(format!("standard error is not empty: {}", shown(&got)));
    }
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    for i in 0..w.len().max(g.len()) {
        if w.get(i) != g.get(i) {
            return Err(format!(
                "standard error, line {}: {} where the contract gives {}",
                i + 1,
                g.get(i).map_or("nothing".to_owned(), |l| shown(l)),
                w.get(i).map_or("nothing".to_owned(), |l| shown(l)),
            ));
        }
    }
    Err(format!(
        "standard error is {}, not {}",
        shown(&got),
        shown(&want)
    ))
}

fn structure_json(f: &Flowchart) -> Value {
    serde_json::to_value(Diagram::Flowchart(f.clone())).unwrap_or(Value::Null)
}

/// `diagrove mermaid --structure` on a source the export wrote.
fn read_back(ctx: &Ctx, source: &[u8], name: &str) -> Result<Ran, String> {
    let at = put(ctx, name, source)?;
    ctx.driver.mermaid(&at, true, None, LIMIT)
}

/// The cases of one page.
fn page_unit(page: Page, oracle: Arc<Result<Oracle, String>>) -> Unit {
    let held = page.held;
    let mut cases = vec![(page.area, page.name.clone())];
    cases.extend(
        PAGE_AREAS
            .iter()
            .filter(|a| held || !matches!(**a, "x-upstream" | "x-readback"))
            .map(|a| (*a, page.name.clone())),
    );
    Unit {
        cases,
        run: Box::new(move |ctx| {
            let fail_all = |e: String| vec![Err(e); PAGE_AREAS.len() + 1 - 2 * usize::from(!held)];
            let input = match put(ctx, "page.drawio", page.drawio.as_bytes()) {
                Ok(p) => p,
                Err(e) => return fail_all(e),
            };
            let out = ctx.dir.join("out.mmd");
            let _ = std::fs::remove_file(&out);
            let runs = (|| {
                Ok::<_, String>((
                    ctx.driver.to_mermaid(&input, None, None, LIMIT)?,
                    ctx.driver.to_mermaid(&input, None, None, LIMIT)?,
                    ctx.driver.to_mermaid(&input, None, Some(&out), LIMIT)?,
                ))
            })();
            let (first, second, third) = match runs {
                Ok(r) => r,
                Err(e) => return fail_all(e),
            };
            let ok = succeeded("to-mermaid", &first);
            let want = &page.expected;
            let exact = ok
                .clone()
                .and_then(|()| same_source(&want.source, &first.stdout));
            let stderr = ok.clone().and_then(|()| stderr_is(&first, &want.left_out));
            let read = ok.clone().and_then(|()| {
                if held {
                    read_back(ctx, &first.stdout, "written.mmd")
                } else {
                    Err("not read back".to_owned())
                }
            });
            let readback = read
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|r| m1::check(&structure_json(&want.structure), r))
                .map_err(|e| e.replace("where upstream has", "where the contract gives"));
            let upstream = (|| {
                if !held {
                    return Ok(());
                }
                let o = oracle
                    .as_ref()
                    .as_ref()
                    .map_err(|e| format!("cannot run: {e}"))?;
                let given = o.sources.get(&page.name).ok_or_else(|| {
                    format!(
                        "cannot run: export/sources.json has no {}; write it again",
                        page.name
                    )
                })?;
                if given != &want.source {
                    return Err(format!(
                        "cannot run: export/sources.json is not the source of {}; write it again",
                        page.name
                    ));
                }
                let theirs = o.upstream.get(&page.name).ok_or_else(|| {
                    format!(
                        "cannot run: export/upstream.json has no {}; run the oracle",
                        page.name
                    )
                })?;
                ok.clone()?;
                if first.stdout != want.source.as_bytes() {
                    return Err(
                        "the output is not the source upstream Mermaid was given (see the page's exact case)"
                            .to_owned(),
                    );
                }
                m1::check(theirs, read.as_ref().map_err(Clone::clone)?)
            })();
            let same = ok.clone().and_then(|()| {
                succeeded("the second run", &second)?;
                if second.stdout != first.stdout {
                    return Err("the second run printed another source".to_owned());
                }
                if second.stderr != first.stderr {
                    return Err("the second run wrote something else to standard error".to_owned());
                }
                Ok(())
            });
            let lines = ok.clone().and_then(|()| well_formed(&first.stdout));
            let output = ok.and_then(|()| {
                succeeded("to-mermaid -o", &third)?;
                // "With `-o`, standard output is empty."
                if !third.stdout.is_empty() {
                    return Err(format!(
                        "with -o standard output has {}",
                        shown(&third.stdout_text())
                    ));
                }
                let written =
                    std::fs::read(&out).map_err(|_| "to-mermaid -o wrote no file".to_owned())?;
                if written != first.stdout {
                    return Err(format!(
                        "-o wrote {} bytes that are not the {} bytes printed without it",
                        written.len(),
                        first.stdout.len()
                    ));
                }
                if third.stderr != first.stderr {
                    return Err("with -o standard error is not what it is without".to_owned());
                }
                Ok(())
            });
            if held {
                vec![exact, stderr, readback, upstream, same, lines, output]
            } else {
                vec![exact, stderr, same, lines, output]
            }
        }),
    }
}

fn one(
    area: &'static str,
    name: impl Into<String>,
    check: impl Fn(&Ctx) -> Verdict + Send + Sync + 'static,
) -> Unit {
    Unit {
        cases: vec![(area, name.into())],
        run: Box::new(move |ctx| vec![check(ctx)]),
    }
}

// ---------------------------------------------------------------------------
// The command.

/// "a message on standard error, exit status 1, nothing on standard output and no
/// file written".
fn failed(ran: &Ran) -> Verdict {
    if ran.timed_out || ran.status != Some(1) {
        return Err(format!("{}, not exit status 1", ran.describe()));
    }
    if !ran.stdout.is_empty() {
        return Err(format!("standard output has {}", shown(&ran.stdout_text())));
    }
    if ran.stderr_text().trim().is_empty() {
        return Err("no message on standard error".to_owned());
    }
    Ok(())
}

/// The command fails with and without `-o`; with it no file appears, and a file that
/// was there stays as it was.
fn fails(ctx: &Ctx, input: &Path, page: Option<&str>) -> Verdict {
    failed(&ctx.driver.to_mermaid(input, page, None, LIMIT)?)?;
    let out = ctx.dir.join("failed.mmd");
    let _ = std::fs::remove_file(&out);
    failed(&ctx.driver.to_mermaid(input, page, Some(&out), LIMIT)?)
        .map_err(|e| format!("with -o: {e}"))?;
    if out.exists() {
        return Err("a file was written".to_owned());
    }
    let kept = put(ctx, "kept.mmd", b"kept\n")?;
    failed(&ctx.driver.to_mermaid(input, page, Some(&kept), LIMIT)?)
        .map_err(|e| format!("with -o on a file that exists: {e}"))?;
    if std::fs::read(&kept).ok().as_deref() != Some(b"kept\n") {
        return Err("the file that was there was written over".to_owned());
    }
    Ok(())
}

fn exported(ctx: &Ctx, input: &Path, page: Option<&str>, want: &Exported) -> Verdict {
    let ran = ctx.driver.to_mermaid(input, page, None, LIMIT)?;
    succeeded("to-mermaid", &ran)?;
    same_source(&want.source, &ran.stdout)?;
    stderr_is(&ran, &want.left_out)
}

fn command() -> Vec<Unit> {
    let mut out = Vec::new();
    out.push(one("x-command", "no-such-file", |ctx| {
        fails(ctx, &ctx.dir.join("absent.drawio"), None)
    }));
    out.push(one("x-command", "a-directory", |ctx| {
        fails(ctx, &ctx.dir, None)
    }));
    for (name, bytes) in [
        ("not-xml", b"this is not a diagram\n".to_vec()),
        (
            "binary",
            vec![
                0x00, 0xff, 0xfe, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
            ],
        ),
        ("cut-off", {
            let whole = exportpages::three_pages();
            whole.as_bytes()[..whole.len() * 2 / 3].to_vec()
        }),
        (
            "an-open-tag",
            b"<mxfile><diagram id=\"a\" name=\"A\"><mxGraphModel><root>".to_vec(),
        ),
    ] {
        out.push(one("x-command", name, move |ctx| {
            let at = put(ctx, "bad.drawio", &bytes)?;
            fails(ctx, &at, None)
        }));
    }
    for page in ["1", "2", "3"] {
        out.push(one(
            "x-command",
            format!("page-{page}-of-three"),
            move |ctx| {
                let file = exportpages::three_pages();
                let at = put(ctx, "three.drawio", file.as_bytes())?;
                let want = contract(&file, page.parse().unwrap_or(1))?;
                exported(ctx, &at, Some(page), &want)
            },
        ));
    }
    out.push(one("x-command", "no-page-option-is-page-1", |ctx| {
        let file = exportpages::three_pages();
        let at = put(ctx, "three.drawio", file.as_bytes())?;
        exported(ctx, &at, None, &contract(&file, 1)?)
    }));
    out.push(one("x-command", "pages-are-not-mixed", |ctx| {
        // The three pages give three different sources.
        let file = exportpages::three_pages();
        let sources: Vec<String> = (1..=3)
            .map(|n| contract(&file, n).map(|e| e.source))
            .collect::<Result<_, _>>()?;
        if sources[0] == sources[1] || sources[1] == sources[2] || sources[0] == sources[2] {
            return Err("cannot run: the judge's three pages are not different".to_owned());
        }
        let at = put(ctx, "three.drawio", file.as_bytes())?;
        let ran = ctx.driver.to_mermaid(&at, Some("2"), None, LIMIT)?;
        succeeded("to-mermaid --page 2", &ran)?;
        if ran.stdout == sources[0].as_bytes() {
            return Err("--page 2 gives the first page".to_owned());
        }
        same_source(&sources[1], &ran.stdout)
    }));
    for page in ["4", "5", "100", "0"] {
        out.push(one(
            "x-command",
            format!("page-{page}-of-three"),
            move |ctx| {
                let at = put(ctx, "three.drawio", exportpages::three_pages().as_bytes())?;
                fails(ctx, &at, Some(page))
            },
        ));
    }
    out.push(one("x-command", "page-2-of-one", |ctx| {
        let at = put(ctx, "one.drawio", exportpages::left_out_page().as_bytes())?;
        fails(ctx, &at, Some("2"))
    }));
    out.push(one("x-command", "o-writes-over-a-file", |ctx| {
        let file = exportpages::three_pages();
        let at = put(ctx, "three.drawio", file.as_bytes())?;
        let target = put(ctx, "old.mmd", b"flowchart TB\n  old[\"a much longer line than the new source has, to be cut\"]\n  more[\"lines\"]\n  more --> old\n  old --> more\n")?;
        let ran = ctx.driver.to_mermaid(&at, None, Some(&target), LIMIT)?;
        succeeded("to-mermaid -o", &ran)?;
        let written = std::fs::read(&target).map_err(|_| "no file".to_owned())?;
        same_source(&contract(&file, 1)?.source, &written)
    }));
    out.push(one("x-command", "o-with-page", |ctx| {
        let file = exportpages::three_pages();
        let at = put(ctx, "three.drawio", file.as_bytes())?;
        let target = ctx.dir.join("third.mmd");
        let _ = std::fs::remove_file(&target);
        let ran = ctx
            .driver
            .to_mermaid(&at, Some("3"), Some(&target), LIMIT)?;
        succeeded("to-mermaid --page 3 -o", &ran)?;
        let written = std::fs::read(&target).map_err(|_| "no file".to_owned())?;
        same_source(&contract(&file, 3)?.source, &written)
    }));
    out.push(one("x-command", "left-out-edges-exit-0", |ctx| {
        let file = exportpages::left_out_page();
        let want = contract(&file, 1)?;
        if want.left_out.len() < 3 {
            return Err("cannot run: the judge's page leaves out too few edges".to_owned());
        }
        let at = put(ctx, "left.drawio", file.as_bytes())?;
        exported(ctx, &at, None, &want)?;
        let target = ctx.dir.join("left.mmd");
        let _ = std::fs::remove_file(&target);
        let ran = ctx.driver.to_mermaid(&at, None, Some(&target), LIMIT)?;
        succeeded("to-mermaid -o", &ran)?;
        stderr_is(&ran, &want.left_out)?;
        let written = std::fs::read(&target).map_err(|_| "-o wrote no file".to_owned())?;
        same_source(&want.source, &written)
    }));
    out.push(one("x-command", "a-model-without-mxfile", |ctx| {
        // A bare `<mxGraphModel>` is a `.drawio` file of one page (04).
        let file = exportpages::bare_model();
        let at = put(ctx, "bare.drawio", file.as_bytes())?;
        exported(ctx, &at, None, &contract(&file, 1)?)
    }));
    out
}

// ---------------------------------------------------------------------------
// The round trip.

/// "whose node shapes are among the ten above, whose links are normal or dotted and
/// whose subgraphs each hold a node or a subgraph". A source whose `linkStyle` gives
/// an edge `stroke-dasharray` is left out: the first round draws it with `dashed=1`,
/// so a normal link cannot come back with "the same line".
pub fn promised(f: &Flowchart) -> bool {
    if f.edges
        .iter()
        .any(|e| e.style.contains_key("stroke-dasharray"))
    {
        return false;
    }
    f.nodes.iter().all(|n| {
        matches!(
            n.shape,
            Shape::Diamond
                | Shape::DoubleCircle
                | Shape::Circle
                | Shape::Hexagon
                | Shape::Cylinder
                | Shape::Subroutine
                | Shape::LeanRight
                | Shape::Trapezoid
                | Shape::Round
                | Shape::Rect
        )
    }) && f
        .edges
        .iter()
        .all(|e| matches!(e.line, Line::Normal | Line::Dotted))
        && f.subgraphs
            .iter()
            .all(|s| !s.nodes.is_empty() || !s.subgraphs.is_empty())
        && !(f.nodes.is_empty() && f.subgraphs.is_empty())
}

const NO_TEXT: &str = "\u{0}";

type EdgeView = (String, String, Line, End, End, Option<String>);

/// A flowchart as the round trip compares it: by labels, never by IDs.
#[derive(Debug, PartialEq)]
struct View {
    /// (label, the titles of the subgraphs it is in from the outermost).
    nodes: Vec<(String, Vec<String>)>,
    groups: Vec<(String, Vec<String>)>,
    edges: Vec<EdgeView>,
    shapes: Vec<(String, Shape)>,
}

fn view(f: &Flowchart, canon: &dyn Fn(&str) -> String, ids_are_empty: bool) -> View {
    let label = |id: &str, text: &str| {
        let t = canon(text);
        if t.is_empty() || (ids_are_empty && t == id) {
            NO_TEXT.to_owned()
        } else {
            t
        }
    };
    let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
    let mut names: BTreeMap<&str, String> = BTreeMap::new();
    for s in &f.subgraphs {
        names.insert(&s.id, label(&s.id, &s.title));
        for n in &s.nodes {
            parent.insert(n, &s.id);
        }
        for g in &s.subgraphs {
            parent.insert(g, &s.id);
        }
    }
    for n in &f.nodes {
        names.entry(&n.id).or_insert_with(|| label(&n.id, &n.label));
    }
    let path = |id: &str| {
        let mut out = Vec::new();
        let mut at = id;
        let mut steps = 0;
        while let Some(p) = parent.get(at) {
            out.push(names.get(p).cloned().unwrap_or_default());
            at = p;
            steps += 1;
            if steps > f.subgraphs.len() {
                break;
            }
        }
        out.reverse();
        out
    };
    let name = |id: &str| names.get(id).cloned().unwrap_or_else(|| format!("?{id}"));
    // Whether `inner` is somewhere inside the subgraph `outer`.
    let inside = |inner: &str, outer: &str| {
        let mut at = inner;
        let mut steps = 0;
        while let Some(p) = parent.get(at) {
            if *p == outer {
                return true;
            }
            at = p;
            steps += 1;
            if steps > f.subgraphs.len() {
                break;
            }
        }
        false
    };
    let mut v = View {
        nodes: f.nodes.iter().map(|n| (name(&n.id), path(&n.id))).collect(),
        groups: f
            .subgraphs
            .iter()
            .map(|s| (name(&s.id), path(&s.id)))
            .collect(),
        edges: f
            .edges
            .iter()
            .map(|e| {
                // Not held: "the label of an edge between a subgraph and a node inside
                // it (the flowchart layout drops it; open)".
                let text = e
                    .label
                    .as_deref()
                    .map(canon)
                    .filter(|t| !t.is_empty())
                    .filter(|_| !inside(&e.from, &e.to) && !inside(&e.to, &e.from));
                // "an edge written the other way round counts as the same edge"
                if e.start != End::None && e.end == End::None {
                    (name(&e.to), name(&e.from), e.line, End::None, e.start, text)
                } else if e.start != e.end {
                    // Marks of two different kinds: "the start mark is not written".
                    (name(&e.from), name(&e.to), e.line, End::None, e.end, text)
                } else {
                    (name(&e.from), name(&e.to), e.line, e.start, e.end, text)
                }
            })
            .collect(),
        shapes: f.nodes.iter().map(|n| (name(&n.id), n.shape)).collect(),
    };
    let key = |e: &EdgeView| format!("{e:?}");
    v.nodes.sort();
    v.groups.sort();
    v.edges.sort_by_key(key);
    v.shapes.sort_by_key(|s| format!("{s:?}"));
    v
}

fn first_missing<T: PartialEq + std::fmt::Debug>(what: &str, want: &[T], got: &[T]) -> Verdict {
    if want.len() != got.len() {
        return Err(format!(
            "{} {what}, the source has {}",
            got.len(),
            want.len()
        ));
    }
    let mut rest: Vec<&T> = got.iter().collect();
    for w in want {
        match rest.iter().position(|g| *g == w) {
            Some(i) => {
                rest.swap_remove(i);
            }
            None => {
                return Err(format!(
                    "{what}: the source has {w:?}, the export has no such; it has {:?}",
                    rest.first()
                ))
            }
        }
    }
    Ok(())
}

/// The two verdicts of a round trip: the bullet's own, and the shapes.
fn compare(source: &Flowchart, exported: &Flowchart) -> (Verdict, Verdict) {
    let plain = |t: &str| stub::export::tidy(t, Faulty(None));
    let html = |t: &str| stub::export::text(t, "html=1", Faulty(None));
    let any_empty = source.nodes.iter().any(|n| html(&n.label).is_empty())
        || source.subgraphs.iter().any(|s| html(&s.title).is_empty());
    let got = view(exported, &plain, any_empty);
    let mut verdicts = Vec::new();
    for canon in [&plain as &dyn Fn(&str) -> String, &html] {
        let want = view(source, canon, false);
        let main = first_missing("nodes", &want.nodes, &got.nodes)
            .and_then(|()| first_missing("subgraphs", &want.groups, &got.groups))
            .and_then(|()| first_missing("edges", &want.edges, &got.edges));
        let shapes = first_missing("node shapes", &want.shapes, &got.shapes);
        if main.is_ok() && shapes.is_ok() {
            return (main, shapes);
        }
        verdicts.push((main, shapes));
    }
    // Neither reading of the labels holds: the one that gets further is reported.
    if verdicts[1].0.is_ok() {
        verdicts.swap(0, 1);
    }
    verdicts.swap_remove(0)
}

/// The exported source as a structure, read by the judge's own flowchart parser.
fn parsed(source: &[u8]) -> Result<Flowchart, String> {
    well_formed(source)?;
    let text = std::str::from_utf8(source).map_err(|_| "the source is not UTF-8".to_owned())?;
    match stub::structure(text, Faulty(None)) {
        Ok(Diagram::Flowchart(f)) => Ok(f),
        Ok(_) => Err("the exported source is not a flowchart".to_owned()),
        Err(e) => Err(format!(
            "the exported source is refused at line {}: {}",
            e.line, e.message
        )),
    }
}

/// After a detach the block itself is an ordinary shape around the diagram: one
/// group, titled with its own ID, that holds the whole top level. This takes it off.
fn unwrapped(mut f: Flowchart) -> Result<Flowchart, String> {
    let inside: Vec<&String> = f.subgraphs.iter().flat_map(|s| &s.subgraphs).collect();
    let tops: Vec<usize> = (0..f.subgraphs.len())
        .filter(|&i| !inside.contains(&&f.subgraphs[i].id))
        .collect();
    let [top] = tops[..] else {
        return Err(format!(
            "{} groups at the top level, not the one the detached block is",
            tops.len()
        ));
    };
    let held: usize = f.subgraphs.iter().map(|s| s.nodes.len()).sum();
    if held != f.nodes.len() {
        return Err("a node is outside the group the detached block is".to_owned());
    }
    let block = f.subgraphs.remove(top);
    if block.title != block.id {
        return Err(format!(
            "the detached block has the title {:?}, not its own ID {}",
            block.title, block.id
        ));
    }
    if f.edges
        .iter()
        .any(|e| e.from == block.id || e.to == block.id)
    {
        return Err("an edge ends at the detached block".to_owned());
    }
    Ok(f)
}

fn round_trip(name: String, text: String, structure: Flowchart) -> Unit {
    Unit {
        cases: vec![
            ("x-roundtrip", name.clone()),
            ("x-roundtrip-shapes", name.clone()),
            ("x-roundtrip-detached", name),
        ],
        run: Box::new(move |ctx| {
            let source = match put(ctx, "source.mmd", text.as_bytes()) {
                Ok(p) => p,
                Err(e) => return vec![Err(e.clone()), Err(e.clone()), Err(e)],
            };
            let export = |file: &Path, what: &str| -> Result<Flowchart, String> {
                let ran = ctx.driver.to_mermaid(file, None, None, LIMIT)?;
                succeeded(what, &ran)?;
                if !ran.stderr.is_empty() {
                    return Err(format!(
                        "{what}: standard error has {}",
                        shown(&ran.stderr_text())
                    ));
                }
                parsed(&ran.stdout)
            };
            let direct = (|| {
                let drawn = ctx.dir.join("drawn.drawio");
                let _ = std::fs::remove_file(&drawn);
                let ran = ctx.driver.mermaid(&source, false, Some(&drawn), LIMIT)?;
                succeeded("mermaid -o", &ran)?;
                export(&drawn, "to-mermaid")
            })();
            let (main, shapes) = match &direct {
                Ok(f) => compare(&structure, f),
                Err(e) => (Err(e.clone()), Err(e.clone())),
            };
            let detached = (|| {
                let block = ctx.dir.join("block.drawio");
                let _ = std::fs::remove_file(&block);
                let ran = ctx.driver.mermaid_block(&source, &block, LIMIT)?;
                succeeded("mermaid --block -o", &ran)?;
                let bytes = std::fs::read(&block)
                    .map_err(|_| "mermaid --block wrote no file".to_owned())?;
                let page = cells::read(&bytes).map_err(|e| format!("mermaid --block: {e}"))?;
                let ops = serde_json::json!([{"Detach": {"page": page.key, "id": "block"}}]);
                let ops_at = put(ctx, "detach.json", ops.to_string().as_bytes())?;
                let out = ctx.dir.join("detached.drawio");
                let _ = std::fs::remove_file(&out);
                let ran = ctx.driver.apply(&block, &ops_at, &out, LIMIT)?;
                succeeded("apply (Detach)", &ran)?;
                let f = unwrapped(export(&out, "to-mermaid after the detach")?)?;
                let (main, _) = compare(&structure, &f);
                main
            })();
            vec![main, shapes, detached]
        }),
    }
}

// ---------------------------------------------------------------------------
// Robustness.

/// A malformed or huge file is answered: exit status 0 with a well-formed source, or
/// 1 with a message and nothing on standard output. Never a crash, never no answer.
fn survives(ctx: &Ctx, bytes: &[u8], limit: Duration, read: bool) -> Verdict {
    let at = put(ctx, "odd.drawio", bytes)?;
    for page in [None, Some("2")] {
        let ran = ctx.driver.to_mermaid(&at, page, None, limit)?;
        let said = ran.stderr_text();
        if ran.timed_out {
            return Err(ran.ending());
        }
        if said.contains("panicked") {
            return Err(format!("a panic: {}", ran.describe()));
        }
        match ran.status {
            Some(0) => {
                well_formed(&ran.stdout)?;
                if let Some(line) = said.lines().find(|l| !l.starts_with("left out edge ")) {
                    return Err(format!("standard error has {}", shown(line)));
                }
                if read && ran.stdout.len() < 300_000 {
                    let back = read_back(ctx, &ran.stdout, "odd.mmd")?;
                    if back.timed_out || back.status != Some(0) {
                        return Err(format!(
                            "mermaid --structure does not accept the exported source: {}",
                            back.describe()
                        ));
                    }
                }
            }
            Some(1) => {
                if !ran.stdout.is_empty() {
                    return Err("exit status 1 with something on standard output".to_owned());
                }
                if said.trim().is_empty() {
                    return Err("exit status 1 without a message".to_owned());
                }
            }
            _ => return Err(ran.describe()),
        }
    }
    Ok(())
}

fn robust() -> Vec<Unit> {
    exportpages::odd_files()
        .into_iter()
        .map(|odd| {
            let area = if odd.huge { "x-huge" } else { "x-robust" };
            let limit = if odd.huge { HUGE_LIMIT } else { LIMIT };
            one(area, odd.name, move |ctx| {
                survives(ctx, &(odd.make)(), limit, !odd.huge)
            })
        })
        .collect()
}

pub fn units(corpus: &Corpus) -> Vec<Unit> {
    let mut out = Vec::new();
    let oracle = Arc::new(oracle(&corpus.dir));
    match pages(&corpus.dir) {
        Ok(all) => {
            for p in all {
                out.push(page_unit(p, oracle.clone()));
            }
        }
        Err(e) => out.push(one("x-classify", "the-pages", move |_| {
            Err(format!("cannot run: {e}"))
        })),
    }
    out.extend(command());
    for a in &corpus.accepted {
        if a.kind != Kind::Flowchart {
            continue;
        }
        if let Diagram::Flowchart(f) = &a.structure {
            if promised(f) {
                out.push(round_trip(a.name.clone(), a.text.clone(), f.clone()));
            }
        }
    }
    out.extend(robust());
    out
}
