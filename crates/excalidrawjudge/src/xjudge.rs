//! Judging `diagrove to-excalidraw`: what it wrote, printed and exited with, held to
//! 07 "Contract (M6, third round): export".

use crate::drive::{Driver, Ran};
use crate::judge::{clean_failure, Mode};
use crate::xcheck;
use crate::xmodel::Exported;
use crate::xpage::XPage;
use crate::xtrip;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub enum XCheck {
    /// Exit 0, and the scene and the notes as expected.
    Expect {
        want: Box<Exported>,
        page: Option<String>,
        mode: Mode,
    },
    /// As `Expect` with any one of these: the contract leaves open which.
    ExpectAny { wants: Vec<Exported>, mode: Mode },
    /// Exit 1, nothing on standard output, one line on standard error, no file.
    Fails { page: Option<String>, with_o: bool },
    /// Every cell gives one element, a group id only, or a left-out line.
    Holds(Box<XPage>),
    /// Exit 0 or 1 within the time limit, and a clean ending either way.
    Robust { page: Option<String> },
    /// The input is a scene: imported, then exported, and held to the first
    /// round-trip rule.
    TripScene(Box<Value>),
    /// The input is a page: exported, imported and exported again, and held to the
    /// second round-trip rule. `least`: the elements the first export has at least,
    /// so that an empty scene does not pass.
    TripPage { least: usize, known: xtrip::Known },
    /// The export (of the page, or of the import of the scene) has unique ids and no
    /// dangling reference, and `from-excalidraw` accepts it.
    Refs { scene: bool, least: usize },
}

/// Exit 0 with the scene where the mode says; gives the scene's bytes.
fn written(
    driver: &Driver,
    input: &Path,
    page: Option<&str>,
    output: &Path,
    with_o: bool,
) -> Result<(Vec<u8>, Ran), String> {
    let _ = std::fs::remove_file(output);
    let ran = driver.to_excalidraw(input, page, with_o.then_some(output))?;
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
    page: Option<&str>,
    output: &Path,
    wants: &[&Exported],
    mode: Mode,
) -> Result<(), String> {
    let (bytes, ran) = written(driver, input, page, output, mode != Mode::Stdout)?;
    let scene = xcheck::read(&bytes)?;
    let mut first = None;
    for want in wants {
        let held = xcheck::same_scene(want, &scene)
            .and_then(|()| xcheck::references(&scene))
            .and_then(|()| xcheck::same_notes(&want.wanted, &ran.stderr));
        match held {
            Ok(()) => {
                first = None;
                break;
            }
            Err(e) => first = first.or(Some(e)),
        }
    }
    if let Some(e) = first {
        return Err(e);
    }
    match mode {
        Mode::File | Mode::Stdout => {}
        Mode::Both => {
            let (printed, again) = written(driver, input, page, output, false)?;
            if printed != bytes {
                return Err("standard output without -o is not the file -o writes".to_owned());
            }
            if again.stderr != ran.stderr {
                return Err("the notes differ with and without -o".to_owned());
            }
        }
        Mode::Twice => {
            let (second, again) = written(driver, input, page, output, true)?;
            if second != bytes {
                return Err("a second run wrote other bytes".to_owned());
            }
            if again.stderr != ran.stderr {
                return Err("a second run wrote other notes".to_owned());
            }
        }
    }
    Ok(())
}

fn note_lines(stderr: &[u8]) -> Result<Vec<String>, String> {
    let text = String::from_utf8_lossy(stderr).into_owned();
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if let Some(l) = lines
        .iter()
        .find(|l| !l.starts_with("left out ") && !l.starts_with("approximated "))
    {
        return Err(format!("a line on standard error that is no note: {l:?}"));
    }
    Ok(lines)
}

fn natural(c: &crate::xpage::XCell) -> &str {
    match c.attr("excalidrawId") {
        Some(e) if !e.is_empty() => e,
        _ => &c.id,
    }
}

/// "What holds", first bullet, from the page alone, without the judge's model. The
/// pages it is given have ids that no rule has to change.
fn holds(driver: &Driver, input: &Path, output: &Path, page: &XPage) -> Result<(), String> {
    let (bytes, ran) = written(driver, input, None, output, true)?;
    let scene = xcheck::read(&bytes)?;
    let lines = note_lines(&ran.stderr)?;
    let els = xcheck::elements(&scene);
    let by_id: HashMap<&str, &crate::xpage::XCell> =
        page.cells.iter().map(|c| (c.id.as_str(), c)).collect();
    // Dropped: hidden, below a hidden cell, below a label cell of an edge, or neither
    // a shape nor an edge.
    let mut live: Vec<&crate::xpage::XCell> = Vec::new();
    let mut dead: Vec<&crate::xpage::XCell> = Vec::new();
    for c in &page.cells {
        let mut depth = 0;
        let mut dropped = !c.visible;
        let mut at = c;
        // The cell and its ancestors, the cell first.
        let mut chain = vec![c];
        while let Some(p) = at.parent.as_deref().and_then(|p| by_id.get(p)) {
            depth += 1;
            if !p.visible || is_label_cell(p, &by_id) {
                dropped = true;
            }
            at = p;
            chain.push(p);
            if depth > 64 {
                break;
            }
        }
        if depth < 2 {
            continue;
        }
        // Below the layer, a cell that is neither a shape nor an edge is dropped with
        // everything below it.
        if chain[..depth - 1].iter().any(|k| !k.vertex && !k.edge) {
            dropped = true;
        }
        if dropped {
            dead.push(c);
        } else {
            live.push(c);
        }
    }
    let count = |id: &str| {
        els.iter()
            .filter(|e| e.get("id").and_then(Value::as_str) == Some(id))
            .count()
    };
    let left = |id: &str| {
        let prefix = format!("left out {id}: ");
        lines.iter().filter(|l| l.starts_with(&prefix)).count()
    };
    let noted = |id: &str| {
        lines.iter().any(|l| {
            l.starts_with(&format!("left out {id}: "))
                || l.starts_with(&format!("approximated {id}: "))
        })
    };
    let mut from: HashSet<String> = HashSet::new();
    for c in &live {
        let (n, l) = (count(natural(c)), left(&c.id));
        let group_cell = c.vertex && c.style.split(';').any(|t| t == "group");
        match (n, l) {
            (1, 0) => {
                if group_cell {
                    return Err(format!("the group cell {:?} gives an element", c.id));
                }
                from.insert(natural(c).to_owned());
                from.insert(format!("{}-label", natural(c)));
            }
            (0, 1) => {}
            (0, 0) if group_cell => {}
            _ => {
                return Err(format!(
                    "the cell {:?} gives {n} element(s) and {l} left-out line(s)",
                    c.id
                ))
            }
        }
    }
    for c in &dead {
        if count(natural(c)) > 0 || noted(&c.id) {
            return Err(format!(
                "the dropped cell {:?} gives an element or a note",
                c.id
            ));
        }
    }
    for e in &els {
        let id = e.get("id").and_then(Value::as_str).unwrap_or_default();
        if !from.contains(id) {
            return Err(format!("the element {id:?} comes from no cell of the page"));
        }
    }
    for l in &lines {
        let rest = l
            .strip_prefix("left out ")
            .or_else(|| l.strip_prefix("approximated "))
            .unwrap_or_default();
        if !live
            .iter()
            .any(|c| rest.starts_with(&format!("{}: ", c.id)))
        {
            return Err(format!("a note for no cell of the page: {l:?}"));
        }
    }
    Ok(())
}

fn is_label_cell(c: &crate::xpage::XCell, by_id: &HashMap<&str, &crate::xpage::XCell>) -> bool {
    c.vertex
        && c.parent
            .as_deref()
            .and_then(|p| by_id.get(p))
            .is_some_and(|p| p.edge)
}

fn robust(driver: &Driver, input: &Path, page: Option<&str>, output: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(output);
    let ran = driver.to_excalidraw(input, page, Some(output))?;
    match ran.status {
        Some(1) => clean_failure(&ran, Some(output)),
        Some(0) => {
            if !ran.stdout.is_empty() {
                return Err("exit 0 with standard output, with -o".to_owned());
            }
            let bytes =
                std::fs::read(output).map_err(|_| "exit 0 and no output file".to_owned())?;
            note_lines(&ran.stderr).map_err(|e| format!("exit 0 with {e}"))?;
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| "exit 0 and the scene is not UTF-8".to_owned())?;
            let scene: Value = serde_json::from_str(text)
                .map_err(|e| format!("exit 0 and the scene is not JSON: {e}"))?;
            if !scene.get("elements").is_some_and(Value::is_array) {
                return Err("exit 0 and the scene has no array `elements`".to_owned());
            }
            xcheck::references(&scene).map_err(|e| format!("exit 0 and {e}"))
        }
        _ => Err(format!("{}, expected exit status 0 or 1", ran.describe())),
    }
}

/// `from-excalidraw <scene> -o <page>`: exit 0 and a file.
fn imported(driver: &Driver, scene: &Path, page: &Path, what: &str) -> Result<(), String> {
    let _ = std::fs::remove_file(page);
    let ran = driver.from_excalidraw(scene, Some(page))?;
    if ran.status != Some(0) {
        return Err(format!(
            "`diagrove from-excalidraw` of {what}: {}, expected exit status 0",
            ran.describe()
        ));
    }
    if !page.exists() {
        return Err(format!(
            "`diagrove from-excalidraw` of {what} wrote no file"
        ));
    }
    Ok(())
}

fn exported(driver: &Driver, page: &Path, scene: &Path, what: &str) -> Result<Value, String> {
    exported_with_notes(driver, page, scene, what).map(|(scene, _)| scene)
}

fn exported_with_notes(
    driver: &Driver,
    page: &Path,
    scene: &Path,
    what: &str,
) -> Result<(Value, Vec<String>), String> {
    let (bytes, ran) = written(driver, page, None, scene, true)
        .map_err(|e| format!("`diagrove to-excalidraw` of {what}: {e}"))?;
    let scene =
        xcheck::read(&bytes).map_err(|e| format!("`diagrove to-excalidraw` of {what}: {e}"))?;
    Ok((scene, note_lines(&ran.stderr)?))
}

fn enough(scene: &Value, least: usize) -> Result<(), String> {
    let n = xcheck::elements(scene).len();
    if n < least {
        return Err(format!("{n} elements, where there are {least} at least"));
    }
    Ok(())
}

pub fn judge(check: &XCheck, driver: &Driver, dir: &Path, input: &Path) -> Result<(), String> {
    let output = dir.join("out.excalidraw");
    match check {
        XCheck::Expect { want, page, mode } => {
            expect(driver, input, page.as_deref(), &output, &[want], *mode)
        }
        XCheck::ExpectAny { wants, mode } => {
            let wants: Vec<&Exported> = wants.iter().collect();
            expect(driver, input, None, &output, &wants, *mode)
        }
        XCheck::Fails { page, with_o } => {
            let ran =
                driver.to_excalidraw(input, page.as_deref(), with_o.then_some(output.as_path()))?;
            clean_failure(&ran, Some(&output))
        }
        XCheck::Holds(page) => holds(driver, input, &output, page),
        XCheck::Robust { page } => robust(driver, input, page.as_deref(), &output),
        XCheck::TripScene(scene) => {
            let page = dir.join("imported.drawio");
            imported(driver, input, &page, "the scene")?;
            let back = exported(driver, &page, &output, "the imported scene")?;
            xcheck::references(&back)?;
            xtrip::scene_round_trip(scene, &back)
        }
        XCheck::TripPage { least, known } => {
            let first = exported(driver, input, &output, "the page")?;
            enough(&first, *least)?;
            let page = dir.join("imported.drawio");
            imported(driver, &output, &page, "the first export")?;
            let again = dir.join("second.excalidraw");
            let (second, notes) =
                exported_with_notes(driver, &page, &again, "the import of the first export")?;
            xtrip::page_round_trip(&first, &second, known)?;
            // The cell of a drawn shape is by then an image shape.
            match notes.iter().find(|l| l.ends_with(" drawn as an image")) {
                Some(l) => Err(format!("the second export has the note {l:?}")),
                None => Ok(()),
            }
        }
        XCheck::Refs { scene, least } => {
            let out = if *scene {
                let page = dir.join("imported.drawio");
                imported(driver, input, &page, "the scene")?;
                exported(driver, &page, &output, "the imported scene")?
            } else {
                exported(driver, input, &output, "the page")?
            };
            enough(&out, *least)?;
            xcheck::references(&out)?;
            imported(driver, &output, &dir.join("back.drawio"), "the export")
        }
    }
}
