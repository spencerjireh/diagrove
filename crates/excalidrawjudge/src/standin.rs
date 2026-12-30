//! The stand-in `diagrove`: `from-excalidraw`, `to-excalidraw`, `info` and `convert`
//! with the command lines of the product, built on the judge's own models, with one
//! seeded fault at a time from the environment variable
//! `DIAGROVE_EXCALIDRAWJUDGE_FAULT`.

use crate::fault::Faulty;
use crate::model::{self, Ctx};
use crate::{emit, input};
use std::path::Path;

pub const FAULT_ENV: &str = "DIAGROVE_EXCALIDRAWJUDGE_FAULT";

fn fail(fault: Faulty, why: &str, output: Option<&Path>) -> i32 {
    let why = why.replace(['\n', '\r'], " ");
    if !fault.on("stderr-empty-on-failure") {
        eprintln!("cannot read the scene: {why}");
    }
    if fault.on("stderr-two-lines-on-failure") {
        eprintln!("nothing was written");
    }
    if fault.on("stdout-on-failure") {
        println!("cannot read the scene: {why}");
    }
    if fault.on("file-on-failure") {
        if let Some(path) = output {
            let _ = std::fs::write(path, "");
        }
    }
    if fault.on("exit-2-unreadable") {
        2
    } else {
        1
    }
}

pub fn from_excalidraw(input_path: &Path, output: Option<&Path>, fault: Faulty) -> i32 {
    let bytes = match std::fs::read(input_path) {
        Ok(b) => b,
        Err(e) => {
            if fault.on("missing-file-exit-0") {
                return 0;
            }
            return fail(fault, &format!("{}: {e}", input_path.display()), output);
        }
    };
    let name = input_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let scene = match input::scene(&bytes, &name, fault) {
        Ok(s) => s,
        Err(e) => {
            if fault.on("robust-exit-0-garbage") && e.0.starts_with("not JSON") {
                return 0;
            }
            if fault.on("robust-stdout-on-error") && e.0.contains("EOF") {
                println!("cannot read the scene: {}", e.0);
                return 1;
            }
            if fault.on("robust-file-on-error") && e.0.contains("EOF") {
                if let Some(path) = output {
                    let _ = std::fs::write(path, "<mxfile>");
                }
            }
            return fail(fault, &e.0, output);
        }
    };
    if fault.on("robust-slow-long-array")
        && scene
            .get("elements")
            .and_then(|e| e.as_array())
            .is_some_and(|a| a.len() > 20_000)
    {
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
    let cx = Ctx { fault, alts: false };
    let converted = match model::convert(&scene, &cx) {
        Ok(c) => c,
        Err(e) => return fail(fault, &e, output),
    };
    let stamp = fault.on("not-deterministic").then(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_default()
    });
    let host = if fault.on("forms-differ") && bytes.starts_with(&crate::forms::PNG_SIGNATURE) {
        "diagrove-png"
    } else {
        "diagrove"
    };
    let text = emit::file(&converted.page, fault, host, stamp.as_deref());
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(path, &text) {
                eprintln!("cannot write {}: {e}", path.display());
                return 1;
            }
            if fault.on("stdout-with-o") {
                print!("{text}");
            }
        }
        None => {
            if !fault.on("stdout-empty-without-o") {
                print!("{text}");
            }
        }
    }
    for line in &converted.notes {
        if fault.on("notes-on-stdout") {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
    }
    if fault.on("success-chatter") {
        eprintln!("wrote {} cells", converted.page.cells.len());
    }
    if fault.on("exit-1-with-notes") && !converted.notes.is_empty() {
        return 1;
    }
    0
}

/// Whether a written file reads back: well-formed, one root `mxfile`, unique IDs, and
/// every parent, source and target names a cell.
fn reads_back(path: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| e.to_string())?;
    if doc.root_element().tag_name().name() != "mxfile" {
        return Err("not an mxfile".to_owned());
    }
    let mut ids = std::collections::HashSet::new();
    for n in doc.descendants() {
        if matches!(n.tag_name().name(), "mxCell" | "object") {
            if let Some(id) = n.attribute("id") {
                if !ids.insert(id) {
                    return Err(format!("the ID {id} is used twice"));
                }
            }
        }
    }
    for n in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "mxCell")
    {
        for key in ["parent", "source", "target"] {
            if let Some(v) = n.attribute(key) {
                if !ids.contains(v) {
                    return Err(format!("{key} {v} names no cell"));
                }
            }
        }
    }
    Ok(())
}

pub fn info(path: &Path) -> i32 {
    match reads_back(path) {
        Ok(()) => {
            println!("page 1: \"Page-1\"");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn convert(path: &Path, output: &Path) -> i32 {
    if let Err(e) = reads_back(path) {
        eprintln!("error: {e}");
        return 1;
    }
    match std::fs::copy(path, output) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn fail_export(fault: Faulty, why: &str, output: Option<&Path>) -> i32 {
    let why = why.replace(['\n', '\r'], " ");
    if !fault.on("x-stderr-empty-on-failure") {
        eprintln!("cannot export: {why}");
    }
    if fault.on("x-stderr-two-lines") {
        eprintln!("nothing was written");
    }
    if fault.on("x-stdout-on-failure") {
        println!("cannot export: {why}");
    }
    if fault.on("x-file-on-failure") {
        if let Some(path) = output {
            let _ = std::fs::write(path, "");
        }
    }
    if fault.on("x-exit-2-unreadable") {
        2
    } else {
        1
    }
}

/// `to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]`.
pub fn to_excalidraw(
    input_path: &Path,
    page: Option<&str>,
    output: Option<&Path>,
    fault: Faulty,
) -> i32 {
    use crate::xmodel::{self, XCtx};
    let bytes = match std::fs::read(input_path) {
        Ok(b) => b,
        Err(e) => {
            if fault.on("x-missing-file-exit-0") {
                return 0;
            }
            return fail_export(fault, &format!("{}: {e}", input_path.display()), output);
        }
    };
    if fault.on("x-compressed-refused") && !bytes.windows(13).any(|w| w == b"<mxGraphModel") {
        return fail_export(fault, "the pages are compressed", output);
    }
    let pages = match crate::xpage::read(&bytes) {
        Ok(p) => p,
        Err(e) => {
            if fault.on("x-robust-exit-0-garbage") && e.contains("UTF-8") {
                return 0;
            }
            let broken = e.contains("not XML");
            if fault.on("x-robust-stdout-on-error") && broken {
                println!("cannot export: {e}");
                return 1;
            }
            if fault.on("x-robust-file-on-error") && broken {
                if let Some(path) = output {
                    let _ = std::fs::write(path, "{");
                }
            }
            if fault.on("x-robust-two-lines") && broken {
                eprintln!("the file is broken");
            }
            return fail_export(fault, &e, output);
        }
    };
    if pages.is_empty() && fault.on("x-robust-exit-3") {
        eprintln!("cannot export: the file has no pages");
        return 3;
    }
    if pages.len() > 100 && fault.on("x-robust-slow") {
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
    let asked: Option<usize> = match page {
        None => Some(1),
        Some(p) => p.trim().parse().ok(),
    };
    let index = match asked {
        _ if fault.on("x-page-ignored") => Some(0),
        Some(n) if fault.on("x-page-zero-based") && page.is_some() => Some(n),
        Some(0) if fault.on("x-page-0-is-first") => Some(0),
        Some(n) if fault.on("x-page-beyond-last") && n > pages.len() => pages.len().checked_sub(1),
        Some(n) => n.checked_sub(1),
        None => None,
    };
    let empty = crate::xpage::XPage::new("none");
    let chosen = match index.and_then(|i| pages.get(i)) {
        Some(p) => p,
        None if fault.on("x-page-missing-empty") => &empty,
        None => {
            return fail_export(
                fault,
                &format!("the file has no page {}", page.unwrap_or("1")),
                output,
            )
        }
    };
    if chosen.cells.len() > 2000 && fault.on("x-robust-abort") {
        std::process::abort();
    }
    let cx = XCtx::standin(fault);
    let exported = xmodel::export(chosen, &cx);
    let stamp = fault.on("x-not-deterministic").then(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_default()
    });
    let mut text = xmodel::scene_text(&exported, &cx, stamp.as_deref());
    if fault.on("x-robust-bad-json") && chosen.cells.iter().any(|c| c.vertex && c.geom.is_none()) {
        text = text.replacen("\"elements\": [", "\"elements\": [NaN, ", 1);
    }
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(path, &text) {
                eprintln!("cannot write {}: {e}", path.display());
                return 1;
            }
            if fault.on("x-stdout-with-o") {
                print!("{text}");
            }
        }
        None => {
            if !fault.on("x-stdout-empty-without-o") {
                print!("{text}");
            }
        }
    }
    for line in &exported.notes {
        if fault.on("x-notes-on-stdout") {
            println!("{line}");
        } else {
            eprintln!("{line}");
        }
    }
    if fault.on("x-success-chatter") {
        eprintln!("wrote {} elements", exported.elements.len());
    }
    if fault.on("x-exit-1-with-notes") && !exported.notes.is_empty() {
        return 1;
    }
    0
}
