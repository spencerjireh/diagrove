//! `diagrove to-mermaid`: a page of a `.drawio` file as a Mermaid flowchart source
//! (docs/specs/06-mermaid.md, "Contract (M5, fourth round): export of native shapes").

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A .drawio file
    input: PathBuf,
    /// Page number, starting at 1
    #[arg(long, default_value_t = 1)]
    page: usize,
    /// Write the source to this file instead of standard output
    #[arg(short, long)]
    output: Option<PathBuf>,
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let import = crate::load(&args.input)?;
    let pages = &import.document.pages;
    let page = args
        .page
        .checked_sub(1)
        .and_then(|i| pages.get(i))
        .ok_or_else(|| {
            format!(
                "{}: no page {} (the file has {})",
                args.input.display(),
                args.page,
                pages.len()
            )
        })?;
    let exported = diagrove_mermaid::export::flowchart(page);
    match &args.output {
        Some(path) => fs::write(path, &exported.source)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?,
        None => print!("{}", exported.source),
    }
    for id in &exported.left_out {
        eprintln!("left out edge {id}");
    }
    Ok(ExitCode::SUCCESS)
}
