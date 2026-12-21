// Ported from jgraph/drawio src/main/webapp/js/diagramly/EditorUi.js
// (getFileData, getXmlFileData, createFileData), js/grapheditor/Editor.js
// (Editor.prototype.getGraphXml) and js/diagramly/Editor.js (Editor.guid) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The copy of the diagram an editable image carries.

use diagrove_compat_drawio::clipboard::{self, ModelView, View};
use diagrove_compat_drawio::{ExportOptions, Layout, PageEncoding};
use diagrove_geom::Point;
use diagrove_model::{Document, Page};

use crate::{ExportError, Options};

/// `<mxfile>` attributes draw.io removes from a file it writes into an image
/// (`createFileData`, not compact).
const DROPPED: &[&str] = &[
    "userAgent",
    "modified",
    "version",
    "editor",
    "pages",
    "type",
    "etag",
];

/// The file XML draw.io writes into an image exported from page `page` (from 0)
/// with `options` (`getFileData(true, ..., ignoreSelection, currentPage, ...,
/// scale, border)`):
///
/// - all pages of the document, or with [`crate::Embed::all_pages`] off the
///   exported page only; with a selection, a one-page file holding the selected
///   cells as draw.io copies them (`encodeCells`) with the page's model attributes;
/// - every page uncompressed, as draw.io's default (`Editor.defaultCompressed`);
/// - on `<mxfile>`: `userAgent`, `modified`, `version`, `editor`, `type` and `etag`
///   removed, `host` set, `pages` set when there is more than one page, then
///   `scale` and `border` set to the export's values.
///
/// Every cell keeps everything Diagrove does not interpret (decision DC5).
pub fn diagram_copy(
    document: &Document,
    page: usize,
    options: &Options,
) -> Result<String, ExportError> {
    let source = document.pages.get(page).ok_or(ExportError::NoPage {
        page: page + 1,
        count: document.pages.len(),
    })?;
    let embed = options.embed.clone().unwrap_or_default();
    let mut doc = match &options.selection {
        Some(ids) => selection_document(source, ids)?,
        None => {
            let mut doc = document.clone();
            if !embed.all_pages {
                doc.pages = vec![source.clone()];
            }
            doc
        }
    };

    // A bare model becomes a file with one page (createFileData).
    if doc.passthrough.iter().any(|(k, _)| k == "#bare") {
        doc.passthrough.retain(|(k, _)| k != "#bare");
    }
    for p in &mut doc.pages {
        if p.id.is_empty() {
            p.id = guid(p);
        }
    }

    let attrs = &mut doc.passthrough;
    attrs.retain(|(k, _)| !DROPPED.contains(&k.as_str()));
    set(attrs, "host", embed.host.clone());
    if doc.pages.len() > 1 {
        set(attrs, "pages", doc.pages.len().to_string());
    }
    set(attrs, "scale", number(options.scale));
    set(attrs, "border", number(options.border));

    Ok(diagrove_compat_drawio::export_with(
        &doc,
        &ExportOptions {
            pages: PageEncoding::Plain,
            layout: Layout::Keep,
        },
    ))
}

/// `setAttribute`: replaces the value in place, or appends.
fn set(attrs: &mut Vec<(String, String)>, name: &str, value: String) {
    match attrs.iter_mut().find(|(k, _)| k == name) {
        Some(entry) => entry.1 = value,
        None => attrs.push((name.to_owned(), value)),
    }
}

/// A number as JavaScript prints it, for the values Diagrove's options take.
fn number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The selection as draw.io writes it with Selection Only: `encodeCells` of the
/// topmost selected cells (the clipboard form), with the attributes the page's
/// `<mxGraphModel>` has, in a page named `Page-1`.
fn selection_document(page: &Page, ids: &[String]) -> Result<Document, ExportError> {
    for id in ids {
        if page.get(id).is_none() {
            return Err(ExportError::UnknownCell(id.clone()));
        }
    }
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let text = clipboard::encode(page, &refs, &SceneView);
    let mut doc = diagrove_compat_drawio::import_str(&text)
        .map_err(|_| ExportError::Empty)?
        .document;
    if let Some(p) = doc.pages.first_mut() {
        p.settings = page.settings.clone();
        p.name = "Page-1".to_owned();
        for (k, v) in &page.passthrough {
            if !k.starts_with('#') {
                set(&mut p.passthrough, k, v.clone());
            }
        }
    }
    Ok(doc)
}

/// The routed scene's answers where draw.io uses the drawn cell states: edge ends
/// come from the router; everything else from the model.
struct SceneView;

impl View for SceneView {
    fn origin(&self, page: &Page, id: &str) -> Point {
        ModelView.origin(page, id)
    }

    fn edge_end(&self, page: &Page, edge: &str, source: bool) -> Option<Point> {
        match diagrove_scene::edge_route(page, edge) {
            Some(route) if !route.is_empty() => {
                if source {
                    route.first().copied()
                } else {
                    route.last().copied()
                }
            }
            _ => ModelView.edge_end(page, edge, source),
        }
    }

    fn position(&self, page: &Page, id: &str) -> Option<Point> {
        ModelView.position(page, id)
    }
}

/// A page ID in the form of `Editor.guid()` (20 characters of
/// `[a-zA-Z0-9_-]`), derived from the page's content so that an export is
/// reproducible.
fn guid(page: &Page) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(page.name.as_bytes());
    for e in page.elements() {
        feed(e.id.as_bytes());
        feed(&[0]);
    }
    let mut state = h | 1;
    (0..20)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from(ALPHABET[(state % 64) as usize])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_javascript() {
        assert_eq!(number(1.0), "1");
        assert_eq!(number(1.5), "1.5");
        assert_eq!(number(0.0), "0");
        assert_eq!(number(10.0), "10");
    }

    #[test]
    fn guid_shape() {
        let g = guid(&Page::default());
        assert_eq!(g.len(), 20);
        assert!(g
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(g, guid(&Page::default()));
    }
}
