//! Clipboard text: `decode` must not panic on anything, and what it accepts must
//! be consistent: unique new IDs, references only among the pasted cells, and a
//! stable copy (pasting, copying and pasting again gives the same cells).
#![no_main]

use std::collections::HashSet;

use libfuzzer_sys::fuzz_target;
use diagrove_compat_drawio::clipboard::{decode, encode, encode_uri, ModelView};

fn ids(prefix: &'static str) -> impl FnMut() -> String {
    let mut n = 0;
    move || {
        n += 1;
        format!("{prefix}{n}")
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(paste) = decode(text, ids("n")) else {
        return;
    };
    let known: HashSet<&str> = paste
        .layers
        .iter()
        .chain(&paste.elements)
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(known.len(), paste.layers.len() + paste.elements.len());
    for e in &paste.elements {
        for reference in [&e.parent, &e.source, &e.target].into_iter().flatten() {
            assert!(known.contains(reference.as_str()), "dangling {reference}");
        }
    }
    let _ = paste.bounds();

    if !paste.layers.is_empty() {
        return;
    }
    // Put the cells on a page and copy them all.
    let host = "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel>";
    let mut document = diagrove_compat_drawio::import_str(host).unwrap().document;
    let page = &mut document.pages[0];
    for e in &paste.elements {
        let mut e = e.clone();
        e.parent.get_or_insert_with(|| "1".to_owned());
        assert!(page.push(e));
    }
    let tops: Vec<&str> = paste.top_level().map(|e| e.id.as_str()).collect();
    let xml = encode(page, &tops, &ModelView);
    let again = decode(&xml, ids("m")).expect("encoded clipboard text decodes");
    assert_eq!(again.elements.len(), paste.elements.len());
    assert_eq!(again.dropped, 0);
    let uri = decode(&encode_uri(page, &tops, &ModelView), ids("m")).expect("the URL-encoded form decodes");
    assert_eq!(uri, again);
});
