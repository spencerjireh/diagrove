//! Running the cases and holding what `diagrove` did to what the contract asks.

use crate::check;
use crate::drive::{Driver, Ran};
use crate::model::Converted;
use crate::suite;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// How long one command may take, unless `--time-limit` says otherwise. The contract
/// says no input makes the command run without end; the largest inputs here (300 MiB
/// after decompression, 20 000 elements) take a correct implementation about a second.
pub const TIME_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct Area {
    pub key: &'static str,
    /// The row of 12-evals: X1, X3, X4 or X5.
    pub group: &'static str,
    pub title: &'static str,
    /// The part of the contract the area's cases stand on.
    pub cite: &'static str,
}

pub const AREAS: &[Area] = &[
    Area { key: "command", group: "X1", title: "Command", cite: "07 Command: exit codes, where the file goes, standard output and error, the same bytes twice, one inline page" },
    Area { key: "forms", group: "X1", title: "Input forms", cite: "07 Input: PNG, SVG and JSON by content, the envelope, what is unreadable, the three forms give the same output" },
    Area { key: "elements", group: "X1", title: "Elements read", cite: "07 Elements read: no id, deleted, duplicate id, unknown type, defaults, wrong-typed members, numbers above 1e9" },
    Area { key: "shapes", group: "X1", title: "Shapes", cite: "07 What each element becomes: the table, the corner radius, the ellipse arc, geometry and negative sizes" },
    Area { key: "style", group: "X1", title: "Style keys", cite: "07 Style keys: colours, numbers, fill style, dash keys, sketch keys, opacity, rotation, as exact sets" },
    Area { key: "text", group: "X1", title: "Text", cite: "07 Text: bound and standalone texts, the font table, labels as HTML" },
    Area { key: "edges", group: "X1", title: "Edges", cite: "07 Edges: points and their turn, one point and none, curved, freedraw width, arrowheads, bindings, the fill of a line" },
    Area { key: "images", group: "X1", title: "Images", cite: "07 Images: the data URL, flips, the crop note" },
    Area { key: "frames", group: "X1", title: "Frames and groups", cite: "07 Frames and groups: the frame's style, outermost groups, the group box, parents, relative geometry" },
    Area { key: "order", group: "X1", title: "Order, IDs, attributes, page", cite: "07 Order and IDs: places, parent first, x1.., excalidrawId, excalidrawSeed, link, page name and background" },
    Area { key: "notes", group: "X1", title: "Notes", cite: "07 Notes: wording, scene order, the order within one element, a left-out element has one line" },
    Area { key: "holds", group: "X1", title: "What holds", cite: "07 What holds: one cell, label or left-out line per kept element; `info` accepts the file and `convert` of it succeeds" },
    Area { key: "robust", group: "X3", title: "Hostile input", cite: "07 Command: any input ends with exit 0 or 1; no input makes the command crash or run without end" },
    Area { key: "out-command", group: "X4", title: "Export: command", cite: "07 export, Command: --page, where the scene goes, exit codes, one line on failure, the same bytes twice" },
    Area { key: "out-cells", group: "X4", title: "Export: what is exported", cite: "07 export, What is exported: hidden cells, the nine rules for a shape, geometry made absolute" },
    Area { key: "out-members", group: "X4", title: "Export: members", cite: "07 export, The scene and Members of every element: numbers, colours, fill, stroke, roughness, opacity, roundness, seed, link, angle" },
    Area { key: "out-text", group: "X4", title: "Export: text", cite: "07 export, Text: the text of a label, bound texts, the members and the box of a text element" },
    Area { key: "out-edges", group: "X4", title: "Export: edges", cite: "07 export, Edges: the path, attached ends, arrowheads, bindings, roundness, the notes of an edge" },
    Area { key: "out-images", group: "X4", title: "Export: images", cite: "07 export, Images: the image element and its entry in files; an image that is not embedded" },
    Area { key: "out-drawn", group: "X4", title: "Export: shapes as images", cite: "07 export, fourth round: which shapes are drawn shapes, the picture, the image element and its entry in files, notes, edges, groups, the same bytes twice" },
    Area { key: "out-groups", group: "X4", title: "Export: groups and frames", cite: "07 export, Groups and frames: groupIds nearest first, a group that gives an element, frameId, the frame's members" },
    Area { key: "out-order", group: "X4", title: "Export: order, ids, scene", cite: "07 export, Order and IDs and The scene: document order, frames after their elements, ids and their suffixes, type, version, source, appState, files" },
    Area { key: "out-notes", group: "X4", title: "Export: notes", cite: "07 export, Notes: wording, the cell's ID, document order, the order within one cell, a left-out cell has one line" },
    Area { key: "out-holds", group: "X4", title: "Export: what holds", cite: "07 export, What holds: every cell gives one element, a group id only, or a left-out line" },
    Area { key: "out-robust", group: "X4", title: "Export: hostile input", cite: "07 export, Command: any input ends with exit 0 or 1; no input makes the command crash or run without end" },
    Area { key: "trip-scene", group: "X5", title: "Round trip from Excalidraw", cite: "07 export, What holds: the export of the import of a scene has every element with the members named" },
    Area { key: "trip-page", group: "X5", title: "Round trip to Excalidraw", cite: "07 export, What holds: importing the export of a page and exporting again gives the same elements" },
    Area { key: "trip-drawn", group: "X5", title: "Round trip of shapes as images", cite: "07 export, fourth round, What holds: a drawn shape comes back with its id, box, angle and files entry and without its note; the import accepts the export" },
    Area { key: "trip-refs", group: "X5", title: "References and reading back", cite: "07 export, What holds: ids are unique, every reference names an element or file, from-excalidraw accepts the output" },
];

/// Whether an area is the one named, or lies in the row named.
pub fn area_matches(key: &str, only: &str) -> bool {
    AREAS
        .iter()
        .any(|a| a.key == key && (a.key == only || a.group == only))
}

pub fn area(key: &str) -> &'static Area {
    AREAS.iter().find(|a| a.key == key).unwrap_or(&AREAS[0])
}

pub enum Input {
    Bytes(Vec<u8>),
    /// Made when the case runs: inputs too large to keep for every case list.
    Make(Box<dyn Fn() -> Vec<u8> + Send + Sync>),
    /// The file does not exist.
    Missing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// With `-o`: the file is written, standard output is empty.
    File,
    /// Without `-o`: the file is on standard output.
    Stdout,
    /// With and without `-o`: the same bytes.
    Both,
    /// Twice: the same bytes.
    Twice,
}

pub enum Check {
    /// Exit 0, and the file and the notes as expected.
    Expect { want: Converted, mode: Mode },
    /// Exit 1, nothing on standard output, one line on standard error, no file.
    Unreadable { with_o: bool },
    /// As `Expect`, and byte for byte what the plain JSON form gives.
    SameAs { plain: Vec<u8>, want: Converted },
    /// One cell, label or left-out line per kept element; `info` and `convert` accept the file.
    Holds(Value),
    /// Exit 0 or 1 within the time limit, and a clean ending either way.
    Robust,
    /// A case of `to-excalidraw` (rows X4 and X5).
    Export(crate::xjudge::XCheck),
}

pub struct Case {
    pub area: &'static Area,
    pub name: String,
    /// The input file's name.
    pub file: String,
    pub input: Input,
    pub check: Check,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Pass,
    Fail(String),
}

#[derive(Clone, Debug)]
pub struct CaseResult {
    pub area: &'static Area,
    pub case: String,
    pub outcome: Outcome,
    /// Where the case's input and output are.
    pub dir: PathBuf,
}

impl CaseResult {
    pub fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Fail(_))
    }

    pub fn name(&self) -> String {
        format!("{}/{}", self.area.key, self.case)
    }
}

pub struct Options {
    pub corpus: PathBuf,
    pub driver: Driver,
    pub out: PathBuf,
    /// An area, a row (X1, X3, X4, X5) or part of a case's name.
    pub only: Option<String>,
    pub jobs: usize,
    pub stop_at_failure: bool,
    /// A tenth of the generated cases and smaller large inputs: for the crate's tests.
    pub quick: bool,
}

/// The cases a run judges.
pub fn cases(corpus: &Path, only: Option<&str>, quick: bool) -> Result<Vec<Case>, String> {
    let mut out = Vec::new();
    let whole = |a: &Area| match only {
        None => true,
        Some(o) => a.key == o || a.group == o,
    };
    let names_area = only.is_some_and(|o| AREAS.iter().any(|a| a.key == o || a.group == o));
    for a in AREAS {
        if names_area && !whole(a) {
            continue;
        }
        let mut of = if matches!(a.group, "X4" | "X5") {
            crate::xsuite::cases(a, corpus, quick)?
        } else {
            suite::cases(a, corpus, quick)?
        };
        if let (Some(o), false) = (only, names_area) {
            of.retain(|c| format!("{}/{}", c.area.key, c.name).contains(o));
        }
        out.extend(of);
    }
    Ok(out)
}

fn one_line(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr);
    let body = text.strip_suffix('\n').unwrap_or(&text);
    let body = body.strip_suffix('\r').unwrap_or(body);
    !body.trim().is_empty() && !body.contains('\n')
}

/// Exit 1 as the contract says it: nothing written anywhere but one line.
pub(crate) fn clean_failure(ran: &Ran, output: Option<&Path>) -> Result<(), String> {
    if ran.status != Some(1) {
        return Err(format!("{}, expected exit status 1", ran.describe()));
    }
    if !ran.stdout.is_empty() {
        return Err(format!(
            "exit 1 with {} bytes on standard output",
            ran.stdout.len()
        ));
    }
    if !one_line(&ran.stderr) {
        return Err(format!(
            "exit 1 with {} lines on standard error, not one",
            String::from_utf8_lossy(&ran.stderr).lines().count()
        ));
    }
    if output.is_some_and(Path::exists) {
        return Err("exit 1 and an output file was written".to_owned());
    }
    Ok(())
}

/// Exit 0 with the file where the mode says; gives the file's bytes.
fn written(
    driver: &Driver,
    input: &Path,
    output: &Path,
    with_o: bool,
) -> Result<(Vec<u8>, Ran), String> {
    let _ = std::fs::remove_file(output);
    let ran = driver.from_excalidraw(input, with_o.then_some(output))?;
    if ran.status != Some(0) {
        return Err(format!("{}, expected exit status 0", ran.describe()));
    }
    if with_o {
        if !ran.stdout.is_empty() {
            return Err(format!(
                "{} bytes on standard output with -o",
                ran.stdout.len()
            ));
        }
        let bytes = std::fs::read(output).map_err(|_| "exit 0 and no output file".to_owned())?;
        Ok((bytes, ran))
    } else {
        if output.exists() {
            return Err("a file was written without -o".to_owned());
        }
        Ok((ran.stdout.clone(), ran))
    }
}

fn expect(
    driver: &Driver,
    input: &Path,
    output: &Path,
    want: &Converted,
    mode: Mode,
) -> Result<Vec<u8>, String> {
    let (bytes, ran) = written(driver, input, output, mode != Mode::Stdout)?;
    let page = check::read(&bytes)?;
    check::same_page(&want.page, &page)?;
    check::same_notes(&want.notes, &ran.stderr)?;
    match mode {
        Mode::File | Mode::Stdout => {}
        Mode::Both => {
            let (printed, again) = written(driver, input, output, false)?;
            if printed != bytes {
                return Err("standard output without -o is not the file -o writes".to_owned());
            }
            if again.stderr != ran.stderr {
                return Err("the notes differ with and without -o".to_owned());
            }
        }
        Mode::Twice => {
            let (second, again) = written(driver, input, output, true)?;
            if second != bytes {
                return Err("a second run wrote other bytes".to_owned());
            }
            if again.stderr != ran.stderr {
                return Err("a second run wrote other notes".to_owned());
            }
        }
    }
    Ok(bytes)
}

fn note_form(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// An id as `excalidrawId` holds it.
fn attribute_form(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// "What holds", from the scene alone, without the judge's model.
fn holds(
    driver: &Driver,
    dir: &Path,
    input: &Path,
    output: &Path,
    scene: &Value,
) -> Result<(), String> {
    let (bytes, ran) = written(driver, input, output, true)?;
    let page = check::read(&bytes)?;
    let stderr = String::from_utf8_lossy(&ran.stderr).into_owned();
    let lines: Vec<&str> = stderr.lines().collect();
    for l in &lines {
        if !l.starts_with("left out ") && !l.starts_with("approximated ") {
            return Err(format!("a line on standard error that is no note: {l:?}"));
        }
    }
    let elements = scene
        .get("elements")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // Per id (in the form notes write it): how many elements are kept, and whether one
    // of them is a text that names a container.
    let mut kept: HashMap<String, (usize, bool, String)> = HashMap::new();
    for (n, e) in elements.iter().enumerate() {
        let id = e
            .as_object()
            .and_then(|m| m.get("id"))
            .and_then(Value::as_str);
        let Some(id) = id else {
            let line = format!("left out element {}: no id", n + 1);
            let count = lines.iter().filter(|l| **l == line).count();
            if count != 1 {
                return Err(format!("{count} lines {line:?}, expected one"));
            }
            continue;
        };
        if e.get("isDeleted") == Some(&Value::Bool(true)) {
            continue;
        }
        let entry = kept.entry(attribute_form(id)).or_default();
        entry.2 = note_form(id);
        entry.0 += 1;
        entry.1 |= e.get("type").and_then(Value::as_str) == Some("text")
            && e.get("containerId").is_some_and(Value::is_string);
    }
    let mut cells: HashMap<String, usize> = HashMap::new();
    let mut ids: HashSet<&str> = HashSet::from(["0", "1"]);
    for c in &page.cells {
        if !ids.insert(&c.id) {
            return Err(format!("the cell ID {} is used twice", c.id));
        }
        if let Some((_, id)) = c.attrs.iter().find(|(k, _)| k == "excalidrawId") {
            *cells.entry(id.clone()).or_default() += 1;
        }
    }
    for c in &page.cells {
        for (what, v) in [
            ("parent", &c.parent),
            ("source", &c.source),
            ("target", &c.target),
        ] {
            if let Some(v) = v {
                if !ids.contains(v.as_str()) {
                    return Err(format!("the {what} of cell {} names no cell: {v}", c.id));
                }
            }
        }
    }
    for id in cells.keys() {
        if !kept.contains_key(id) {
            return Err(format!(
                "a cell for {id:?}, which is no kept element of the scene"
            ));
        }
    }
    for (id, (count, may_be_label, noted)) in &kept {
        let c = cells.get(id).copied().unwrap_or(0);
        let prefix = format!("left out {noted}: ");
        let l = lines.iter().filter(|l| l.starts_with(&prefix)).count();
        if c > 1 {
            return Err(format!("{c} cells for the element {id:?}"));
        }
        let accounted = c + l;
        if accounted == *count || (*may_be_label && accounted + 1 == *count) {
            continue;
        }
        return Err(format!(
            "the id {id:?} has {count} kept element(s), and gives {c} cell(s) and {l} left-out line(s)"
        ));
    }
    let info = driver.info(output)?;
    if info.status != Some(0) {
        return Err(format!(
            "`diagrove info` of the written file: {}",
            info.describe()
        ));
    }
    let again = dir.join("converted.drawio");
    let _ = std::fs::remove_file(&again);
    let convert = driver.convert(output, &again)?;
    if convert.status != Some(0) {
        return Err(format!(
            "`diagrove convert` of the written file: {}",
            convert.describe()
        ));
    }
    if std::fs::metadata(&again).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err("`diagrove convert` wrote nothing".to_owned());
    }
    Ok(())
}

fn robust(driver: &Driver, input: &Path, output: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(output);
    let ran = driver.from_excalidraw(input, Some(output))?;
    match ran.status {
        Some(1) => clean_failure(&ran, Some(output)),
        Some(0) => {
            if !ran.stdout.is_empty() {
                return Err("exit 0 with standard output, with -o".to_owned());
            }
            let written =
                std::fs::read(output).map_err(|_| "exit 0 and no output file".to_owned())?;
            let stderr = String::from_utf8_lossy(&ran.stderr);
            if let Some(l) = stderr
                .lines()
                .find(|l| !l.starts_with("left out ") && !l.starts_with("approximated "))
            {
                return Err(format!(
                    "exit 0 with a line on standard error that is no note: {l:?}"
                ));
            }
            check::read(&written).map_err(|e| format!("exit 0 and {e}"))?;
            Ok(())
        }
        _ => Err(format!("{}, expected exit status 0 or 1", ran.describe())),
    }
}

fn judge(case: &Case, driver: &Driver, dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let input = dir.join(&case.file);
    let made;
    let bytes: Option<&[u8]> = match &case.input {
        Input::Bytes(b) => Some(b),
        Input::Make(f) => {
            made = f();
            Some(&made)
        }
        Input::Missing => None,
    };
    if let Some(b) = bytes {
        std::fs::write(&input, b).map_err(|e| format!("{}: {e}", input.display()))?;
    }
    let output = dir.join("out.drawio");
    match &case.check {
        Check::Expect { want, mode } => expect(driver, &input, &output, want, *mode).map(|_| ()),
        Check::Unreadable { with_o } => {
            let ran = driver.from_excalidraw(&input, with_o.then_some(output.as_path()))?;
            clean_failure(&ran, Some(&output))
        }
        Check::SameAs { plain, want } => {
            let bytes = expect(driver, &input, &output, want, Mode::File)?;
            let plain_in = dir.join("plain.excalidraw");
            std::fs::write(&plain_in, plain).map_err(|e| e.to_string())?;
            let plain_out = dir.join("plain.drawio");
            let (plain_bytes, plain_ran) = written(driver, &plain_in, &plain_out, true)
                .map_err(|e| format!("the plain JSON form of the same scene: {e}"))?;
            check::same_notes(&want.notes, &plain_ran.stderr)
                .map_err(|e| format!("the plain JSON form of the same scene: {e}"))?;
            if plain_bytes != bytes {
                return Err(
                    "the file differs from what the plain JSON form of the same scene gives"
                        .to_owned(),
                );
            }
            Ok(())
        }
        Check::Holds(scene) => holds(driver, dir, &input, &output, scene),
        Check::Robust => robust(driver, &input, &output),
        Check::Export(check) => crate::xjudge::judge(check, driver, dir, &input),
    }
}

fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Judges every case of the run; results in the order of the cases.
pub fn run(opts: &Options) -> Result<Vec<CaseResult>, String> {
    let cases = cases(&opts.corpus, opts.only.as_deref(), opts.quick)?;
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let results: Mutex<Vec<(usize, CaseResult)>> = Mutex::new(Vec::new());
    let error: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..opts.jobs.max(1) {
            scope.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(case) = cases.get(i) else { return };
                let dir = opts
                    .out
                    .join("work")
                    .join(case.area.key)
                    .join(safe(&case.name));
                let outcome = match judge(case, &opts.driver, &dir) {
                    Ok(()) => Outcome::Pass,
                    Err(e) if e.starts_with("cannot run ") => {
                        if let Ok(mut slot) = error.lock() {
                            *slot = Some(e);
                        }
                        stop.store(true, Ordering::Relaxed);
                        return;
                    }
                    Err(e) => Outcome::Fail(e),
                };
                let failed = matches!(outcome, Outcome::Fail(_));
                if !failed {
                    // Only what failed is kept for reading.
                    let _ = std::fs::remove_dir_all(&dir);
                } else if let Ok(meta) = std::fs::metadata(dir.join(&case.file)) {
                    if meta.len() > 4 * 1024 * 1024 {
                        let _ = std::fs::remove_file(dir.join(&case.file));
                    }
                }
                if let Ok(mut r) = results.lock() {
                    r.push((
                        i,
                        CaseResult {
                            area: case.area,
                            case: case.name.clone(),
                            outcome,
                            dir,
                        },
                    ));
                }
                if failed && opts.stop_at_failure {
                    stop.store(true, Ordering::Relaxed);
                }
            });
        }
    });
    if let Some(e) = error.into_inner().ok().flatten() {
        return Err(e);
    }
    let mut results = results.into_inner().unwrap_or_default();
    results.sort_by_key(|(i, _)| *i);
    Ok(results.into_iter().map(|(_, r)| r).collect())
}
