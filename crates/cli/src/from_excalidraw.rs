//! `diagrove from-excalidraw`: an Excalidraw scene as a `.drawio` file
//! (docs/specs/07-excalidraw.md, "Contract (M6, first round): import").

use std::fs;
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

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let bytes =
        fs::read(&args.input).map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let imported = diagrove_excalidraw::import(&bytes)
        .map_err(|e| format!("{}: {e}", args.input.display()))?;
    let xml = export_with(
        &imported.document,
        &ExportOptions {
            pages: PageEncoding::Plain,
            ..ExportOptions::default()
        },
    );
    match &args.output {
        Some(path) => {
            fs::write(path, &xml).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        None => print!("{xml}"),
    }
    for note in &imported.notes {
        eprintln!("{note}");
    }
    Ok(ExitCode::SUCCESS)
}
