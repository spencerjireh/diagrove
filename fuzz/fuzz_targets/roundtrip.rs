//! `.drawio` export of whatever imports: with the default options the file must come
//! back byte for byte, and under every option the export must import again and be a
//! fixed point.
#![no_main]

use libfuzzer_sys::fuzz_target;
use diagrove_compat_drawio::{export_with, import, import_str, ExportOptions, Layout, PageEncoding};

fuzz_target!(|data: &[u8]| {
    let Ok(first) = import(data) else { return };
    let doc = first.document;
    for pages in [
        PageEncoding::Keep,
        PageEncoding::Plain,
        PageEncoding::Compressed,
    ] {
        for layout in [Layout::Keep, Layout::Pretty, Layout::Compact] {
            let options = ExportOptions { pages, layout };
            let out = export_with(&doc, &options);
            if pages == PageEncoding::Keep && layout == Layout::Keep {
                assert!(out.as_bytes() == data, "default export changed the file");
            }
            let again = import_str(&out).expect("export does not import");
            assert_eq!(again.document.pages.len(), doc.pages.len());
            assert!(
                export_with(&again.document, &options) == out,
                "export is not a fixed point under {options:?}"
            );
        }
    }
});
