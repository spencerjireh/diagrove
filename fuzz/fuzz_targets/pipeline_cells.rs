//! The whole pipeline on structured hostile documents.
//!
//! The input bytes are decoded by `diagrove_robust::synth::from_bytes` into a file
//! that is always valid XML: cells whose ids, parents, terminals, styles, numbers
//! and labels are picked from tables of awkward values (duplicates, cycles, edges
//! on edges, huge and non-numeric numbers). Every execution therefore reaches the
//! scene builder and the renderers. To see the file behind a finding:
//!
//!   cargo run -p diagrove-robust --example hostile -- "$(od -An -tu1 -v <artifact> | tr -s ' \n' ',')"
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use diagrove_robust::synth;
use diagrove_text::Fonts;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fuzz_target!(|data: &[u8]| {
    let text = synth::from_bytes(data);
    let outcome = diagrove_robust::exercise(text.as_bytes(), fonts(), 512, 1);
    assert!(outcome.imported, "generated file was rejected");
});
