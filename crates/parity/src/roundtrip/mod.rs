//! The `.drawio` round-trip harness (docs/specs/12-evals.md, E1 and E2).
//!
//! For every file of a directory a converter is run (import then export, no edits)
//! and four things are checked, each reported on its own:
//!
//! - **xml**: the converted file is semantically equal to the original ([`xml`]);
//! - **drawio**: real draw.io renders the converted file to the same pixels as the
//!   original's reference render;
//! - **diagrove**: Diagrove renders both files to the same bytes;
//! - **idempotent**: converting the converted file changes nothing.
//!
//! The converter is a parameter: a command line, or a function for the seeded
//! losses ([`seeded`]). The harness never looks inside the converter.

pub mod seeded;
pub mod xml;

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::report::{escape_html, json_string, reference_path};
pub use xml::{Class, Comparison, Difference, Kind};

/// Something that turns one `.drawio` file into another.
pub trait Converter {
    /// How the converter is named in reports.
    fn describe(&self) -> String;
    fn convert(&self, input: &Path, output: &Path) -> Result<(), String>;
}

/// A converter run as a command. `{in}` and `{out}` in the template stand for the
/// two paths; a template naming neither gets `{in} -o {out}` appended, which is the
/// form of `diagrove convert`.
pub struct CommandConverter {
    template: Vec<String>,
    timeout: Duration,
    shown: String,
}

impl CommandConverter {
    pub fn parse(command: &str, timeout: Duration) -> Result<Self, String> {
        let mut template: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
        if template.is_empty() {
            return Err("the converter command is empty".to_owned());
        }
        if !template
            .iter()
            .any(|a| a.contains("{in}") || a.contains("{out}"))
        {
            template.extend(["{in}".to_owned(), "-o".to_owned(), "{out}".to_owned()]);
        }
        Ok(Self {
            shown: template.join(" "),
            template,
            timeout,
        })
    }

    /// The same, from arguments that are already separate (paths with spaces).
    pub fn from_args(args: Vec<String>, timeout: Duration) -> Self {
        Self {
            shown: args.join(" "),
            template: args,
            timeout,
        }
    }
}

impl Converter for CommandConverter {
    fn describe(&self) -> String {
        self.shown.clone()
    }

    fn convert(&self, input: &Path, output: &Path) -> Result<(), String> {
        let fill = |arg: &String| {
            arg.replace("{in}", &input.to_string_lossy())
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
            .map_err(|e| format!("cannot start the converter: {e}"))?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() > self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&log);
                    return Err(format!(
                        "the converter did not finish within {:.0} s",
                        self.timeout.as_secs_f64()
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) => return Err(format!("cannot wait for the converter: {e}")),
            }
        };
        let said = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(&log);
        if !status.success() {
            let last = said
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            return Err(format!("the converter failed ({status}): {last}"));
        }
        if !output.is_file() {
            return Err("the converter succeeded but wrote no output file".to_owned());
        }
        Ok(())
    }
}

/// A converter that is a function from file bytes to file bytes.
pub struct FnConverter<F> {
    pub name: String,
    pub function: F,
}

impl<F: Fn(&[u8]) -> Result<Vec<u8>, String>> Converter for FnConverter<F> {
    fn describe(&self) -> String {
        self.name.clone()
    }

    fn convert(&self, input: &Path, output: &Path) -> Result<(), String> {
        let bytes = fs::read(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
        let converted = (self.function)(&bytes)?;
        fs::write(output, converted).map_err(|e| format!("cannot write {}: {e}", output.display()))
    }
}

/// The outcome of one check on one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Pass,
    Fail(String),
    /// The check was not asked for, or there was nothing to measure; the reason
    /// says which.
    NotRun(String),
}

impl Check {
    pub fn label(&self) -> &'static str {
        match self {
            Check::Pass => "pass",
            Check::Fail(_) => "FAIL",
            Check::NotRun(_) => "-",
        }
    }

    pub fn failed(&self) -> bool {
        matches!(self, Check::Fail(_))
    }

    fn reason(&self) -> &str {
        match self {
            Check::Pass => "",
            Check::Fail(r) | Check::NotRun(r) => r,
        }
    }
}

/// A page where draw.io's render of the converted file differs from the original's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMismatch {
    pub page: usize,
    pub reason: String,
    /// Images copied into the output directory, relative to it, when both exist.
    pub original: Option<String>,
    pub converted: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileResult {
    /// Path relative to the corpus directory, with `/` separators.
    pub name: String,
    pub pages: usize,
    /// Whether the converter produced a file at all.
    pub converted: Check,
    pub xml: Check,
    pub drawio: Check,
    pub diagrove: Check,
    pub idempotent: Check,
    pub differences: Vec<Difference>,
    pub respelled_numbers: usize,
    pub mismatches: Vec<PageMismatch>,
}

impl FileResult {
    pub fn checks(&self) -> [(&'static str, &Check); 4] {
        [
            ("xml", &self.xml),
            ("drawio", &self.drawio),
            ("diagrove", &self.diagrove),
            ("idempotent", &self.idempotent),
        ]
    }

    /// No check failed. Checks that did not run do not count against the file.
    pub fn clean(&self) -> bool {
        !self.converted.failed() && self.checks().iter().all(|(_, c)| !c.failed())
    }

    pub fn count(&self, class: Class) -> usize {
        self.differences.iter().filter(|d| d.class == class).count()
    }
}

/// Diagrove's render of every page of a file: PNG bytes or an error per page.
pub type Render<'a> = &'a dyn Fn(&Path) -> Result<Vec<Result<Vec<u8>, String>>, String>;

/// Renders references for every `.drawio` file under a directory with real draw.io,
/// writing them beside the files as [`reference_path`] names them.
pub type ReferenceRender<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

pub struct Options<'a> {
    pub converter: &'a dyn Converter,
    /// Diagrove's renderer; without it the `diagrove` check does not run.
    pub render: Option<Render<'a>>,
    /// draw.io; without it the `drawio` check does not run.
    pub reference: Option<ReferenceRender<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub converter: String,
    pub files: Vec<FileResult>,
}

/// Pass, fail and not-run counts of one check over a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub pass: usize,
    pub fail: usize,
    pub not_run: usize,
}

impl Tally {
    pub fn measured(&self) -> usize {
        self.pass + self.fail
    }

    fn show(&self) -> String {
        if self.measured() == 0 {
            "not run".to_owned()
        } else {
            format!("{} / {}", self.pass, self.measured())
        }
    }
}

impl Run {
    pub fn tally(&self, check: &str) -> Tally {
        let mut tally = Tally::default();
        for file in &self.files {
            let found = file.checks().into_iter().find(|(name, _)| *name == check);
            match found.map(|(_, c)| c) {
                Some(Check::Pass) => tally.pass += 1,
                Some(Check::Fail(_)) => tally.fail += 1,
                Some(Check::NotRun(_)) | None => tally.not_run += 1,
            }
        }
        tally
    }

    /// Files on which no check failed.
    pub fn clean(&self) -> usize {
        self.files.iter().filter(|f| f.clean()).count()
    }

    pub fn convert_failures(&self) -> usize {
        self.files.iter().filter(|f| f.converted.failed()).count()
    }

    pub fn differences(&self, class: Class) -> usize {
        self.files.iter().map(|f| f.count(class)).sum()
    }

    pub fn files_with(&self, class: Class) -> usize {
        self.files.iter().filter(|f| f.count(class) > 0).count()
    }
}

/// Every `*.drawio` file under `dir`, sorted.
pub fn find(dir: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out)?;
            } else if path.extension().is_some_and(|e| e == "drawio") {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, &mut out)?;
    Ok(out)
}

fn first_byte_difference(a: &[u8], b: &[u8]) -> String {
    let at = a
        .iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    format!(
        "the second conversion differs from the first at byte {at} ({} and {} bytes)",
        a.len(),
        b.len()
    )
}

fn diagrove_check(render: Render<'_>, original: &Path, converted: &Path) -> Check {
    let before = match render(original) {
        Ok(pages) => pages,
        Err(e) => return Check::NotRun(format!("Diagrove cannot read the original: {e}")),
    };
    let after = match render(converted) {
        Ok(pages) => pages,
        Err(e) => return Check::Fail(format!("Diagrove cannot read the converted file: {e}")),
    };
    if before.len() != after.len() {
        return Check::Fail(format!("{} page(s) became {}", before.len(), after.len()));
    }
    let mut measured = 0;
    for (i, (a, b)) in before.iter().zip(&after).enumerate() {
        match (a, b) {
            (Ok(x), Ok(y)) if x == y => measured += 1,
            (Ok(_), Ok(_)) => return Check::Fail(format!("page {} renders differently", i + 1)),
            (Ok(_), Err(e)) => {
                return Check::Fail(format!("page {} no longer renders: {e}", i + 1))
            }
            (Err(_), Ok(_)) => {
                return Check::Fail(format!("page {} renders now and did not before", i + 1))
            }
            (Err(x), Err(y)) if x == y => {}
            (Err(x), Err(y)) => {
                return Check::Fail(format!(
                    "page {} fails differently: {x:?} became {y:?}",
                    i + 1
                ))
            }
        }
    }
    if measured == 0 {
        Check::NotRun("Diagrove renders no page of the original".to_owned())
    } else {
        Check::Pass
    }
}

/// Compares two PNG files by their decoded pixels.
pub(crate) fn same_pixels(a: &Path, b: &Path) -> Result<(), String> {
    let load = |p: &Path| {
        image::open(p)
            .map(|i| i.to_rgba8())
            .map_err(|e| format!("cannot read {}: {e}", p.display()))
    };
    let (x, y) = (load(a)?, load(b)?);
    if x.dimensions() != y.dimensions() {
        return Err(format!(
            "{}x{} became {}x{}",
            x.width(),
            x.height(),
            y.width(),
            y.height()
        ));
    }
    let differing = x.pixels().zip(y.pixels()).filter(|(p, q)| p != q).count();
    if differing > 0 {
        return Err(format!(
            "{differing} of {} pixels differ",
            u64::from(x.width()) * u64::from(x.height())
        ));
    }
    Ok(())
}

pub(crate) fn drawio_check(
    original: &Path,
    converted: &Path,
    pages: usize,
    out: &Path,
    stem: &str,
) -> (Check, Vec<PageMismatch>) {
    let mut mismatches = Vec::new();
    let mut measured = 0;
    for page in 1..=pages.max(1) {
        let before = reference_path(original, page);
        let after = reference_path(converted, page);
        let reason = match (before.is_file(), after.is_file()) {
            (true, true) => match same_pixels(&before, &after) {
                Ok(()) => {
                    measured += 1;
                    continue;
                }
                Err(e) => e,
            },
            (true, false) => "draw.io renders the original and not the converted page".to_owned(),
            (false, true) => "draw.io renders the converted page and not the original".to_owned(),
            // draw.io renders neither (an empty page, for example): nothing to compare.
            (false, false) => continue,
        };
        let copy = |from: &Path, side: &str| {
            let name = format!("images/{stem}.p{page}.{side}.png");
            let to = out.join(&name);
            fs::create_dir_all(to.parent()?).ok()?;
            fs::copy(from, to).ok().map(|_| name)
        };
        mismatches.push(PageMismatch {
            page,
            reason,
            original: before
                .is_file()
                .then(|| copy(&before, "original"))
                .flatten(),
            converted: after.is_file().then(|| copy(&after, "converted")).flatten(),
        });
    }
    let check = if let Some(first) = mismatches.first() {
        Check::Fail(format!("page {}: {}", first.page, first.reason))
    } else if measured == 0 {
        Check::NotRun("draw.io renders no page of the original".to_owned())
    } else {
        Check::Pass
    };
    (check, mismatches)
}

/// Runs the converter over `files` (paths under `corpus`) and checks each result.
/// Converted files are written to `out/converted`, second conversions to
/// `out/again`; both mirror the layout of `corpus`.
pub fn run(corpus: &Path, files: &[PathBuf], out: &Path, options: &Options<'_>) -> io::Result<Run> {
    let converted_dir = out.join("converted");
    let again_dir = out.join("again");
    for dir in [&converted_dir, &again_dir, &out.join("images")] {
        let _ = fs::remove_dir_all(dir);
    }
    let not_asked = |what: &str| Check::NotRun(format!("{what} was not asked for"));
    let mut results = Vec::new();
    let mut paths = Vec::new();
    for file in files {
        let rel = file.strip_prefix(corpus).unwrap_or(file);
        let name = rel.to_string_lossy().replace('\\', "/");
        let converted = converted_dir.join(rel);
        let again = again_dir.join(rel);
        for path in [&converted, &again] {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
        }
        let original_bytes = fs::read(file)?;
        let pages = xml::parse_bytes(&original_bytes).map_or(0, |t| t.pages());
        let mut result = FileResult {
            name,
            pages,
            converted: Check::Pass,
            xml: Check::Pass,
            drawio: not_asked("the draw.io render"),
            diagrove: not_asked("the Diagrove render"),
            idempotent: Check::Pass,
            differences: Vec::new(),
            respelled_numbers: 0,
            mismatches: Vec::new(),
        };
        if let Err(e) = options.converter.convert(file, &converted) {
            let failed = || Check::Fail("no converted file".to_owned());
            result.converted = Check::Fail(e);
            result.xml = failed();
            result.idempotent = failed();
            if options.render.is_some() {
                result.diagrove = failed();
            }
            if options.reference.is_some() {
                result.drawio = failed();
            }
            let _ = fs::remove_file(&converted);
            results.push(result);
            paths.push((file.clone(), converted, false));
            continue;
        }
        let converted_bytes = fs::read(&converted)?;

        match xml::compare(&original_bytes, &converted_bytes) {
            Ok(comparison) => {
                result.respelled_numbers = comparison.respelled_numbers;
                if !comparison.equal() {
                    let core = comparison.count(Class::Core);
                    let pass = comparison.count(Class::Passthrough);
                    result.xml = Check::Fail(format!(
                        "{core} core and {pass} passthrough difference(s); first: {} at {}: {}",
                        comparison.differences[0].kind.label(),
                        if comparison.differences[0].path.is_empty() {
                            "the document"
                        } else {
                            &comparison.differences[0].path
                        },
                        comparison.differences[0].detail
                    ));
                }
                result.differences = comparison.differences;
            }
            Err(e) => result.xml = Check::NotRun(e),
        }

        result.idempotent = match options.converter.convert(&converted, &again) {
            Err(e) => Check::Fail(format!("converting the converted file failed: {e}")),
            Ok(()) => {
                let second = fs::read(&again)?;
                if second == converted_bytes {
                    Check::Pass
                } else {
                    Check::Fail(first_byte_difference(&converted_bytes, &second))
                }
            }
        };

        if let Some(render) = options.render {
            result.diagrove = diagrove_check(render, file, &converted);
        }
        results.push(result);
        paths.push((file.clone(), converted, true));
    }

    if let Some(reference) = options.reference {
        let rendered = reference(&converted_dir);
        for (result, (original, converted, ok)) in results.iter_mut().zip(&paths) {
            if !ok {
                continue;
            }
            let stem = result.name.trim_end_matches(".drawio").replace('/', "__");
            let (check, mismatches) = drawio_check(original, converted, result.pages, out, &stem);
            result.drawio = match (&rendered, check) {
                // A page draw.io did not render may be the export server's fault,
                // not the file's; say so instead of blaming the converter.
                (Err(e), Check::Fail(reason)) => {
                    Check::Fail(format!("{reason} (the reference renderer reported: {e})"))
                }
                (_, check) => check,
            };
            result.mismatches = mismatches;
        }
    }

    Ok(Run {
        converter: options.converter.describe(),
        files: results,
    })
}

/// The per-file table as text.
pub fn to_table(run: &Run) -> String {
    let width = run
        .files
        .iter()
        .map(|f| f.name.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut out = format!(
        "{:width$}  pages  xml   drawio  diagrove  idempotent  detail\n",
        "file"
    );
    for f in &run.files {
        let detail = if f.converted.failed() {
            f.converted.reason()
        } else {
            f.checks()
                .into_iter()
                .find(|(_, c)| c.failed())
                .map_or("", |(_, c)| c.reason())
        };
        let _ = writeln!(
            out,
            "{:width$}  {:5}  {:4}  {:6}  {:7}  {:10}  {}",
            f.name,
            f.pages,
            f.xml.label(),
            f.drawio.label(),
            f.diagrove.label(),
            f.idempotent.label(),
            detail
        );
    }
    out
}

/// One line per check, then the overall line.
pub fn to_summary(run: &Run) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "converter: {}", run.converter);
    let _ = writeln!(
        out,
        "files: {} ({} could not be converted)",
        run.files.len(),
        run.convert_failures()
    );
    for (check, what) in CHECKS {
        let _ = writeln!(out, "{check:10} {:>9}  {what}", run.tally(check).show());
    }
    let _ = writeln!(
        out,
        "differences: {} core in {} file(s), {} passthrough in {} file(s)",
        run.differences(Class::Core),
        run.files_with(Class::Core),
        run.differences(Class::Passthrough),
        run.files_with(Class::Passthrough),
    );
    let _ = writeln!(
        out,
        "{} of {} files pass every check that ran",
        run.clean(),
        run.files.len()
    );
    out
}

/// The checks in report order, with what each asserts.
pub const CHECKS: [(&str, &str); 4] = [
    ("xml", "converted file semantically equal to the original"),
    ("drawio", "real draw.io renders both to the same pixels"),
    ("diagrove", "Diagrove renders both to the same bytes"),
    (
        "idempotent",
        "converting the converted file changes nothing",
    ),
];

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

pub fn to_json(run: &Run) -> String {
    let mut out = String::from("{\n");
    let _ = writeln!(out, "  \"converter\": {},", json_string(&run.converter));
    let _ = writeln!(out, "  \"files\": {},", run.files.len());
    let _ = writeln!(out, "  \"clean\": {},", run.clean());
    let _ = writeln!(out, "  \"convert_failures\": {},", run.convert_failures());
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
        "  \"differences\": {{\"core\": {}, \"passthrough\": {}, \"files_with_core\": {}, \"files_with_passthrough\": {}}},",
        run.differences(Class::Core),
        run.differences(Class::Passthrough),
        run.files_with(Class::Core),
        run.files_with(Class::Passthrough)
    );
    out.push_str("  \"results\": [\n");
    for (i, f) in run.files.iter().enumerate() {
        let _ = write!(
            out,
            "    {{\"file\": {}, \"pages\": {}, \"converted\": {}, \"xml\": {}, \"drawio\": {}, \"diagrove\": {}, \"idempotent\": {}, \"core_differences\": {}, \"passthrough_differences\": {}, \"respelled_numbers\": {}, \"differences\": [",
            json_string(&f.name),
            f.pages,
            json_check(&f.converted),
            json_check(&f.xml),
            json_check(&f.drawio),
            json_check(&f.diagrove),
            json_check(&f.idempotent),
            f.count(Class::Core),
            f.count(Class::Passthrough),
            f.respelled_numbers,
        );
        // The first differences are enough to act on; the counts above are complete.
        for (j, d) in f.differences.iter().take(DIFFERENCES_SHOWN).enumerate() {
            let _ = write!(
                out,
                "{}{{\"class\": {}, \"kind\": {}, \"path\": {}, \"detail\": {}}}",
                if j > 0 { ", " } else { "" },
                json_string(d.class.label()),
                json_string(d.kind.label()),
                json_string(&d.path),
                json_string(&d.detail)
            );
        }
        let _ = writeln!(out, "]}}{}", if i + 1 < run.files.len() { "," } else { "" });
    }
    out.push_str("  ]\n}\n");
    out
}

const DIFFERENCES_SHOWN: usize = 25;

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
        escape_html(check.reason())
    )
}

/// The report page, in the style of the parity report: summary, then failing files
/// with their differences and images, then every file.
pub fn to_html(run: &Run) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Diagrove round-trip report</title>\n<style>\n",
    );
    out.push_str(STYLE);
    let _ = writeln!(
        out,
        "</style></head><body>\n<h1>Diagrove round-trip report</h1>\n<p>{} of {} files pass every check that ran. Converter: <code>{}</code>. Definitions: docs/specs/12-evals.md.</p>",
        run.clean(),
        run.files.len(),
        escape_html(&run.converter)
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
        "<p>XML differences: {} in data draw.io reads (core), in {} file(s); {} in data it ignores (passthrough), in {} file(s). {} file(s) could not be converted.</p>",
        run.differences(Class::Core),
        run.files_with(Class::Core),
        run.differences(Class::Passthrough),
        run.files_with(Class::Passthrough),
        run.convert_failures()
    );

    let failing: Vec<&FileResult> = run.files.iter().filter(|f| !f.clean()).collect();
    if !failing.is_empty() {
        out.push_str("<h2>Failing files</h2>\n");
    }
    for f in failing {
        let _ = writeln!(
            out,
            "<div class=\"case\"><h3>{} <span class=\"fail\">fail</span></h3>",
            escape_html(&f.name)
        );
        out.push_str("<ul>");
        if f.converted.failed() {
            let _ = write!(
                out,
                "<li>convert: {}</li>",
                escape_html(f.converted.reason())
            );
        }
        for (name, check) in f.checks() {
            if check.failed() {
                let _ = write!(out, "<li>{name}: {}</li>", escape_html(check.reason()));
            }
        }
        out.push_str("</ul>\n");
        if !f.differences.is_empty() {
            out.push_str(
                "<table><tr><th>Class</th><th>Difference</th><th>Where</th><th>Detail</th></tr>\n",
            );
            for d in f.differences.iter().take(DIFFERENCES_SHOWN) {
                let _ = writeln!(
                    out,
                    "<tr><td>{}</td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                    d.class.label(),
                    d.kind.label(),
                    escape_html(&d.path),
                    escape_html(&d.detail)
                );
            }
            out.push_str("</table>\n");
            if f.differences.len() > DIFFERENCES_SHOWN {
                let _ = writeln!(
                    out,
                    "<p class=\"note\">and {} more.</p>",
                    f.differences.len() - DIFFERENCES_SHOWN
                );
            }
        }
        for m in &f.mismatches {
            let _ = writeln!(
                out,
                "<p>draw.io, page {}: {}</p><div class=\"imgs\">",
                m.page,
                escape_html(&m.reason)
            );
            for (image, caption) in [(&m.original, "original"), (&m.converted, "converted")] {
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

    out.push_str("<h2>Every file</h2>\n<p class=\"note\">Hover over a cell for the reason. Respelled numbers are coordinates written differently that denote the same number; they are allowed.</p>\n<table><tr><th>File</th><th class=\"n\">Pages</th><th>xml</th><th>drawio</th><th>diagrove</th><th>idempotent</th><th class=\"n\">Core</th><th class=\"n\">Passthrough</th><th class=\"n\">Respelled numbers</th></tr>\n");
    for f in &run.files {
        let _ = writeln!(
            out,
            "<tr><td>{}</td><td class=\"n\">{}</td>{}{}{}{}<td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape_html(&f.name),
            f.pages,
            cell(&f.xml),
            cell(&f.drawio),
            cell(&f.diagrove),
            cell(&f.idempotent),
            f.count(Class::Core),
            f.count(Class::Passthrough),
            f.respelled_numbers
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

/// How the checks respond to one seeded rewrite, over the files it applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detection {
    pub name: &'static str,
    pub what: &'static str,
    /// Files the rewrite changes.
    pub applies: usize,
    pub xml: Tally,
    pub drawio: Tally,
    pub diagrove: Tally,
    /// Files the XML check did not flag.
    pub missed: Vec<String>,
}

/// Runs every rewrite of `rewrites` as a converter over the files it applies to.
/// Files a rewrite does not change are left out of its row. With `sample`, at most
/// that many of the files a rewrite applies to are used, spread evenly over them;
/// this keeps a run with draw.io renders short.
pub fn detect(
    corpus: &Path,
    files: &[PathBuf],
    out: &Path,
    rewrites: &[seeded::Rewrite],
    sample: Option<usize>,
    render: Option<Render<'_>>,
    reference: Option<ReferenceRender<'_>>,
) -> io::Result<Vec<Detection>> {
    let mut rows = Vec::new();
    for rewrite in rewrites {
        let mut applicable = Vec::new();
        for file in files {
            if rewrite.apply(&fs::read(file)?).is_some() {
                applicable.push(file.clone());
            }
        }
        if let Some(limit) = sample.filter(|&n| n > 0 && n < applicable.len()) {
            let all = std::mem::take(&mut applicable);
            applicable = (0..limit)
                .map(|i| all[i * all.len() / limit].clone())
                .collect();
        }
        let converter = FnConverter {
            name: rewrite.name.to_owned(),
            function: |bytes: &[u8]| Ok(rewrite.apply(bytes).unwrap_or_else(|| bytes.to_vec())),
        };
        let options = Options {
            converter: &converter,
            render,
            reference,
        };
        let run = run(corpus, &applicable, &out.join(rewrite.name), &options)?;
        rows.push(Detection {
            name: rewrite.name,
            what: rewrite.what,
            applies: applicable.len(),
            xml: run.tally("xml"),
            drawio: run.tally("drawio"),
            diagrove: run.tally("diagrove"),
            missed: run
                .files
                .iter()
                .filter(|f| !f.xml.failed())
                .map(|f| f.name.clone())
                .collect(),
        });
    }
    Ok(rows)
}

/// The detection table as text: for each rewrite, the files it applies to and how
/// many of them each check flags.
pub fn detection_table(rows: &[Detection]) -> String {
    let width = rows.iter().map(|r| r.name.len()).max().unwrap_or(4).max(4);
    let flagged = |t: &Tally| {
        if t.measured() == 0 {
            "-".to_owned()
        } else {
            format!("{} / {}", t.fail, t.measured())
        }
    };
    let mut out = format!(
        "{:width$}  files  xml flags  drawio flags  diagrove flags\n",
        "rewrite"
    );
    for r in rows {
        let _ = writeln!(
            out,
            "{:width$}  {:5}  {:>9}  {:>12}  {:>13}",
            r.name,
            r.applies,
            flagged(&r.xml),
            flagged(&r.drawio),
            flagged(&r.diagrove)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<mxfile host="t"><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value=" x " style="html=1" vertex="1" parent="1" extra="1"><mxGeometry x="1.5" width="10" height="10" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

    fn corpus(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("diagrove-roundtrip-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("in/sub")).unwrap();
        fs::write(dir.join("in/a.drawio"), FILE).unwrap();
        fs::write(
            dir.join("in/sub/b.drawio"),
            FILE.replace(" extra=\"1\"", ""),
        )
        .unwrap();
        dir
    }

    fn run_with(dir: &Path, converter: &dyn Converter) -> Run {
        let files = find(&dir.join("in")).unwrap();
        let options = Options {
            converter,
            render: None,
            reference: None,
        };
        run(&dir.join("in"), &files, &dir.join("out"), &options).unwrap()
    }

    #[test]
    fn identity_passes_and_a_lossy_function_is_flagged() {
        let dir = corpus("fn");
        let identity = FnConverter {
            name: "identity".into(),
            function: |b: &[u8]| Ok(b.to_vec()),
        };
        let clean = run_with(&dir, &identity);
        assert_eq!(clean.files.len(), 2);
        assert_eq!(clean.clean(), 2);
        assert_eq!(clean.tally("xml").pass, 2);
        assert_eq!(clean.tally("idempotent").pass, 2);
        assert_eq!(clean.tally("drawio").not_run, 2);

        let lossy = FnConverter {
            name: "drop extra".into(),
            function: |b: &[u8]| {
                Ok(String::from_utf8_lossy(b)
                    .replace(" extra=\"1\"", "")
                    .into_bytes())
            },
        };
        let run = run_with(&dir, &lossy);
        assert_eq!(
            run.tally("xml"),
            Tally {
                pass: 1,
                fail: 1,
                not_run: 0
            }
        );
        assert_eq!(run.differences(Class::Passthrough), 1);
        assert_eq!(run.differences(Class::Core), 0);
        assert!(to_table(&run).contains("a.drawio"));
        assert!(to_json(&run).contains("\"attribute missing\""));
        assert!(to_html(&run).contains("Failing files"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_converter_that_grows_its_output_is_not_idempotent() {
        let dir = corpus("grow");
        let grows = FnConverter {
            name: "grows".into(),
            function: |b: &[u8]| Ok([b, b"\n"].concat()),
        };
        let run = run_with(&dir, &grows);
        assert_eq!(run.tally("xml").pass, 2);
        assert_eq!(run.tally("idempotent").fail, 2);
        assert_eq!(run.clean(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn command_converters_run_fail_and_time_out() {
        let dir = corpus("cmd");
        let copy = CommandConverter::parse("cp {in} {out}", Duration::from_secs(10)).unwrap();
        assert_eq!(run_with(&dir, &copy).clean(), 2);

        let failing = CommandConverter::parse("false", Duration::from_secs(10)).unwrap();
        assert_eq!(failing.describe(), "false {in} -o {out}");
        let run = run_with(&dir, &failing);
        assert_eq!(run.convert_failures(), 2);
        assert_eq!(run.tally("xml").fail, 2);

        let slow = CommandConverter::from_args(
            vec!["sleep".into(), "5".into()],
            Duration::from_millis(100),
        );
        let run = run_with(&dir, &slow);
        assert!(run.files[0].converted.reason().contains("did not finish"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_diagrove_render_that_changes_is_flagged() {
        let dir = corpus("render");
        let lossy = FnConverter {
            name: "trim".into(),
            function: |b: &[u8]| Ok(String::from_utf8_lossy(b).replace(" x ", "x").into_bytes()),
        };
        // A stand-in renderer whose output is the file's label.
        let render = |path: &Path| -> Result<Vec<Result<Vec<u8>, String>>, String> {
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            let at = text.find("value=\"").ok_or("no label")?;
            Ok(vec![Ok(text.as_bytes()[at..at + 12].to_vec())])
        };
        let files = find(&dir.join("in")).unwrap();
        let options = Options {
            converter: &lossy,
            render: Some(&render),
            reference: None,
        };
        let run = run(&dir.join("in"), &files, &dir.join("out"), &options).unwrap();
        assert_eq!(run.tally("diagrove").fail, 2);
        let _ = fs::remove_dir_all(dir);
    }
}
