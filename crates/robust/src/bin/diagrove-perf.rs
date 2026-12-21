//! One pass of the pipeline on a generated diagram, for memory measurement.
//!
//!   diagrove-perf <cells> <stage>     stage: generate | import | scene | png | svg
//!
//! Runs every stage up to and including `stage` once and prints one line of JSON
//! with the wall time of each stage that ran. `scripts/bench.sh` runs this under
//! the system `time` tool to read the peak resident set size; `generate` is the
//! baseline for the process itself. Timings here are single shots: the measured
//! timings come from the criterion benches.

use std::process::ExitCode;
use std::time::Instant;

use diagrove_render::PngOptions;
use diagrove_robust::synth;
use diagrove_text::Fonts;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cells), Some(stage)) = (
        args.first().and_then(|v| v.parse::<usize>().ok()),
        args.get(1).map(String::as_str),
    ) else {
        eprintln!("usage: diagrove-perf <cells> <generate|import|scene|png|svg>");
        return ExitCode::from(2);
    };
    let order = ["generate", "import", "scene", "png", "svg"];
    let Some(last) = order.iter().position(|s| *s == stage) else {
        eprintln!("unknown stage {stage:?}");
        return ExitCode::from(2);
    };

    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut fields = vec![
        format!("\"cells\":{cells}"),
        format!("\"stage\":\"{stage}\""),
    ];

    let t = Instant::now();
    let text = synth::diagram(cells);
    fields.push(format!("\"input_bytes\":{}", text.len()));
    fields.push(format!("\"generate_ms\":{:.3}", ms(t)));

    if last >= 1 {
        let t = Instant::now();
        let import = diagrove_compat_drawio::import_str(&text).expect("generated file imports");
        fields.push(format!("\"import_ms\":{:.3}", ms(t)));
        if last >= 2 {
            let fonts = Fonts::bundled();
            let t = Instant::now();
            let scene = diagrove_scene::build(&import.document.pages[0], &fonts);
            fields.push(format!("\"scene_ms\":{:.3}", ms(t)));
            fields.push(format!("\"scene_items\":{}", scene.items.len()));
            if last == 3 {
                let t = Instant::now();
                let png = diagrove_render::to_png(&scene, PngOptions::default())
                    .expect("generated diagram renders");
                fields.push(format!("\"png_ms\":{:.3}", ms(t)));
                fields.push(format!("\"png_bytes\":{}", png.len()));
                if let Some((w, h)) = diagrove_robust::png_size(&png) {
                    fields.push(format!("\"width\":{w},\"height\":{h}"));
                }
            }
            if last == 4 {
                let t = Instant::now();
                let svg = diagrove_render::to_svg(&scene);
                fields.push(format!("\"svg_ms\":{:.3}", ms(t)));
                fields.push(format!("\"svg_bytes\":{}", svg.len()));
            }
        }
    }
    println!("{{{}}}", fields.join(","));
    ExitCode::SUCCESS
}
