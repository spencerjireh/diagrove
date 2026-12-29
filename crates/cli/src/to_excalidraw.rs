//! `diagrove to-excalidraw`: a page of a `.drawio` file as an Excalidraw scene
//! (docs/specs/07-excalidraw.md, "Contract (M6, third round): export").

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A .drawio file
    input: PathBuf,
    /// Page number, starting at 1
    #[arg(long, default_value_t = 1)]
    page: usize,
    /// Write the scene to this file instead of standard output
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
    let import = crate::load(&args.input).map_err(one_line)?;
    let pages = &import.document.pages;
    let page = args
        .page
        .checked_sub(1)
        .and_then(|i| pages.get(i))
        .ok_or_else(|| {
            one_line(format!(
                "{}: no page {} (the file has {})",
                args.input.display(),
                args.page,
                pages.len()
            ))
        })?;
    let exported = diagrove_excalidraw::export(page);
    match &args.output {
        Some(path) => fs::write(path, &exported.scene)
            .map_err(|e| one_line(format!("cannot write {}: {e}", path.display())))?,
        None => {
            let mut out = std::io::stdout().lock();
            out.write_all(exported.scene.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|e| one_line(format!("cannot write the output: {e}")))?;
        }
    }
    // A reader of standard error that went away is not a failure of the export.
    let mut err = std::io::stderr().lock();
    for note in &exported.notes {
        if writeln!(err, "{note}").is_err() {
            break;
        }
    }
    Ok(ExitCode::SUCCESS)
}
