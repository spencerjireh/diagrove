//! Compares captures of the editor canvas with what `diagrove render` produces.
//!
//!   cargo run --release -p diagrove-app --example canvas_diff -- <captures-dir> <corpus-dir>...
//!
//! A capture is `<stem>.p<page>.x<X>.y<Y>.png`: the part of the page image visible
//! on the canvas at a scale of one device pixel per page unit, taken from the
//! rendered frame (`WebHandle.capturedPng`), with the position of that part inside
//! the image. `<stem>.drawio` is looked up in the corpus directories. Each capture
//! is scored by the strict diff of docs/specs/12-evals.md against the same part of
//! the CPU render; the label-only render marks the text regions, as in parity runs.
//!
//! Prints one tab-separated line per capture and exits non-zero if any fails.

use std::path::{Path, PathBuf};

use diagrove_parity::{strict_diff, StrictOptions, TextMask};
use diagrove_render::PngOptions;
use diagrove_text::Fonts;
use image::{imageops, RgbaImage};

struct Capture {
    path: PathBuf,
    stem: String,
    page: usize,
    x: u32,
    y: u32,
}

fn parse(path: &Path) -> Option<Capture> {
    let name = path.file_name()?.to_str()?.strip_suffix(".png")?;
    let mut parts = name.rsplitn(4, '.');
    let y = parts.next()?.strip_prefix('y')?.parse().ok()?;
    let x = parts.next()?.strip_prefix('x')?.parse().ok()?;
    let page = parts.next()?.strip_prefix('p')?.parse().ok()?;
    Some(Capture {
        path: path.to_owned(),
        stem: parts.next()?.to_owned(),
        page,
        x,
        y,
    })
}

fn decode(png: &[u8]) -> Result<RgbaImage, String> {
    image::load_from_memory(png)
        .map(|i| i.to_rgba8())
        .map_err(|e| e.to_string())
}

fn compare(capture: &Capture, corpora: &[PathBuf], fonts: &Fonts) -> Result<String, String> {
    let source = corpora
        .iter()
        .map(|dir| dir.join(format!("{}.drawio", capture.stem)))
        .find(|p| p.exists())
        .ok_or("no such file in the corpus directories")?;
    let bytes = std::fs::read(&source).map_err(|e| e.to_string())?;
    let import = diagrove_compat_drawio::import(&bytes).map_err(|e| e.to_string())?;
    let page = import
        .document
        .pages
        .get(capture.page.wrapping_sub(1))
        .ok_or("no such page")?;
    let scene = diagrove_scene::build(page, fonts);
    let options = PngOptions::default();
    let reference = decode(&diagrove_render::to_png(&scene, options).map_err(|e| e.to_string())?)?;
    let labels = decode(
        &diagrove_render::to_png(&scene.labels_only(), options).map_err(|e| e.to_string())?,
    )?;
    let ours = decode(&std::fs::read(&capture.path).map_err(|e| e.to_string())?)?;
    let (w, h) = ours.dimensions();
    if capture.x + w > reference.width() || capture.y + h > reference.height() {
        return Err(format!(
            "capture of {w}x{h} at {},{} does not fit the {}x{} render",
            capture.x,
            capture.y,
            reference.width(),
            reference.height()
        ));
    }
    let crop = |img: &RgbaImage| imageops::crop_imm(img, capture.x, capture.y, w, h).to_image();
    let (reference, labels) = (crop(&reference), crop(&labels));
    let mask = TextMask::from_label_render(&labels);
    let result = strict_diff(&reference, &ours, Some(&mask), StrictOptions::default());

    // Besides the verdict: how far any pixel is from the reference on white.
    let on_white = |p: &image::Rgba<u8>| {
        let a = u32::from(p.0[3]);
        [0, 1, 2].map(|i| ((u32::from(p.0[i]) * a + 255 * (255 - a) + 127) / 255) as u8)
    };
    let (mut worst, mut differing) = (0u8, 0usize);
    for (a, b) in reference.pixels().zip(ours.pixels()) {
        let (a, b) = (on_white(a), on_white(b));
        let d = (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
        worst = worst.max(d);
        differing += usize::from(d > 0);
    }
    Ok(format!(
        "{}\t{}\t{}x{}\t{}\t{:.4}\t{}\t{}\t{}\t{}",
        capture.stem,
        capture.page,
        w,
        h,
        if result.pass { "pass" } else { "FAIL" },
        result.score,
        result.hard_pixels,
        result.failed_text_regions(),
        differing,
        worst
    ))
}

fn main() {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let Some(dir) = args.next() else {
        eprintln!("usage: canvas_diff <captures-dir> <corpus-dir>...");
        std::process::exit(2);
    };
    let corpora: Vec<PathBuf> = args.collect();
    let fonts = Fonts::bundled();
    let mut captures: Vec<Capture> = std::fs::read_dir(&dir)
        .map(|entries| entries.filter_map(|e| parse(&e.ok()?.path())).collect())
        .unwrap_or_default();
    captures.sort_by(|a, b| (&a.stem, a.page).cmp(&(&b.stem, b.page)));
    println!("file\tpage\tcompared\tstrict\tscore\thard_pixels\tfailed_text_regions\tpixels_differing\tworst_channel_delta");
    let mut failed = captures.is_empty();
    for capture in &captures {
        match compare(capture, &corpora, &fonts) {
            Ok(line) => {
                failed |= line.contains("\tFAIL\t");
                println!("{line}");
            }
            Err(error) => {
                failed = true;
                println!("{}\t{}\terror: {error}", capture.stem, capture.page);
            }
        }
    }
    std::process::exit(i32::from(failed));
}
