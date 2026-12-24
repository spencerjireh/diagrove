//! `diagrove layout`: arrange the shapes of a page of a `.drawio` file
//! (docs/specs/09-agent-api.md, "Batch", the `Layout` operation).

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use diagrove_layout::{Algorithm, Direction, Layout, Spacing};
use diagrove_replica::Replica;

/// The peer every run uses, as `apply` does.
const PEER: u64 = 1;

/// Exit status when the layout or one of its operations is refused.
const REFUSED: u8 = 2;

pub struct Args<'a> {
    pub input: &'a Path,
    pub output: &'a Path,
    pub algorithm: &'a str,
    pub direction: &'a str,
    /// Page number, starting at 1.
    pub page: usize,
    /// The shapes to arrange; all top-level shapes without it.
    pub ids: Option<Vec<String>>,
    pub node: f64,
    pub rank: f64,
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let algorithm = match args.algorithm {
        "layered" => Algorithm::Layered,
        "tree" => Algorithm::Tree,
        "grid" => Algorithm::Grid,
        other => {
            return Err(format!(
                "unknown algorithm {other:?}: layered, tree or grid"
            ))
        }
    };
    let direction = match args.direction {
        "down" => Direction::Down,
        "right" => Direction::Right,
        "up" => Direction::Up,
        "left" => Direction::Left,
        other => {
            return Err(format!(
                "unknown direction {other:?}: down, right, up or left"
            ))
        }
    };
    let import = crate::load(args.input)?;
    let mut replica = Replica::from_document(&import.document, PEER)
        .map_err(|e| format!("{}: {e}", args.input.display()))?;
    let keys: Vec<&str> = replica.page_keys().collect();
    let key = args
        .page
        .checked_sub(1)
        .and_then(|i| keys.get(i))
        .ok_or_else(|| {
            format!(
                "page {} does not exist; the file has {} page(s)",
                args.page,
                keys.len()
            )
        })?
        .to_string();
    let request = Layout {
        page: key.clone(),
        ids: args.ids.clone(),
        algorithm,
        direction,
        spacing: Spacing {
            node: args.node,
            rank: args.rank,
        },
    };
    let page = replica.page(&key).expect("the key is one of the replica's");
    let ops = match diagrove_layout::plan_page(page, &request) {
        Ok(ops) => ops,
        Err(error) => {
            eprintln!("error: layout refused: {error}");
            return Ok(ExitCode::from(REFUSED));
        }
    };
    let count = ops.len();
    if let Err(error) = replica.transact(ops) {
        eprintln!("error: an operation of the layout was refused: {error:?}");
        return Ok(ExitCode::from(REFUSED));
    }
    let text = diagrove_compat_drawio::export(replica.document());
    fs::write(args.output, text)
        .map_err(|e| format!("cannot write {}: {e}", args.output.display()))?;
    eprintln!("{count} operation(s) applied");
    Ok(ExitCode::SUCCESS)
}
