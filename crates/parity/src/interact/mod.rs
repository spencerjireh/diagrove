//! The pointer-interaction judge (docs/specs/12-evals.md, "Pointer interactions
//! against draw.io": E4's document half, and the gesture level of E3).
//!
//! A case is a source `.drawio` file, a script of pointer and key events in
//! page units, and the file real draw.io produces when the same events reach
//! its canvas as real browser input (`scripts/reference/interact.sh`). An
//! editor is run on source and script through its `interact` command, and its
//! output is checked, each check reported on its own:
//!
//! - **edit**: the places the gesture changes equal draw.io's result;
//! - **outside**: nothing else differs from the source;
//! - **drawio**: real draw.io renders the output to the pixels it renders the
//!   expected file to.
//!
//! The comparison is the edit judge's ([`crate::edits::judge`]) with the
//! tolerances of [`TOLERANCE`]. The editor is a parameter: a command line, or a
//! function for the seeded faulty editors ([`seeded`]). The harness never
//! looks inside it.

pub mod seeded;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::edits::judge::{self, Material, Placed, Tolerance};
use crate::edits::{self};
use crate::report::{escape_html, json_string};
use crate::roundtrip::xml::Class;
use crate::roundtrip::{drawio_check, Check, PageMismatch, ReferenceRender, Tally};

/// How far a value the gesture writes may be from draw.io's.
///
/// Coordinates: 1e-6, as the edit judge. Every event is at a point given in
/// page units, so a correct editor computes the same snapped or unsnapped
/// value from the same inputs; what is left is the last digits of a float
/// where the value goes through trigonometry or a division (a rotated resize,
/// an outline intersection, a label's relative position along an edge). A
/// wrong snap, hit or handle is off by a whole grid step or by the distance
/// the pointer moved, several units at least.
///
/// Numbers in a style value the gesture writes (`rotation`, `exitX`,
/// `entryDy`): the same 1e-6, for the same reason: draw.io writes a free
/// rotation such as `rotation=33.69006752597979`, and a constraint found by
/// the pointer as a fraction of the shape. The edit judge compares style
/// values as text; it has no free angles.
pub const TOLERANCE: Tolerance = Tolerance {
    coordinate: 1e-6,
    style_number: Some(1e-6),
};

/// One judging case, as `manifest.tsv` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    /// What kind of interaction the case is about (`move`, `resize`, ...).
    pub area: String,
    /// The `id` of the page the script acts on; `None` for the first page.
    pub page: Option<String>,
    /// `NAME.drawio`.
    pub source: PathBuf,
    /// `NAME.script.json`.
    pub script: PathBuf,
    /// `NAME.expected.drawio`.
    pub expected: PathBuf,
    /// The gesture creates cells whose ids the editor chooses.
    pub generated_ids: bool,
    pub what: String,
}

impl Case {
    /// The same case in the edit judge's terms, for the expected-file tools
    /// shared with it.
    fn as_edit_case(&self) -> edits::Case {
        edits::Case {
            name: self.name.clone(),
            source: self.source.clone(),
            ops: self.script.clone(),
            expected: Some(self.expected.clone()),
            generated_ids: self.generated_ids,
            oracle: "draw.io".to_owned(),
            what: self.what.clone(),
        }
    }
}

/// The cases of a directory, from its `manifest.tsv` (header `case`, `area`,
/// `page`, `ids`, `what`; `page` is a page id or `-`, `ids` is `generated` or
/// `-`).
pub fn find(dir: &Path) -> Result<Vec<Case>, String> {
    let manifest = dir.join("manifest.tsv");
    let text = fs::read_to_string(&manifest)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let mut lines = text.lines();
    let head = lines.next().unwrap_or("");
    if head != "case\tarea\tpage\tids\twhat" {
        return Err(format!(
            "{}: the header must be case, area, page, ids, what",
            manifest.display()
        ));
    }
    let mut cases = Vec::new();
    for (n, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        let [name, area, page, ids, what] = columns[..] else {
            return Err(format!(
                "{}:{}: expected 5 columns, found {}",
                manifest.display(),
                n + 2,
                columns.len()
            ));
        };
        if !matches!(ids, "generated" | "-") {
            return Err(format!(
                "{}:{}: ids is {ids:?}, not generated or -",
                manifest.display(),
                n + 2
            ));
        }
        cases.push(Case {
            name: name.to_owned(),
            area: area.to_owned(),
            page: (page != "-").then(|| page.to_owned()),
            source: dir.join(format!("{name}.drawio")),
            script: dir.join(format!("{name}.script.json")),
            expected: dir.join(format!("{name}.expected.drawio")),
            generated_ids: ids == "generated",
            what: what.to_owned(),
        });
    }
    Ok(cases)
}

/// Something that performs an event script on a file.
pub trait Editor {
    /// How the editor is named in reports.
    fn describe(&self) -> String;
    /// Runs the editor. `Err` is a failure; whether a file was written is read
    /// from `output` afterwards.
    fn interact(&self, case: &Case, output: &Path) -> Result<(), String>;
}

/// An editor run as a command. `{in}`, `{script}`, `{out}` and `{page}` in the
/// template stand for the source, the script, the output and the page id (an
/// argument that is only `{page}` is left out when the case names no page).
/// A template naming none of them is the editor program: the harness appends
/// `interact {in} --script {script} -o {out}`, and `--page {page}` when the
/// case names a page.
pub struct CommandEditor {
    template: Vec<String>,
    appended: bool,
    timeout: Duration,
    shown: String,
}

const PLACEHOLDERS: [&str; 4] = ["{in}", "{script}", "{out}", "{page}"];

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
        let names = |a: &String| PLACEHOLDERS.iter().any(|p| a.contains(p));
        let appended = !template.iter().any(names);
        if appended {
            template.extend(
                ["interact", "{in}", "--script", "{script}", "-o", "{out}"].map(str::to_owned),
            );
        }
        let mut shown = template.join(" ");
        if appended {
            shown.push_str(" [--page {page}]");
        }
        Self {
            template,
            appended,
            timeout,
            shown,
        }
    }

    /// The command line for one case.
    pub fn arguments(&self, case: &Case, output: &Path) -> Vec<String> {
        let page = case.page.clone().unwrap_or_default();
        let fill = |arg: &String| {
            arg.replace("{in}", &case.source.to_string_lossy())
                .replace("{script}", &case.script.to_string_lossy())
                .replace("{out}", &output.to_string_lossy())
                .replace("{page}", &page)
        };
        let mut args: Vec<String> = self
            .template
            .iter()
            .filter(|a| !(a.as_str() == "{page}" && case.page.is_none()))
            .map(fill)
            .collect();
        if self.appended {
            if let Some(page) = &case.page {
                args.extend(["--page".to_owned(), page.clone()]);
            }
        }
        args
    }
}

impl Editor for CommandEditor {
    fn describe(&self) -> String {
        self.shown.clone()
    }

    fn interact(&self, case: &Case, output: &Path) -> Result<(), String> {
        let args = self.arguments(case, output);
        let log = output.with_extension("stderr.txt");
        let stderr =
            fs::File::create(&log).map_err(|e| format!("cannot write {}: {e}", log.display()))?;
        let mut child = Command::new(&args[0])
            .args(&args[1..])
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

    fn interact(&self, case: &Case, output: &Path) -> Result<(), String> {
        match (self.function)(case)? {
            Some(bytes) => fs::write(output, bytes)
                .map_err(|e| format!("cannot write {}: {e}", output.display())),
            None => Err("wrote nothing".to_owned()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseResult {
    pub name: String,
    pub area: String,
    pub what: String,
    /// What the editor said when it failed; empty otherwise.
    pub said: String,
    pub edit: Check,
    pub outside: Check,
    pub drawio: Check,
    pub differences: Vec<Placed>,
    pub footprint: usize,
    pub respelled_numbers: usize,
    pub respelled_edits: usize,
    pub mismatches: Vec<PageMismatch>,
}

impl CaseResult {
    pub fn checks(&self) -> [(&'static str, &Check); 3] {
        [
            ("edit", &self.edit),
            ("outside", &self.outside),
            ("drawio", &self.drawio),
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
pub const CHECKS: [(&str, &str); 3] = [
    (
        "edit",
        "the places the gesture changes equal draw.io's result",
    ),
    (
        "outside",
        "nothing the gesture does not change differs from the source",
    ),
    (
        "drawio",
        "real draw.io renders the output and the expected file to the same pixels",
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub editor: String,
    pub cases: Vec<CaseResult>,
}

impl Run {
    pub fn tally(&self, check: &str) -> Tally {
        tally(self.cases.iter(), check)
    }

    pub fn clean(&self) -> usize {
        self.cases.iter().filter(|c| c.clean()).count()
    }

    pub fn differences(&self, inside: bool, class: Class) -> usize {
        self.cases.iter().map(|c| c.count(inside, class)).sum()
    }

    /// Per area, in order of first appearance: cases and clean cases.
    pub fn areas(&self) -> Vec<(String, usize, usize)> {
        let mut order: Vec<String> = Vec::new();
        let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for c in &self.cases {
            if !counts.contains_key(&c.area) {
                order.push(c.area.clone());
            }
            let entry = counts.entry(c.area.clone()).or_default();
            entry.0 += 1;
            entry.1 += usize::from(c.clean());
        }
        order
            .into_iter()
            .map(|a| {
                let (n, clean) = counts[&a];
                (a, n, clean)
            })
            .collect()
    }
}

fn tally<'a>(cases: impl Iterator<Item = &'a CaseResult>, check: &str) -> Tally {
    let mut tally = Tally::default();
    for case in cases {
        let found = case.checks().into_iter().find(|(name, _)| *name == check);
        match found.map(|(_, c)| c) {
            Some(Check::Pass) => tally.pass += 1,
            Some(Check::Fail(_)) => tally.fail += 1,
            Some(Check::NotRun(_)) | None => tally.not_run += 1,
        }
    }
    tally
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
/// to `out/interacted/NAME.drawio`.
pub fn run(cases: &[Case], out: &Path, options: &Options<'_>) -> io::Result<Run> {
    let written = out.join("interacted");
    for dir in [&written, &out.join("images")] {
        let _ = fs::remove_dir_all(dir);
    }
    fs::create_dir_all(&written)?;
    let not = |why: &str| Check::NotRun(why.to_owned());
    let mut results = Vec::new();
    let mut rendered = Vec::new();
    for case in cases {
        let output = written.join(format!("{}.drawio", case.name));
        let outcome = options.editor.interact(case, &output);
        let mut result = CaseResult {
            name: case.name.clone(),
            area: case.area.clone(),
            what: case.what.clone(),
            said: outcome.as_ref().err().cloned().unwrap_or_default(),
            edit: Check::Pass,
            outside: Check::Pass,
            drawio: not("the draw.io render was not asked for"),
            differences: Vec::new(),
            footprint: 0,
            respelled_numbers: 0,
            respelled_edits: 0,
            mismatches: Vec::new(),
        };
        if !output.is_file() {
            let why = match outcome {
                Err(e) => format!("no output: {e}"),
                Ok(()) => "no output: the editor succeeded but wrote no file".to_owned(),
            };
            result.edit = Check::Fail(why.clone());
            result.outside = Check::Fail(why.clone());
            if options.reference.is_some() {
                result.drawio = Check::Fail(why);
            }
            results.push(result);
            continue;
        }
        let material = fs::read(&case.source)
            .and_then(|s| fs::read(&case.expected).map(|x| (s, x)))
            .map_err(|e| e.to_string())
            .and_then(|(s, x)| Material::new(&s, &x));
        match material {
            Ok(material) => {
                let verdict = judge::judge_with(
                    &material,
                    &fs::read(&output)?,
                    case.generated_ids,
                    &TOLERANCE,
                );
                result.edit = verdict.edit;
                result.outside = verdict.outside;
                result.differences = verdict.differences;
                result.footprint = verdict.footprint;
                result.respelled_numbers = verdict.respelled_numbers;
                result.respelled_edits = verdict.respelled_edits;
                let pages = material.expected.pages();
                rendered.push((results.len(), case.expected.clone(), output.clone(), pages));
            }
            Err(e) => {
                result.edit = Check::NotRun(e.clone());
                result.outside = Check::NotRun(e);
            }
        }
        results.push(result);
    }

    if let Some(reference) = options.reference {
        let said = reference(&written);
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
    let area = run
        .cases
        .iter()
        .map(|c| c.area.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut out = format!(
        "{:width$}  {:area$}  edit  outside  drawio  detail\n",
        "case", "area"
    );
    for c in &run.cases {
        let detail = c
            .checks()
            .into_iter()
            .find(|(_, check)| check.failed())
            .map_or("", |(_, check)| reason(check));
        let _ = writeln!(
            out,
            "{:width$}  {:area$}  {:4}  {:7}  {:6}  {}",
            c.name,
            c.area,
            c.edit.label(),
            c.outside.label(),
            c.drawio.label(),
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

/// One line per check, one per area, then the overall line.
pub fn to_summary(run: &Run) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "editor: {}", run.editor);
    let _ = writeln!(out, "cases: {}", run.cases.len());
    for (check, what) in CHECKS {
        let _ = writeln!(out, "{check:8} {:>9}  {what}", show(&run.tally(check)));
    }
    let areas = run.areas();
    let width = areas.iter().map(|a| a.0.len()).max().unwrap_or(4).max(4);
    for (area, n, clean) in &areas {
        let _ = writeln!(out, "  {area:width$} {clean:>4} / {n} clean");
    }
    let _ = writeln!(
        out,
        "differences inside the gesture: {} core, {} passthrough; outside it: {} core, {} passthrough",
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
    out.push_str("  },\n  \"areas\": {\n");
    let areas = run.areas();
    for (i, (area, n, clean)) in areas.iter().enumerate() {
        let _ = writeln!(
            out,
            "    {}: {{\"cases\": {n}, \"clean\": {clean}}}{}",
            json_string(area),
            if i + 1 < areas.len() { "," } else { "" }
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
            "    {{\"case\": {}, \"area\": {}, \"what\": {}, \"editor_said\": {}, \"edit\": {}, \"outside\": {}, \"drawio\": {}, \"footprint\": {}, \"respelled_numbers\": {}, \"respelled_edits\": {}, \"differences\": [",
            json_string(&c.name),
            json_string(&c.area),
            json_string(&c.what),
            json_string(&c.said),
            json_check(&c.edit),
            json_check(&c.outside),
            json_check(&c.drawio),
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
                json_string(if p.inside { "gesture" } else { "outside" }),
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

/// The report page: summary, areas, failing cases with their differences and
/// images, then every case.
pub fn to_html(run: &Run) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Diagrove interaction report</title>\n<style>\n",
    );
    out.push_str(STYLE);
    let _ = writeln!(
        out,
        "</style></head><body>\n<h1>Diagrove interaction report</h1>\n<p>{} of {} cases pass every check that ran. Editor: <code>{}</code>. Definitions: docs/specs/12-evals.md, \"Pointer interactions against draw.io\".</p>",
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
    out.push_str("</table>\n<table><tr><th>Area</th><th class=\"n\">Cases</th><th class=\"n\">Clean</th></tr>\n");
    for (area, n, clean) in run.areas() {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td class=\"n\">{n}</td><td class=\"n\">{clean}</td></tr>",
            escape_html(&area)
        );
    }
    out.push_str("</table>\n");
    let _ = writeln!(
        out,
        "<p>Differences from the expected file inside the gesture: {} in data draw.io reads (core), {} in data it ignores (passthrough). Outside the gesture: {} core, {} passthrough.</p>",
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
            "<div class=\"case\"><h3>{} <span class=\"fail\">fail</span></h3>\n<p class=\"note\">{}: {}</p>",
            escape_html(&c.name),
            escape_html(&c.area),
            escape_html(&c.what)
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
                    if p.inside { "gesture" } else { "outside" },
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

    out.push_str("<h2>Every case</h2>\n<p class=\"note\">Hover over a cell for the reason. Footprint is the number of places the gesture changes in the source. Respelled counts are spellings the comparison allows: numbers written differently, and defaults, style separators and values within the tolerance in attributes the gesture writes.</p>\n<table><tr><th>Case</th><th>Area</th><th>What</th><th>edit</th><th>outside</th><th>drawio</th><th class=\"n\">Footprint</th><th class=\"n\">Gesture diffs</th><th class=\"n\">Outside core</th><th class=\"n\">Outside passthrough</th><th class=\"n\">Respelled</th></tr>\n");
    for c in &run.cases {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td>{}{}{}<td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape_html(&c.name),
            escape_html(&c.area),
            escape_html(&c.what),
            cell(&c.edit),
            cell(&c.outside),
            cell(&c.drawio),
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

/// Builds `NAME.expected.drawio` for every case from draw.io's saves in `raw`
/// (`NAME.baseline.xml`, `NAME.edited.xml`, written by
/// `scripts/reference/interact-driver.js`), exactly as the edit judge builds
/// its expected files. Returns what went wrong, per case.
pub fn build_expected(cases: &[Case], raw: &Path) -> Vec<(String, String)> {
    let cases: Vec<edits::Case> = cases.iter().map(Case::as_edit_case).collect();
    edits::build_expected(&cases, raw)
}

/// Checks the expected files against draw.io itself, as the edit judge does:
/// each expected file, opened and saved by draw.io (`NAME.resaved.xml` in
/// `resaved`), must be the file draw.io saved after the gesture.
pub fn check_expected(cases: &[Case], raw: &Path, resaved: &Path) -> Vec<(String, String)> {
    let cases: Vec<edits::Case> = cases.iter().map(Case::as_edit_case).collect();
    edits::check_expected(&cases, raw, resaved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(page: Option<&str>) -> Case {
        Case {
            name: "n".to_owned(),
            area: "move".to_owned(),
            page: page.map(str::to_owned),
            source: PathBuf::from("/c/n.drawio"),
            script: PathBuf::from("/c/n.script.json"),
            expected: PathBuf::from("/c/n.expected.drawio"),
            generated_ids: false,
            what: String::new(),
        }
    }

    #[test]
    fn the_editor_program_gets_the_interact_command() {
        let e = CommandEditor::parse("ed", Duration::from_secs(1)).unwrap();
        let out = Path::new("/o/n.drawio");
        assert_eq!(
            e.arguments(&case(None), out),
            [
                "ed",
                "interact",
                "/c/n.drawio",
                "--script",
                "/c/n.script.json",
                "-o",
                "/o/n.drawio"
            ]
        );
        assert_eq!(
            e.arguments(&case(Some("p2")), out)[7..],
            ["--page".to_owned(), "p2".to_owned()]
        );
        let cp = CommandEditor::parse("cp {in} {out} {page}", Duration::from_secs(1)).unwrap();
        assert_eq!(
            cp.arguments(&case(None), out),
            ["cp", "/c/n.drawio", "/o/n.drawio"]
        );
        assert_eq!(
            cp.arguments(&case(Some("p2")), out),
            ["cp", "/c/n.drawio", "/o/n.drawio", "p2"]
        );
    }

    #[test]
    fn style_numbers_are_within_the_tolerance() {
        let source = br#"<mxfile><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" style="html=1;" vertex="1" parent="1"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;
        let expected = String::from_utf8_lossy(source)
            .replace("html=1;", "html=1;rotation=33.69006752597979;")
            .replace(r#"x="10""#, r#"x="10.333333333333334""#);
        let material = Material::new(source, expected.as_bytes()).unwrap();
        let near = expected
            .replace("33.69006752597979", "33.6900675259798")
            .replace("10.333333333333334", "10.33333333333333");
        let v = judge::judge_with(&material, near.as_bytes(), false, &TOLERANCE);
        assert_eq!(
            (v.edit.clone(), v.outside.clone()),
            (Check::Pass, Check::Pass),
            "{v:?}"
        );
        let far = expected.replace("33.69006752597979", "33.7");
        let v = judge::judge_with(&material, far.as_bytes(), false, &TOLERANCE);
        assert!(v.edit.failed());
        // The edit judge itself compares style values as text.
        let v = judge::judge(&material, near.as_bytes(), false);
        assert!(v.edit.failed());
    }
}
