//! Semantic comparison of `.drawio` files, written against `roxmltree` only so that
//! it shares no code with the exporter it checks.
//!
//! Two files are semantically equal when their XML trees match after ignoring
//! attribute order, the choice of quotes and entity spelling, the XML declaration,
//! and whitespace-only text that sits beside an element, comment or processing
//! instruction. Everything else must match: element names and namespaces, every
//! attribute value, text, comments, processing instructions, and their order. A
//! compressed page is compared by its decoded content, and (unless the encoding was
//! changed on purpose) must still be compressed.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Canon {
    Element {
        name: (String, String),
        attrs: BTreeMap<(String, String), String>,
        children: Vec<Canon>,
    },
    Text(String),
    Comment(String),
    Pi(String, String),
    /// Decoded content of a compressed page.
    Compressed(Vec<Canon>),
}

pub fn inflate(payload: &str) -> Option<String> {
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact)
        .ok()?;
    let mut out = String::new();
    flate2::read::DeflateDecoder::new(bytes.as_slice())
        .read_to_string(&mut out)
        .ok()?;
    percent_encoding::percent_decode_str(&out)
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}

pub fn deflate(xml: &str) -> String {
    use std::io::Write;
    let encoded =
        percent_encoding::utf8_percent_encode(xml, percent_encoding::NON_ALPHANUMERIC).to_string();
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(encoded.as_bytes()).unwrap();
    base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap())
}

fn children(node: roxmltree::Node, same_encoding: bool) -> Vec<Canon> {
    let mut out: Vec<Canon> = Vec::new();
    for child in node.children() {
        match child.node_type() {
            roxmltree::NodeType::Element => out.push(element(child, same_encoding)),
            roxmltree::NodeType::Text => {
                let text = child.text().unwrap_or_default();
                if let Some(Canon::Text(prev)) = out.last_mut() {
                    prev.push_str(text);
                } else {
                    out.push(Canon::Text(text.to_owned()));
                }
            }
            roxmltree::NodeType::Comment => {
                out.push(Canon::Comment(child.text().unwrap_or_default().to_owned()));
            }
            roxmltree::NodeType::PI => {
                let pi = child.pi().unwrap();
                out.push(Canon::Pi(
                    pi.target.to_owned(),
                    pi.value.unwrap_or_default().to_owned(),
                ));
            }
            roxmltree::NodeType::Root => {}
        }
    }
    if out.iter().any(|c| !matches!(c, Canon::Text(_))) {
        out.retain(|c| !matches!(c, Canon::Text(t) if t.chars().all(char::is_whitespace)));
    }
    out
}

fn element(node: roxmltree::Node, same_encoding: bool) -> Canon {
    let name =
        |ns: Option<&str>, local: &str| (ns.unwrap_or_default().to_owned(), local.to_owned());
    let mut kids = children(node, same_encoding);
    if node.tag_name().name() == "diagram" {
        // A page payload: the only text of a diagram without a model.
        let has_model = kids
            .iter()
            .any(|c| matches!(c, Canon::Element { name, .. } if name.1 == "mxGraphModel"));
        if !has_model {
            for kid in &mut kids {
                let Canon::Text(text) = kid else { continue };
                if let Some(inner) = inflate(text) {
                    let doc = roxmltree::Document::parse(&inner).expect("page content is XML");
                    *kid = Canon::Compressed(children(doc.root(), same_encoding));
                }
            }
        }
        if !same_encoding {
            // Encoding changed on purpose: compare as if every page were inline.
            kids = kids
                .into_iter()
                .flat_map(|k| match k {
                    Canon::Compressed(inner) => inner,
                    other => vec![other],
                })
                .collect();
        }
    }
    Canon::Element {
        name: name(node.tag_name().namespace(), node.tag_name().name()),
        attrs: node
            .attributes()
            .map(|a| (name(a.namespace(), a.name()), a.value().to_owned()))
            .collect(),
        children: kids,
    }
}

pub fn canon(xml: &str, same_encoding: bool) -> Result<Vec<Canon>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    Ok(children(doc.root(), same_encoding))
}

/// `Ok` when the files are semantically equal; otherwise where they first differ.
pub fn semantic_diff(a: &str, b: &str, same_encoding: bool) -> Result<(), String> {
    let ca = canon(a, same_encoding).map_err(|e| format!("input does not parse: {e}"))?;
    let cb = canon(b, same_encoding).map_err(|e| format!("output does not parse: {e}"))?;
    diff(&ca, &cb, "")
}

fn label(c: &Canon) -> String {
    match c {
        Canon::Element { name, attrs, .. } => {
            let id = attrs
                .get(&(String::new(), "id".to_owned()))
                .map(|i| format!("[id={i}]"))
                .unwrap_or_default();
            format!("<{}>{id}", name.1)
        }
        Canon::Text(t) => format!("text {t:?}"),
        Canon::Comment(t) => format!("comment {t:?}"),
        Canon::Pi(t, v) => format!("pi {t} {v:?}"),
        Canon::Compressed(_) => "compressed page".to_owned(),
    }
}

fn diff(a: &[Canon], b: &[Canon], path: &str) -> Result<(), String> {
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let here = format!("{path}/{}", label(x));
        match (x, y) {
            (
                Canon::Element {
                    name: n1,
                    attrs: a1,
                    children: c1,
                },
                Canon::Element {
                    name: n2,
                    attrs: a2,
                    children: c2,
                },
            ) => {
                if n1 != n2 {
                    return Err(format!("{here}: element name {n1:?} became {n2:?}"));
                }
                if a1 != a2 {
                    for (k, v) in a1 {
                        match a2.get(k) {
                            None => return Err(format!("{here}: attribute {} lost", k.1)),
                            Some(w) if w != v => {
                                return Err(format!("{here}: attribute {} {v:?} became {w:?}", k.1))
                            }
                            _ => {}
                        }
                    }
                    let extra = a2.keys().find(|k| !a1.contains_key(*k)).unwrap();
                    return Err(format!("{here}: attribute {} added", extra.1));
                }
                diff(c1, c2, &here)?;
            }
            (Canon::Compressed(c1), Canon::Compressed(c2)) => diff(c1, c2, &here)?,
            _ if x == y => {}
            _ => {
                return Err(format!(
                    "{path}: child {i}: {} became {}",
                    label(x),
                    label(y)
                ))
            }
        }
    }
    if a.len() != b.len() {
        return Err(format!("{path}: {} children became {}", a.len(), b.len()));
    }
    Ok(())
}

pub fn has_compressed_page(xml: &str) -> bool {
    fn any(c: &[Canon]) -> bool {
        c.iter().any(|c| match c {
            Canon::Compressed(_) => true,
            Canon::Element { children, .. } => any(children),
            _ => false,
        })
    }
    canon(xml, true).is_ok_and(|c| any(&c))
}

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

pub fn drawio_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "drawio") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

use diagrove_compat_drawio::{export_with, import_str, ExportOptions, Layout, PageEncoding};

pub const ENCODINGS: [PageEncoding; 3] = [
    PageEncoding::Keep,
    PageEncoding::Plain,
    PageEncoding::Compressed,
];
pub const LAYOUTS: [Layout; 3] = [Layout::Keep, Layout::Pretty, Layout::Compact];

/// Every round-trip requirement for one file. Returns the first violation.
///
/// - default export is byte-identical to the input;
/// - with every combination of options the output is semantically equal (page
///   encoding aside when it was changed), and exporting the re-imported output with
///   the same options reproduces it exactly (idempotence).
pub fn check_round_trip(text: &str) -> Result<(), String> {
    let import = import_str(text).map_err(|e| format!("import failed: {e}"))?;
    let bare = roxmltree::Document::parse(text)
        .is_ok_and(|d| d.root_element().tag_name().name() == "mxGraphModel");
    for pages in ENCODINGS {
        // The one documented loss: a compressed page is a document of its own and
        // cannot hold text outside its root, so text beside an inline model does
        // not survive `PageEncoding::Compressed`.
        if pages == PageEncoding::Compressed && has_text_beside_model(text) {
            continue;
        }
        for layout in LAYOUTS {
            let options = ExportOptions { pages, layout };
            let tag = format!("{pages:?}/{layout:?}");
            let out = export_with(&import.document, &options);
            semantic_diff(text, &out, pages == PageEncoding::Keep)
                .map_err(|e| format!("{tag}: {e}"))?;
            if pages == PageEncoding::Compressed && !bare {
                let plain = canon(&out, true).unwrap();
                let flat = canon(&out, false).unwrap();
                let pages_in = import.document.pages.len();
                if pages_in > 0 && plain == flat && !only_empty_pages(text) {
                    return Err(format!("{tag}: pages were not compressed"));
                }
            }
            if pages == PageEncoding::Plain && has_compressed_page(&out) {
                return Err(format!("{tag}: a page is still compressed"));
            }
            if pages == PageEncoding::Keep && layout == Layout::Keep && out != text {
                return Err(format!("{tag}: output is not byte-identical"));
            }
            let again = import_str(&out).map_err(|e| format!("{tag}: re-import failed: {e}"))?;
            if again.document.pages.len() != import.document.pages.len() {
                return Err(format!("{tag}: page count changed on re-import"));
            }
            let second = export_with(&again.document, &options);
            if second != out {
                return Err(format!("{tag}: not idempotent"));
            }
        }
    }
    Ok(())
}

fn only_empty_pages(text: &str) -> bool {
    import_str(text).is_ok_and(|i| {
        i.document
            .pages
            .iter()
            .all(|p| p.passthrough.iter().any(|(k, _)| k == "#empty"))
    })
}

fn has_text_beside_model(text: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return false;
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "diagram")
        .any(|d| {
            d.children()
                .any(|c| c.is_element() && c.tag_name().name() == "mxGraphModel")
                && d.children().any(|c| {
                    c.is_text()
                        && !c
                            .text()
                            .unwrap_or_default()
                            .chars()
                            .all(char::is_whitespace)
                })
        })
}
