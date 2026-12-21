//! Lists how a saved `.drawio` file differs from the file it was opened from, with
//! the comparison `diagrove roundtrip` uses (`diagrove_parity::roundtrip::xml`):
//! one line per difference, `class<TAB>kind<TAB>path<TAB>detail`. The browser
//! checks in `crates/app/browser-tests` read this to assert that an edit changed
//! the cells it should have and nothing else.
//!
//!   cargo run -p diagrove-app --example saved_diff -- original.drawio saved.drawio

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [original, saved] = args.as_slice() else {
        eprintln!("usage: saved_diff <original.drawio> <saved.drawio>");
        return ExitCode::from(2);
    };
    let read = |path: &String| {
        std::fs::read(path).map_err(|e| {
            eprintln!("cannot read {path}: {e}");
            ExitCode::from(2)
        })
    };
    let (a, b) = match (read(original), read(saved)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(code), _) | (_, Err(code)) => return code,
    };
    match diagrove_parity::roundtrip::xml::compare(&a, &b) {
        Ok(comparison) => {
            for d in &comparison.differences {
                println!(
                    "{}\t{}\t{}\t{}",
                    d.class.label(),
                    d.kind.label(),
                    d.path,
                    d.detail.replace(['\t', '\n'], " ")
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
