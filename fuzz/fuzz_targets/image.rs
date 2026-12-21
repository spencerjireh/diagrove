//! Editable images (docs/specs/04-drawio-compat.md, "Editable images"): reading a
//! diagram out of any bytes as a PNG or an SVG must not panic, and what imports
//! must export to a file that imports again.
#![no_main]

use libfuzzer_sys::fuzz_target;
use diagrove_compat_drawio::{embed, export, import};

fuzz_target!(|data: &[u8]| {
    let _ = embed::png_diagram(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = embed::svg_content(text);
    }
    if let Ok(found) = import(data) {
        let text = export(&found.document);
        assert!(import(text.as_bytes()).is_ok(), "an imported image does not export");
    }
});
