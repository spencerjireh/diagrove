//! `diagrove from-excalidraw`: an Excalidraw scene as a `.drawio` file
//! (docs/specs/07-excalidraw.md, "Contract (M6, first round): import").

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use diagrove_compat_drawio::{export_with, ExportOptions, PageEncoding};

#[derive(clap::Args)]
pub struct Args {
    /// An .excalidraw file, or an SVG or PNG exported from Excalidraw with the scene
    /// embedded
    input: PathBuf,
    /// Write the .drawio file here instead of standard output
    #[arg(short, long)]
    output: Option<PathBuf>,
}

/// A message as one line: control characters (a file name may hold a line break)
/// are written as `?`.
fn one_line(message: String) -> String {
    message
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let bytes = fs::read(&args.input)
        .map_err(|e| one_line(format!("cannot read {}: {e}", args.input.display())))?;
    let imported = diagrove_excalidraw::import(&bytes)
        .map_err(|e| one_line(format!("{}: {e}", args.input.display())))?;
    let xml = export_with(
        &imported.document,
        &ExportOptions {
            pages: PageEncoding::Plain,
            ..ExportOptions::default()
        },
    );
    match &args.output {
        Some(path) => {
            fs::write(path, &xml)
                .map_err(|e| one_line(format!("cannot write {}: {e}", path.display())))?;
        }
        None => {
            let mut out = std::io::stdout().lock();
            out.write_all(xml.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|e| one_line(format!("cannot write the output: {e}")))?;
        }
    }
    // A reader of standard error that went away is not a failure of the import.
    let mut err = std::io::stderr().lock();
    for note in &imported.notes {
        if writeln!(err, "{note}").is_err() {
            break;
        }
    }
    Ok(ExitCode::SUCCESS)
}
