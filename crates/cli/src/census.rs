//! `diagrove census`: counts the draw.io features used by the files in a directory.

use std::fs;
use std::path::{Path, PathBuf};

use diagrove_model::ElementKind;
use diagrove_parity::census::{CellStyle, Census};

/// All `.drawio` files below `dir`, sorted by path.
pub fn drawio_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = fs::read_dir(&d).map_err(|e| format!("cannot read {}: {e}", d.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("drawio") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Runs the census over `dir` and returns the table with the number of files that
/// could not be read.
pub fn run(dir: &Path) -> Result<(Census, usize), String> {
    let mut census = Census::new();
    let mut unreadable = 0;
    for path in drawio_files(dir)? {
        let import = match fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| diagrove_compat_drawio::import(&b).map_err(|e| e.to_string()))
        {
            Ok(import) => import,
            Err(e) => {
                eprintln!("skipped {}: {e}", path.display());
                unreadable += 1;
                continue;
            }
        };
        let pages: Vec<Vec<CellStyle>> = import
            .document
            .pages
            .iter()
            .map(|page| {
                page.elements()
                    .iter()
                    .filter(|e| e.kind != ElementKind::Structural)
                    .map(|e| CellStyle::parse(e.kind == ElementKind::Edge, &e.style.to_string()))
                    .collect()
            })
            .collect();
        census.add_file(&pages);
    }
    Ok((census, unreadable))
}
