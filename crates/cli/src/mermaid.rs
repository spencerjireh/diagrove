//! `diagrove mermaid`: a Mermaid source to its structure or to a `.drawio` file
//! (docs/specs/06-mermaid.md, "Contract (M5)").

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use diagrove_model::Document;
use diagrove_text::Fonts;

/// Exit status when the source is refused.
const REFUSED: u8 = 2;

#[derive(clap::Args)]
pub struct Args {
    /// A Mermaid source file (.mmd)
    input: PathBuf,
    /// Write the diagram as a .drawio file of one page
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Print the structure as JSON; for a refused source, the error as JSON
    #[arg(long)]
    structure: bool,
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    if args.output.is_none() && !args.structure {
        return Err("nothing to do: give --output, --structure or both".to_owned());
    }
    let source = fs::read_to_string(&args.input)
        .map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let refused = |e: &diagrove_mermaid::Error| {
        if args.structure {
            println!("{}", json(&ErrorBody { error: e }));
        }
        eprintln!("{}: {e}", args.input.display());
        Ok(ExitCode::from(REFUSED))
    };
    let Some(output) = &args.output else {
        return match diagrove_mermaid::structure(&source) {
            Ok(d) => {
                println!("{}", json(&d));
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => refused(&e),
        };
    };
    match diagrove_mermaid::render(&source, &Fonts::bundled()) {
        Ok(r) => {
            let document = Document {
                pages: vec![r.page],
                ..Document::default()
            };
            fs::write(output, diagrove_compat_drawio::export(&document))
                .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
            if args.structure {
                println!("{}", json(&r.structure));
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => refused(&e),
    }
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    error: &'a diagrove_mermaid::Error,
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string_pretty(v).expect("the structure serialises")
}
