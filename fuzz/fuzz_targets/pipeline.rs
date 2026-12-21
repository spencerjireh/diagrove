//! The whole pipeline on arbitrary bytes: import, scene build for every page, PNG
//! and SVG output, with the invariants of `diagrove_robust::exercise`.
//!
//! Rasterising is capped at a small pixel size so executions stay fast; larger pages
//! still go through `pixel_size` and the SVG writer. Most mutated inputs stop being
//! XML, so this target mainly covers files close to the seeds; `pipeline_cells`
//! covers hostile content.
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use diagrove_text::Fonts;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

fuzz_target!(|data: &[u8]| {
    diagrove_robust::exercise(data, fonts(), 512, 4);
});
