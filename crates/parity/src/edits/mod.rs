//! The edited-document round-trip judge (docs/specs/12-evals.md, E6).
//!
//! A case is a source `.drawio` file, a script of operations and the file real
//! draw.io produces for the same edit ([`expect`]). An editor is run on source
//! and script, and its output is checked, each check reported on its own:
//!
//! - **edit**: the places the edit changes equal the expected file's;
//! - **outside**: nothing else differs from the source;
//! - **drawio**: real draw.io renders the output to the pixels it renders the
//!   expected file to;
//! - **rejected**: for a script that must be refused, nothing was written.
//!
//! The editor is a parameter: a command line, or a function for the seeded
//! faulty editors ([`seeded`]). The harness never looks inside it.

pub mod expect;
pub mod judge;
pub mod seeded;
pub mod write;

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::report::{escape_html, json_string};
use crate::roundtrip::xml::{self, Class};
use crate::roundtrip::{drawio_check, Check, PageMismatch, ReferenceRender, Tally};
pub use judge::{Footprint, Material, Placed, Verdict};

/// One judging case, as `manifest.tsv` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    /// `NAME.drawio`.
    pub source: PathBuf,
    /// `NAME.ops.json`.
    pub ops: PathBuf,
    /// `NAME.expected.drawio`; absent for a script that must be rejected.
    pub expected: Option<PathBuf>,
    /// The script leaves ids of created pages or cells to the editor.
    pub generated_ids: bool,
    /// Where the expectation comes from.
    pub oracle: String,
    pub what: String,
}

impl Case {
    pub fn rejected(&self) -> bool {
        self.expected.is_none()
    }
}

/// The cases of a directory, from its `manifest.tsv` (header `case`, `expect`,
/// `ids`, `oracle`, `what`; `expect` is `result` or `rejected`, `ids` is
/// `given`, `generated` or `-`).
pub fn find(dir: &Path) -> Result<Vec<Case>, String> {
    let manifest = dir.join("manifest.tsv");
    let text = fs::read_to_string(&manifest)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let mut cases = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        let [name, expect, ids, oracle, what] = columns[..] else {
            return Err(format!(
                "{}:{}: expected 5 columns, found {}",
                manifest.display(),
                n + 1,
                columns.len()
            ));
        };
        let expected = match expect {
            "result" => Some(dir.join(format!("{name}.expected.drawio"))),
            "rejected" => None,
            other => {
                return Err(format!(
                    "{}:{}: expect is {other:?}, not result or rejected",
                    manifest.display(),
                    n + 1
                ))
            }
        };
        cases.push(Case {
            name: name.to_owned(),
            source: dir.join(format!("{name}.drawio")),
            ops: dir.join(format!("{name}.ops.json")),
            expected,
            generated_ids: ids == "generated",
            oracle: oracle.to_owned(),
            what: what.to_owned(),
        });
    }
    Ok(cases)
}

/// Something that applies an operation script to a file.
pub trait Editor {
    /// How the editor is named in reports.
    fn describe(&self) -> String;
    /// Runs the editor. `Err` is a refusal or a failure; whether a file was
    /// written is read from `output` afterwards.
    fn edit(&self, case: &Case, output: &Path) -> Result<(), String>;
}

/// An editor run as a command. `{in}`, `{ops}` and `{out}` in the template
/// stand for the three paths; a template naming none of them gets
/// `{in} --ops {ops} -o {out}` appended, which is the form of `diagrove apply`.
pub struct CommandEditor {
    template: Vec<String>,
    timeout: Duration,
    shown: String,
}

impl CommandEditor {
    pub fn parse(command: &str, timeout: Duration) -> Result<Self, String> {
        let template: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
        if template.is_empty() {
            return Err("the editor command is empty".to_owned());
        }
        Ok(Self::from_args(template, timeout))
    }

    /// The same, from arguments that are already separate (paths with spaces).
    pub fn from_args(mut template: Vec<String>, timeout: Duration) -> Self {
        let names = |a: &String| a.contains("{in}") || a.contains("{ops}") || a.contains("{out}");
        if !template.iter().any(names) {
            template.extend(["{in}", "--ops", "{ops}", "-o", "{out}"].map(str::to_owned));
        }
        Self {
            shown: template.join(" "),
            template,
            timeout,
        }
    }
}

impl Editor for CommandEditor {
    fn describe(&self) -> String {
        self.shown.clone()
    }

    fn edit(&self, case: &Case, output: &Path) -> Result<(), String> {
        let fill = |arg: &String| {
            arg.replace("{in}", &case.source.to_string_lossy())
                .replace("{ops}", &case.ops.to_string_lossy())
                .replace("{out}", &output.to_string_lossy())
        };
        let log = output.with_extension("stderr.txt");
        let stderr =
            fs::File::create(&log).map_err(|e| format!("cannot write {}: {e}", log.display()))?;
        let mut child = Command::new(fill(&self.template[0]))
            .args(self.template[1..].iter().map(fill))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .map_err(|e| format!("cannot start the editor: {e}"))?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() > self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&log);
                    return Err(format!(
                        "the editor did not finish within {:.0} s",
                        self.timeout.as_secs_f64()
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) => return Err(format!("cannot wait for the editor: {e}")),
            }
        };
        let said = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(&log);
        if status.success() {
            return Ok(());
        }
        let last = said
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        Err(format!("the editor failed ({status}): {last}"))
    }
}

/// An editor that is a function from a case to the bytes it writes, or to
/// nothing.
pub struct FnEditor<F> {
    pub name: String,
    pub function: F,
}

impl<F: Fn(&Case) -> Result<Option<Vec<u8>>, String>> Editor for FnEditor<F> {
    fn describe(&self) -> String {
        self.name.clone()
    }

    fn edit(&self, case: &Case, output: &Path) -> Result<(), String> {
        match (self.function)(case)? {
            Some(bytes) => fs::write(output, bytes)
                .map_err(|e| format!("cannot write {}: {e}", output.display())),
            None => Err("refused".to_owned()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseResult {
    pub name: String,
    pub what: String,
    pub oracle: String,
    pub rejects: bool,
    /// What the editor said when it failed or refused; empty otherwise.
    pub said: String,
    pub edit: Check,
    pub outside: Check,
    pub drawio: Check,
    pub rejected: Check,
    pub differences: Vec<Placed>,
    pub footprint: usize,
    pub respelled_numbers: usize,
    pub respelled_edits: usize,
    pub mismatches: Vec<PageMismatch>,
}

impl CaseResult {
    pub fn checks(&self) -> [(&'static str, &Check); 4] {
        [
            ("edit", &self.edit),
            ("outside", &self.outside),
            ("drawio", &self.drawio),
            ("rejected", &self.rejected),
        ]
    }

    /// No check failed. Checks that did not run do not count against the case.
    pub fn clean(&self) -> bool {
        self.checks().iter().all(|(_, c)| !c.failed())
    }

    pub fn count(&self, inside: bool, class: Class) -> usize {
        self.differences
            .iter()
            .filter(|p| p.inside == inside && p.difference.class == class)
            .count()
    }
}

/// The checks in report order, with what each asserts.
pub const CHECKS: [(&str, &str); 4] = [
    ("edit", "the edited places equal draw.io's result"),
    (
        "outside",
        "nothing outside the edit differs from the source",
    ),
    (
        "drawio",
        "real draw.io renders the output and the expected file to the same pixels",
    ),
    ("rejected", "a script that must be refused wrote nothing"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub editor: String,
    pub cases: Vec<CaseResult>,
}

impl Run {
    pub fn tally(&self, check: &str) -> Tally {
        let mut tally = Tally::default();
        for case in &self.cases {
            let found = case.checks().into_iter().find(|(name, _)| *name == check);
            match found.map(|(_, c)| c) {
                Some(Check::Pass) => tally.pass += 1,
                Some(Check::Fail(_)) => tally.fail += 1,
                Some(Check::NotRun(_)) | None => tally.not_run += 1,
            }
        }
        tally
    }

    pub fn clean(&self) -> usize {
        self.cases.iter().filter(|c| c.clean()).count()
    }

    pub fn differences(&self, inside: bool, class: Class) -> usize {
        self.cases.iter().map(|c| c.count(inside, class)).sum()
    }
}

pub struct Options<'a> {
    pub editor: &'a dyn Editor,
    /// draw.io; without it the `drawio` check does not run.
    pub reference: Option<ReferenceRender<'a>>,
}

fn reason(check: &Check) -> &str {
    match check {
        Check::Pass => "",
        Check::Fail(r) | Check::NotRun(r) => r,
    }
}

/// Runs the editor over `cases` and checks each result. Outputs are written
/// to `out/edited/NAME.drawio`.
pub fn run(cases: &[Case], out: &Path, options: &Options<'_>) -> io::Result<Run> {
    let edited = out.join("edited");
    for dir in [&edited, &out.join("images")] {
        let _ = fs::remove_dir_all(dir);
    }
    fs::create_dir_all(&edited)?;
    let not = |why: &str| Check::NotRun(why.to_owned());
    let mut results = Vec::new();
    let mut rendered = Vec::new();
    for case in cases {
        let output = edited.join(format!("{}.drawio", case.name));
        let outcome = options.editor.edit(case, &output);
        let wrote = output.is_file();
        let mut result = CaseResult {
            name: case.name.clone(),
            what: case.what.clone(),
            oracle: case.oracle.clone(),
            rejects: case.rejected(),
            said: outcome.as_ref().err().cloned().unwrap_or_default(),
            edit: not("the script must be rejected"),
            outside: not("the script must be rejected"),
            drawio: not("the script must be rejected"),
            rejected: not("the script must be applied"),
            differences: Vec::new(),
            footprint: 0,
            respelled_numbers: 0,
            respelled_edits: 0,
            mismatches: Vec::new(),
        };
        let Some(expected) = &case.expected else {
            result.rejected = if wrote {
                Check::Fail(match &outcome {
                    Ok(()) => "the editor applied a script that must be refused".to_owned(),
                    Err(e) => format!("the editor wrote a file although it reported: {e}"),
                })
            } else {
                Check::Pass
            };
            // A file from a refused script would be rendered with the rest.
            let _ = fs::remove_file(&output);
            results.push(result);
            continue;
        };
        if !wrote {
            let why = match outcome {
                Err(e) => format!("no output: {e}"),
                Ok(()) => "no output: the editor succeeded but wrote no file".to_owned(),
            };
            result.edit = Check::Fail(why.clone());
            result.outside = Check::Fail(why.clone());
            result.drawio = if options.reference.is_some() {
                Check::Fail(why)
            } else {
                not("the draw.io render was not asked for")
            };
            results.push(result);
            continue;
        }
        let material = fs::read(&case.source)
            .and_then(|s| fs::read(expected).map(|x| (s, x)))
            .map_err(|e| e.to_string())
            .and_then(|(s, x)| Material::new(&s, &x));
        match material {
            Ok(material) => {
                let verdict = judge::judge(&material, &fs::read(&output)?, case.generated_ids);
                result.edit = verdict.edit;
                result.outside = verdict.outside;
                result.differences = verdict.differences;
                result.footprint = verdict.footprint;
                result.respelled_numbers = verdict.respelled_numbers;
                result.respelled_edits = verdict.respelled_edits;
                let pages = material.expected.pages();
                rendered.push((results.len(), expected.clone(), output.clone(), pages));
            }
            Err(e) => {
                result.edit = Check::NotRun(e.clone());
                result.outside = Check::NotRun(e);
            }
        }
        result.drawio = not("the draw.io render was not asked for");
        results.push(result);
    }

    if let Some(reference) = options.reference {
        let said = reference(&edited);
        for (at, expected, output, pages) in rendered {
            let stem = results[at].name.clone();
            let (check, mismatches) = drawio_check(&expected, &output, pages, out, &stem);
            results[at].drawio = match (&said, check) {
                (Err(e), Check::Fail(reason)) => {
                    Check::Fail(format!("{reason} (the reference renderer reported: {e})"))
                }
                (_, Check::NotRun(_)) => not("draw.io renders no page of the expected file"),
                (_, check) => check,
            };
            results[at].mismatches = mismatches;
        }
    }
    Ok(Run {
        editor: options.editor.describe(),
        cases: results,
    })
}

/// The per-case table as text.
pub fn to_table(run: &Run) -> String {
    let width = run
        .cases
        .iter()
        .map(|c| c.name.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut out = format!(
        "{:width$}  edit  outside  drawio  rejected  detail\n",
        "case"
    );
    for c in &run.cases {
        let detail = c
            .checks()
            .into_iter()
            .find(|(_, check)| check.failed())
            .map_or("", |(_, check)| reason(check));
        let _ = writeln!(
            out,
            "{:width$}  {:4}  {:7}  {:6}  {:8}  {}",
            c.name,
            c.edit.label(),
            c.outside.label(),
            c.drawio.label(),
            c.rejected.label(),
            detail
        );
    }
    out
}

fn show(tally: &Tally) -> String {
    if tally.measured() == 0 {
        "not run".to_owned()
    } else {
        format!("{} / {}", tally.pass, tally.measured())
    }
}

/// One line per check, then the overall line.
pub fn to_summary(run: &Run) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "editor: {}", run.editor);
    let rejects = run.cases.iter().filter(|c| c.rejects).count();
    let _ = writeln!(
        out,
        "cases: {} ({} to apply, {} to reject)",
        run.cases.len(),
        run.cases.len() - rejects,
        rejects
    );
    for (check, what) in CHECKS {
        let _ = writeln!(out, "{check:8} {:>9}  {what}", show(&run.tally(check)));
    }
    let _ = writeln!(
        out,
        "differences inside the edit: {} core, {} passthrough; outside it: {} core, {} passthrough",
        run.differences(true, Class::Core),
        run.differences(true, Class::Passthrough),
        run.differences(false, Class::Core),
        run.differences(false, Class::Passthrough),
    );
    let _ = writeln!(
        out,
        "{} of {} cases pass every check that ran",
        run.clean(),
        run.cases.len()
    );
    out
}

fn json_check(check: &Check) -> String {
    match check {
        Check::Pass => "{\"result\": \"pass\"}".to_owned(),
        Check::Fail(r) => format!("{{\"result\": \"fail\", \"reason\": {}}}", json_string(r)),
        Check::NotRun(r) => format!(
            "{{\"result\": \"not run\", \"reason\": {}}}",
            json_string(r)
        ),
    }
}

const DIFFERENCES_SHOWN: usize = 25;

pub fn to_json(run: &Run) -> String {
    let mut out = String::from("{\n");
    let _ = writeln!(out, "  \"editor\": {},", json_string(&run.editor));
    let _ = writeln!(out, "  \"cases\": {},", run.cases.len());
    let _ = writeln!(out, "  \"clean\": {},", run.clean());
    out.push_str("  \"checks\": {\n");
    for (i, (check, _)) in CHECKS.iter().enumerate() {
        let t = run.tally(check);
        let _ = writeln!(
            out,
            "    {}: {{\"pass\": {}, \"fail\": {}, \"not_run\": {}}}{}",
            json_string(check),
            t.pass,
            t.fail,
            t.not_run,
            if i + 1 < CHECKS.len() { "," } else { "" }
        );
    }
    out.push_str("  },\n");
    let _ = writeln!(
        out,
        "  \"differences\": {{\"edit_core\": {}, \"edit_passthrough\": {}, \"outside_core\": {}, \"outside_passthrough\": {}}},",
        run.differences(true, Class::Core),
        run.differences(true, Class::Passthrough),
        run.differences(false, Class::Core),
        run.differences(false, Class::Passthrough)
    );
    out.push_str("  \"results\": [\n");
    for (i, c) in run.cases.iter().enumerate() {
        let _ = write!(
            out,
            "    {{\"case\": {}, \"expect\": {}, \"oracle\": {}, \"what\": {}, \"editor_said\": {}, \"edit\": {}, \"outside\": {}, \"drawio\": {}, \"rejected\": {}, \"footprint\": {}, \"respelled_numbers\": {}, \"respelled_edits\": {}, \"differences\": [",
            json_string(&c.name),
            json_string(if c.rejects { "rejected" } else { "result" }),
            json_string(&c.oracle),
            json_string(&c.what),
            json_string(&c.said),
            json_check(&c.edit),
            json_check(&c.outside),
            json_check(&c.drawio),
            json_check(&c.rejected),
            c.footprint,
            c.respelled_numbers,
            c.respelled_edits,
        );
        for (j, p) in c.differences.iter().take(DIFFERENCES_SHOWN).enumerate() {
            let d = &p.difference;
            let _ = write!(
                out,
                "{}{{\"where\": {}, \"class\": {}, \"kind\": {}, \"path\": {}, \"detail\": {}}}",
                if j > 0 { ", " } else { "" },
                json_string(if p.inside { "edit" } else { "outside" }),
                json_string(d.class.label()),
                json_string(d.kind.label()),
                json_string(&d.path),
                json_string(&d.detail)
            );
        }
        let _ = writeln!(out, "]}}{}", if i + 1 < run.cases.len() { "," } else { "" });
    }
    out.push_str("  ]\n}\n");
    out
}

const STYLE: &str = "body{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#222}\n\
h1{font-size:20px}h2{font-size:16px;margin-top:28px}\n\
table{border-collapse:collapse;font-size:13px;margin:8px 0 16px}\n\
th,td{border:1px solid #ddd;padding:3px 8px;text-align:left;vertical-align:top}\n\
td.n{text-align:right}\n\
.pass{color:#1a7f37}.fail{color:#b42318;font-weight:600}.skip{color:#8a6100}\n\
.case{border-top:1px solid #ddd;padding:12px 0}\n\
.case h3{font-size:15px;margin:0 0 6px}\n\
.imgs{display:flex;gap:16px;flex-wrap:wrap;align-items:flex-start}\n\
figure{margin:0}figcaption{font-size:12px;color:#666}\n\
img{border:1px solid #ccc;background:#fff;max-width:100%}\n\
code{font-size:12px}\n\
ul{margin:4px 0 8px 18px;padding:0;font-size:13px}\n\
.note{color:#666;font-size:13px}\n";

fn cell(check: &Check) -> String {
    let (class, text) = match check {
        Check::Pass => ("pass", "pass"),
        Check::Fail(_) => ("fail", "fail"),
        Check::NotRun(_) => ("skip", "not run"),
    };
    format!(
        "<td class=\"{class}\" title=\"{}\">{text}</td>",
        escape_html(reason(check))
    )
}

/// The report page: summary, failing cases with their differences and images,
/// then every case.
pub fn to_html(run: &Run) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Diagrove edited-document report</title>\n<style>\n",
    );
    out.push_str(STYLE);
    let _ = writeln!(
        out,
        "</style></head><body>\n<h1>Diagrove edited-document report</h1>\n<p>{} of {} cases pass every check that ran. Editor: <code>{}</code>. Definitions: docs/specs/12-evals.md, E6.</p>",
        run.clean(),
        run.cases.len(),
        escape_html(&run.editor)
    );
    out.push_str("<table><tr><th>Check</th><th>What it asserts</th><th class=\"n\">Pass</th><th class=\"n\">Fail</th><th class=\"n\">Not run</th></tr>\n");
    for (check, what) in CHECKS {
        let t = run.tally(check);
        let _ = writeln!(
            out,
            "<tr><td>{check}</td><td>{what}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            t.pass, t.fail, t.not_run
        );
    }
    out.push_str("</table>\n");
    let _ = writeln!(
        out,
        "<p>Differences from the expected file inside the edit: {} in data draw.io reads (core), {} in data it ignores (passthrough). Outside the edit: {} core, {} passthrough.</p>",
        run.differences(true, Class::Core),
        run.differences(true, Class::Passthrough),
        run.differences(false, Class::Core),
        run.differences(false, Class::Passthrough),
    );

    let failing: Vec<&CaseResult> = run.cases.iter().filter(|c| !c.clean()).collect();
    if !failing.is_empty() {
        out.push_str("<h2>Failing cases</h2>\n");
    }
    for c in failing {
        let _ = writeln!(
            out,
            "<div class=\"case\"><h3>{} <span class=\"fail\">fail</span></h3>\n<p class=\"note\">{} Oracle: {}.</p>",
            escape_html(&c.name),
            escape_html(&c.what),
            escape_html(&c.oracle)
        );
        out.push_str("<ul>");
        for (name, check) in c.checks() {
            if check.failed() {
                let _ = write!(out, "<li>{name}: {}</li>", escape_html(reason(check)));
            }
        }
        if !c.said.is_empty() {
            let _ = write!(out, "<li>the editor said: {}</li>", escape_html(&c.said));
        }
        out.push_str("</ul>\n");
        if !c.differences.is_empty() {
            out.push_str(
                "<table><tr><th>Where</th><th>Class</th><th>Difference</th><th>Path</th><th>Detail</th></tr>\n",
            );
            for p in c.differences.iter().take(DIFFERENCES_SHOWN) {
                let d = &p.difference;
                let _ = writeln!(
                    out,
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                    if p.inside { "edit" } else { "outside" },
                    d.class.label(),
                    d.kind.label(),
                    escape_html(&d.path),
                    escape_html(&d.detail)
                );
            }
            out.push_str("</table>\n");
            if c.differences.len() > DIFFERENCES_SHOWN {
                let _ = writeln!(
                    out,
                    "<p class=\"note\">and {} more.</p>",
                    c.differences.len() - DIFFERENCES_SHOWN
                );
            }
        }
        for m in &c.mismatches {
            let _ = writeln!(
                out,
                "<p>draw.io, page {}: {}</p><div class=\"imgs\">",
                m.page,
                escape_html(&m.reason)
            );
            for (image, caption) in [(&m.original, "expected file"), (&m.converted, "output")] {
                if let Some(src) = image {
                    let _ = writeln!(
                        out,
                        "<figure><img src=\"{}\" alt=\"\"><figcaption>draw.io render of the {caption}</figcaption></figure>",
                        escape_html(src)
                    );
                }
            }
            out.push_str("</div>\n");
        }
        out.push_str("</div>\n");
    }

    out.push_str("<h2>Every case</h2>\n<p class=\"note\">Hover over a cell for the reason. Footprint is the number of places the edit changes in the source. Respelled counts are spellings the comparison allows: numbers written differently, and defaults or style separators in attributes the edit writes.</p>\n<table><tr><th>Case</th><th>What</th><th>edit</th><th>outside</th><th>drawio</th><th>rejected</th><th class=\"n\">Footprint</th><th class=\"n\">Edit diffs</th><th class=\"n\">Outside core</th><th class=\"n\">Outside passthrough</th><th class=\"n\">Respelled</th></tr>\n");
    for c in &run.cases {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td>{}{}{}{}<td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape_html(&c.name),
            escape_html(&c.what),
            cell(&c.edit),
            cell(&c.outside),
            cell(&c.drawio),
            cell(&c.rejected),
            c.footprint,
            c.count(true, Class::Core) + c.count(true, Class::Passthrough),
            c.count(false, Class::Core),
            c.count(false, Class::Passthrough),
            c.respelled_numbers + c.respelled_edits
        );
    }
    out.push_str("</table>\n</body></html>\n");
    out
}

/// Writes `summary.json`, `report.html` and `table.txt` into `out`.
pub fn write_reports(run: &Run, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    fs::write(out.join("summary.json"), to_json(run))?;
    fs::write(out.join("report.html"), to_html(run))?;
    fs::write(out.join("table.txt"), to_table(run))
}

/// Builds `NAME.expected.drawio` for every case that expects a result, from
/// draw.io's saves in `raw` (`NAME.baseline.xml`, `NAME.edited.xml`, written
/// by `scripts/reference/edit-driver.js`). Returns what went wrong, per case.
pub fn build_expected(cases: &[Case], raw: &Path) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for case in cases {
        let Some(expected) = &case.expected else {
            continue;
        };
        let read = |path: PathBuf| {
            fs::read(&path).map_err(|e| {
                match fs::read_to_string(path.with_extension("").with_extension("error.txt")) {
                    Ok(said) => format!("draw.io could not perform the script: {}", said.trim()),
                    Err(_) => format!("cannot read {}: {e}", path.display()),
                }
            })
        };
        let built = fs::read(&case.source)
            .map_err(|e| format!("cannot read {}: {e}", case.source.display()))
            .and_then(|source| {
                let baseline = read(raw.join(format!("{}.baseline.xml", case.name)))?;
                let edited = read(raw.join(format!("{}.edited.xml", case.name)))?;
                expect::expected(&source, &baseline, &edited)
            })
            .and_then(|bytes| {
                fs::write(expected, bytes)
                    .map_err(|e| format!("cannot write {}: {e}", expected.display()))
            });
        if let Err(e) = built {
            failures.push((case.name.clone(), e));
        }
    }
    failures
}

/// Checks the expected files against draw.io itself: each expected file,
/// opened and saved by draw.io with no edit (`NAME.resaved.xml` in `resaved`),
/// must be the file draw.io saved after making the edit (`NAME.edited.xml` in
/// `raw`). This is what shows that applying draw.io's change to the source
/// lost nothing draw.io reads.
pub fn check_expected(cases: &[Case], raw: &Path, resaved: &Path) -> Vec<(String, String)> {
    // Editor state that depends on which page was shown last, not on the file.
    const VIEW: &[&str] = &["dx", "dy"];
    let load = |path: PathBuf| -> Result<xml::Tree, String> {
        let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut tree = xml::parse_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        judge::visit(&mut tree.nodes, "", &mut |_, e| {
            if e.name.local == "mxfile" {
                for stamp in expect::FILE_STAMPS {
                    e.attributes.remove(&expect::name(stamp));
                }
            }
            if e.name.local == "mxGraphModel" {
                for a in VIEW {
                    e.attributes.remove(&expect::name(a));
                }
            }
        });
        Ok(tree)
    };
    let mut failures = Vec::new();
    for case in cases.iter().filter(|c| !c.rejected()) {
        let compared = load(raw.join(format!("{}.edited.xml", case.name))).and_then(|edited| {
            let again = load(resaved.join(format!("{}.resaved.xml", case.name)))?;
            let c = xml::compare_trees(&edited, &again);
            match c.differences.first() {
                None => Ok(()),
                Some(d) => Err(format!(
                    "draw.io reads the expected file differently from its own result: {} difference(s); first: {} at {}: {}",
                    c.differences.len(),
                    d.kind.label(),
                    d.path,
                    d.detail
                )),
            }
        });
        if let Err(e) = compared {
            failures.push((case.name.clone(), e));
        }
    }
    failures
}
