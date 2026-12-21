//! Hash manifest of rendered output, for the determinism check.
//!
//! One row per page of every `.drawio` file in a directory: the SHA-256 of the PNG
//! at scale 1 with a transparent background and of the SVG document. The manifest
//! committed in `eval/determinism/` is the expected output on every platform; it is
//! regenerated deliberately (`diagrove-hashes write`) when rendering changes, never
//! per platform.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use diagrove_render::PngOptions;
use diagrove_text::Fonts;
use sha2::{Digest, Sha256};

pub const HEADER: &str = "file\tpage\tpng_sha256\tsvg_sha256";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// File name without directory, such as `arrow-block.drawio`.
    pub file: String,
    /// Page number, starting at 1.
    pub page: usize,
    /// Hex SHA-256 of the PNG bytes, or `error:<message>` if the page does not render.
    pub png: String,
    /// Hex SHA-256 of the SVG text (UTF-8 bytes), or `error:<message>`.
    pub svg: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn error_field(message: &str) -> String {
    // Tabs and line breaks would break the table.
    format!("error:{}", message.replace(['\t', '\n', '\r'], " "))
}

/// Entries for every page of one file's text.
pub fn file_entries(file: &str, text: &str, fonts: &Fonts) -> Vec<Entry> {
    let import = match diagrove_compat_drawio::import_str(text) {
        Ok(import) => import,
        Err(e) => {
            let field = error_field(&e.to_string());
            return vec![Entry {
                file: file.to_owned(),
                page: 1,
                png: field.clone(),
                svg: field,
            }];
        }
    };
    import
        .document
        .pages
        .iter()
        .enumerate()
        .map(|(i, page)| {
            let scene = diagrove_scene::build(page, fonts);
            let png = match diagrove_render::to_png(&scene, PngOptions::default()) {
                Ok(bytes) => sha256_hex(&bytes),
                Err(e) => error_field(&e.to_string()),
            };
            Entry {
                file: file.to_owned(),
                page: i + 1,
                png,
                svg: sha256_hex(diagrove_render::to_svg(&scene).as_bytes()),
            }
        })
        .collect()
}

/// Entries for every `.drawio` file directly inside `dir`, sorted by file name.
pub fn compute(dir: &Path, fonts: &Fonts) -> io::Result<Vec<Entry>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(name) = name.to_str() {
            if name.ends_with(".drawio") {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let text = fs::read_to_string(dir.join(&name))?;
        out.extend(file_entries(&name, &text, fonts));
    }
    Ok(out)
}

pub fn to_tsv(entries: &[Entry]) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    for e in entries {
        let _ = writeln!(out, "{}\t{}\t{}\t{}", e.file, e.page, e.png, e.svg);
    }
    out
}

pub fn parse_tsv(text: &str) -> Result<Vec<Entry>, String> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(format!(
            "manifest does not start with the header {HEADER:?}"
        ));
    }
    lines
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .map(|(i, line)| {
            let fields: Vec<&str> = line.split('\t').collect();
            let bad = || format!("manifest line {}: expected 4 tab-separated fields", i + 2);
            let [file, page, png, svg] = fields.as_slice() else {
                return Err(bad());
            };
            Ok(Entry {
                file: (*file).to_owned(),
                page: page.parse().map_err(|_| bad())?,
                png: (*png).to_owned(),
                svg: (*svg).to_owned(),
            })
        })
        .collect()
}

/// Differences between two manifests, one readable line each; empty when equal.
pub fn diff(expected: &[Entry], actual: &[Entry]) -> Vec<String> {
    let key = |e: &Entry| (e.file.clone(), e.page);
    let mut out = Vec::new();
    for want in expected {
        match actual.iter().find(|e| key(e) == key(want)) {
            None => out.push(format!(
                "{} page {}: missing from the output",
                want.file, want.page
            )),
            Some(got) => {
                for (what, w, g) in [("PNG", &want.png, &got.png), ("SVG", &want.svg, &got.svg)] {
                    if w != g {
                        out.push(format!(
                            "{} page {}: {what} differs (expected {w}, got {g})",
                            want.file, want.page
                        ));
                    }
                }
            }
        }
    }
    for got in actual {
        if !expected.iter().any(|e| key(e) == key(got)) {
            out.push(format!(
                "{} page {}: not in the manifest",
                got.file, got.page
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_a_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn tsv_round_trips_and_diff_reports_each_change() {
        let fonts = Fonts::bundled();
        let mut entries = file_entries("a.drawio", &crate::synth::diagram(6), &fonts);
        entries.extend(file_entries("bad.drawio", "<svg/>", &fonts));
        assert_eq!(entries.len(), 2);
        assert!(entries[1].png.starts_with("error:"));
        let parsed = parse_tsv(&to_tsv(&entries)).unwrap();
        assert_eq!(parsed, entries);
        assert!(diff(&entries, &parsed).is_empty());

        let mut changed = parsed.clone();
        changed[0].png = "0".repeat(64);
        changed.remove(1);
        changed.push(Entry {
            file: "new.drawio".into(),
            page: 1,
            png: String::new(),
            svg: String::new(),
        });
        let report = diff(&entries, &changed);
        assert_eq!(report.len(), 3, "{report:?}");
        assert!(parse_tsv("nope").is_err());
    }
}
