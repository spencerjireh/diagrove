//! Robustness, determinism and performance checks for the render pipeline
//! (docs/specs/11-testing-and-parity.md, "Other tests").
//!
//! Nothing here is part of the product. The crate holds what the fuzz targets in
//! `fuzz/`, the property tests in `tests/`, the benches in `benches/` and the
//! `diagrove-hashes` and `diagrove-perf` tools share:
//!
//! - [`synth`]: generated diagrams, well-formed ones of a chosen size for the
//!   benchmarks and hostile ones decoded from arbitrary bytes for fuzzing.
//! - [`exercise`]: runs the whole pipeline on one input and asserts its invariants.
//! - [`hashes`]: the hash manifest of rendered output used by the determinism check.

pub mod hashes;
pub mod synth;

use diagrove_render::{PngOptions, RenderError, MAX_DIMENSION};
use diagrove_text::Fonts;

/// What [`exercise`] did with an input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exercised {
    /// The input was accepted by the importer.
    pub imported: bool,
    /// Pages whose scene was built.
    pub pages: usize,
    /// Pages rasterised to PNG (those no larger than the raster cap).
    pub rasterised: usize,
}

/// Runs import, scene build and both render backends on `bytes` and panics if an
/// invariant is broken: a page with a valid pixel size must rasterise, the PNG must
/// have exactly that size, and no side may exceed [`MAX_DIMENSION`].
///
/// Pages larger than `raster_cap` pixels on a side are not rasterised (they still go
/// through `pixel_size` and the SVG writer), which keeps fuzzing fast. At most
/// `max_pages` pages are built.
pub fn exercise(bytes: &[u8], fonts: &Fonts, raster_cap: u32, max_pages: usize) -> Exercised {
    let mut out = Exercised::default();
    let Ok(import) = diagrove_compat_drawio::import(bytes) else {
        return out;
    };
    out.imported = true;
    for page in import.document.pages.iter().take(max_pages) {
        let scene = diagrove_scene::build(page, fonts);
        out.pages += 1;
        match diagrove_render::pixel_size(&scene, 1.0) {
            Ok((w, h)) => {
                assert!(
                    (1..=MAX_DIMENSION).contains(&w) && (1..=MAX_DIMENSION).contains(&h),
                    "pixel size {w}x{h} is outside 1..={MAX_DIMENSION}"
                );
                if w <= raster_cap && h <= raster_cap {
                    let png = diagrove_render::to_png(&scene, PngOptions::default())
                        .expect("a page with a valid pixel size renders");
                    assert_eq!(
                        png_size(&png),
                        Some((w, h)),
                        "PNG header disagrees with pixel_size"
                    );
                    out.rasterised += 1;
                }
            }
            Err(RenderError::Empty | RenderError::TooLarge { .. }) => {}
            Err(other) => panic!("unexpected render error at scale 1: {other}"),
        }
        let svg = diagrove_render::to_svg(&scene);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>\n"));
    }
    out
}

/// Width and height from a PNG's IHDR chunk.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.get(12..16) != Some(b"IHDR") {
        return None;
    }
    let field = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    Some((field(16)?, field(20)?))
}
