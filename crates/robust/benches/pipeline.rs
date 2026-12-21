//! Timing of import, scene build, PNG render and SVG output on generated diagrams
//! of 100, 1,000 and 5,000 cells (`diagrove_robust::synth::diagram`).
//!
//! Run through `scripts/bench.sh`, which also collects the results into one JSON
//! file. Each stage is timed on its own, with the input of the stage prepared
//! outside the timed section.

use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use diagrove_render::PngOptions;
use diagrove_robust::synth;
use diagrove_text::Fonts;

const SIZES: [usize; 3] = [100, 1000, 5000];

fn pipeline(c: &mut Criterion) {
    let fonts = Fonts::bundled();
    for cells in SIZES {
        let text = synth::diagram(cells);
        let import = diagrove_compat_drawio::import_str(&text).expect("generated file imports");
        let page = &import.document.pages[0];
        let scene = diagrove_scene::build(page, &fonts);

        let mut group = c.benchmark_group("pipeline");
        if cells >= 1000 {
            group.sample_size(10);
            group.measurement_time(Duration::from_secs(10));
        } else {
            group.sample_size(30);
        }
        group.bench_with_input(BenchmarkId::new("import", cells), &text, |b, text| {
            b.iter(|| diagrove_compat_drawio::import_str(black_box(text)).unwrap());
        });
        group.bench_with_input(BenchmarkId::new("scene", cells), page, |b, page| {
            b.iter(|| diagrove_scene::build(black_box(page), &fonts));
        });
        group.bench_with_input(BenchmarkId::new("png", cells), &scene, |b, scene| {
            b.iter(|| diagrove_render::to_png(black_box(scene), PngOptions::default()).unwrap());
        });
        group.bench_with_input(BenchmarkId::new("svg", cells), &scene, |b, scene| {
            b.iter(|| diagrove_render::to_svg(black_box(scene)));
        });
        group.finish();
    }
}

criterion_group!(benches, pipeline);
criterion_main!(benches);
