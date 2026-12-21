//! `diagrove gate`: the crash and hang gate. Renders every page of every `.drawio`
//! file in a directory, each page in its own child process with a time limit, and
//! reports panics, crashes, errors and timeouts. It does not compare images: a page
//! that renders wrongly but finishes is not this gate's business.
//!
//! A child process per page is what makes the report trustworthy: a panic, a stack
//! overflow, an abort or an endless loop in one page cannot take the run down or hide
//! the pages after it.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use diagrove_render::PngOptions;
use diagrove_text::Fonts;

/// Exit codes of the worker. A panic exits with Rust's own 101.
const EXIT_RENDER_ERROR: u8 = 3;
const EXIT_IMPORT_ERROR: u8 = 4;
const EXIT_PANIC: i32 = 101;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    Ok,
    /// The file could not be imported at all (reported once, as page 0).
    ImportError,
    /// The renderer returned an error for the page.
    Error,
    Panic,
    /// The process died without a panic: a signal, an abort, a stack overflow.
    Crash,
    Timeout,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::ImportError => "import-error",
            Outcome::Error => "error",
            Outcome::Panic => "panic",
            Outcome::Crash => "crash",
            Outcome::Timeout => "timeout",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PageOutcome {
    /// Path below the scanned directory.
    pub file: String,
    /// Page number from 1; 0 when the file failed before any page was known.
    pub page: usize,
    pub outcome: Outcome,
    pub seconds: f64,
    pub detail: String,
}

/// The worker: imports `file`, prints `pages N`, then renders page `page` to PNG and
/// SVG and discards the output.
pub fn worker(file: &Path, page: usize) -> ExitCode {
    let import = match std::fs::read(file)
        .map_err(|e| e.to_string())
        .and_then(|b| diagrove_compat_drawio::import(&b).map_err(|e| e.to_string()))
    {
        Ok(import) => import,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(EXIT_IMPORT_ERROR);
        }
    };
    println!("pages {}", import.document.pages.len());
    inject_fault(file);
    let Some(p) = page
        .checked_sub(1)
        .and_then(|i| import.document.pages.get(i))
    else {
        return ExitCode::SUCCESS;
    };
    let scene = diagrove_scene::build(p, &Fonts::bundled());
    let _ = diagrove_render::to_svg(&scene);
    match diagrove_render::to_png(&scene, PngOptions::default()) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(EXIT_RENDER_ERROR)
        }
    }
}

/// Test hook: `DIAGROVE_GATE_FAULT=panic:<text>`, `hang:<text>` or `abort:<text>` makes
/// the worker fail in that way for files whose path contains the text, so the gate's
/// own detection can be tested without a renderer bug to hand.
fn inject_fault(file: &Path) {
    let Ok(spec) = std::env::var("DIAGROVE_GATE_FAULT") else {
        return;
    };
    let Some((kind, text)) = spec.split_once(':') else {
        return;
    };
    if !file.to_string_lossy().contains(text) {
        return;
    }
    match kind {
        "panic" => panic!("injected fault for the gate's own tests"),
        "abort" => std::process::abort(),
        "hang" => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        _ => {}
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// One line that says what went wrong: for a panic the `panicked at` line and the
/// message after it, otherwise the last line of standard error.
fn summarise(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    let text = match lines.iter().position(|l| l.contains("panicked at")) {
        Some(i) => lines[i..]
            .iter()
            .take(2)
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
        None => lines.last().copied().unwrap_or_default().to_owned(),
    };
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    text.chars().take(300).collect()
}

/// Runs the worker for one page. Returns the outcome and the page count the worker
/// reported, if it got that far.
fn run_page(
    exe: &Path,
    root: &Path,
    file: &Path,
    page: usize,
    limit: Duration,
) -> (PageOutcome, Option<usize>) {
    let name = file
        .strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned();
    let start = Instant::now();
    let make = |outcome, detail: String, start: Instant| PageOutcome {
        file: name.clone(),
        page,
        outcome,
        seconds: start.elapsed().as_secs_f64(),
        detail,
    };
    let mut child = match Command::new(exe)
        .arg("gate-worker")
        .arg(file)
        .arg(page.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            return (
                make(Outcome::Crash, format!("cannot start worker: {e}"), start),
                None,
            )
        }
    };
    let stdout = child.stdout.take().map(drain);
    let stderr = child.stderr.take().map(drain);
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() >= limit => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let stdout = stdout.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    let pages = stdout
        .lines()
        .find_map(|l| l.strip_prefix("pages "))
        .and_then(|n| n.trim().parse().ok());
    let (outcome, detail) = if timed_out {
        (
            Outcome::Timeout,
            format!("no result after {:.0} s", limit.as_secs_f64()),
        )
    } else {
        match status.and_then(|s| s.code()) {
            Some(0) => (Outcome::Ok, String::new()),
            Some(c) if c == i32::from(EXIT_IMPORT_ERROR) => {
                (Outcome::ImportError, summarise(&stderr))
            }
            Some(c) if c == i32::from(EXIT_RENDER_ERROR) => (Outcome::Error, summarise(&stderr)),
            Some(EXIT_PANIC) => (Outcome::Panic, summarise(&stderr)),
            Some(c) => (
                Outcome::Crash,
                format!("exit code {c}: {}", summarise(&stderr)),
            ),
            None => (
                Outcome::Crash,
                format!("killed by a signal: {}", summarise(&stderr)),
            ),
        }
    };
    (make(outcome, detail, start), pages)
}

fn run_file(exe: &Path, root: &Path, file: &Path, limit: Duration) -> Vec<PageOutcome> {
    let (mut first, pages) = run_page(exe, root, file, 1, limit);
    let Some(pages) = pages else {
        // Not even the import finished: one row for the whole file.
        first.page = 0;
        return vec![first];
    };
    if pages == 0 {
        first.page = 0;
        first.detail = "the file contains no pages".to_owned();
        first.outcome = Outcome::ImportError;
        return vec![first];
    }
    let mut out = vec![first];
    for page in 2..=pages {
        out.push(run_page(exe, root, file, page, limit).0);
    }
    out
}

/// Renders every page of every `.drawio` file below `dir`, `jobs` pages at a time.
/// Rows come back ordered by file and page.
pub fn run(dir: &Path, limit: Duration, jobs: usize) -> Result<Vec<PageOutcome>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find own executable: {e}"))?;
    let files = crate::census::drawio_files(dir)?;
    let queue: Arc<Mutex<VecDeque<PathBuf>>> = Arc::new(Mutex::new(files.into()));
    let results: Arc<Mutex<Vec<PageOutcome>>> = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..jobs.max(1))
        .map(|_| {
            let (queue, results) = (Arc::clone(&queue), Arc::clone(&results));
            let (exe, root) = (exe.clone(), dir.to_path_buf());
            std::thread::spawn(move || loop {
                let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some(file) = next else { break };
                let rows = run_file(&exe, &root, &file, limit);
                if let Ok(mut all) = results.lock() {
                    all.extend(rows);
                }
            })
        })
        .collect();
    for w in workers {
        w.join().map_err(|_| "a gate thread panicked".to_owned())?;
    }
    let mut rows = results.lock().map_err(|e| e.to_string())?.clone();
    rows.sort_by(|a, b| a.file.cmp(&b.file).then(a.page.cmp(&b.page)));
    Ok(rows)
}

/// Every row as tab-separated text: `outcome`, `file`, `page`, `seconds`, `detail`.
pub fn to_tsv(rows: &[PageOutcome]) -> String {
    let mut out = String::from("outcome\tfile\tpage\tseconds\tdetail\n");
    for r in rows {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{:.3}\t{}",
            r.outcome.label(),
            r.file,
            r.page,
            r.seconds,
            r.detail.replace('\t', " ")
        );
    }
    out
}

pub fn count(rows: &[PageOutcome], outcome: Outcome) -> usize {
    rows.iter().filter(|r| r.outcome == outcome).count()
}
