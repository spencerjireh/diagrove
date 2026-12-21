//! The images a `.drawio` text refers to (08 "Images (M3-10)"): `/api/images/<hash>` in
//! any style value, label or link, on plain or compressed pages.

use std::collections::BTreeSet;

const PREFIX: &str = "/api/images/";

/// Hashes after `/api/images/` in `text`: 64 lowercase hex digits.
fn scan(text: &str, out: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(i) = rest.find(PREFIX) {
        rest = &rest[i + PREFIX.len()..];
        let hash: String = rest.chars().take(64).collect();
        if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            out.insert(hash);
        }
    }
}

/// The image hashes a document's text refers to. Compressed pages are read through
/// the importer and written plain, so references inside them are found too.
pub fn refs(text: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    scan(text, &mut out);
    if let Ok(r) = diagrove_compat_drawio::import(text.as_bytes()) {
        let plain = diagrove_compat_drawio::export_with(
            &r.document,
            &diagrove_compat_drawio::ExportOptions {
                pages: diagrove_compat_drawio::PageEncoding::Plain,
                ..Default::default()
            },
        );
        scan(&plain, &mut out);
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_plain_and_compressed_references() {
        let h1 = "a".repeat(64);
        let h2 = "0123456789abcdef".repeat(4);
        let page = format!(
            "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
             <mxCell id=\"2\" style=\"shape=image;image=/api/images/{h2};\" vertex=\"1\" parent=\"1\">\
             <mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></root></mxGraphModel>"
        );
        let doc = diagrove_compat_drawio::import(
            format!("<mxfile><diagram id=\"p\" name=\"P\">{page}</diagram></mxfile>").as_bytes(),
        )
        .unwrap()
        .document;
        let compressed = diagrove_compat_drawio::export_with(
            &doc,
            &diagrove_compat_drawio::ExportOptions {
                pages: diagrove_compat_drawio::PageEncoding::Compressed,
                ..Default::default()
            },
        );
        assert!(
            !compressed.contains("/api/images/"),
            "the page is compressed"
        );
        assert_eq!(refs(&compressed), vec![h2.clone()]);
        let text = format!(
            "x https://host/api/images/{h1}?v=1 /api/images/short /api/images/{}",
            "A".repeat(64)
        );
        assert_eq!(refs(&text), vec![h1]);
    }
}
