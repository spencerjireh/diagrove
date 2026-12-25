//! `diagrove apply`: edit a `.drawio` file with a list of operations
//! (docs/specs/03-document-model.md, "JSON form" and "`diagrove apply`").

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use diagrove_model::Document;
use diagrove_replica::{Op, Replica};

/// The peer every run uses, so generated IDs do not vary between runs.
const PEER: u64 = 1;

/// Exit status when an operation is refused.
const REFUSED: u8 = 2;

/// The page keys of a document, in page order, as a replica of it has them.
pub fn page_keys(document: &Document) -> Vec<String> {
    Replica::from_document(document, PEER)
        .map(|r| r.page_keys().map(str::to_owned).collect())
        .unwrap_or_default()
}

pub fn run(
    input: &Path,
    ops: &Path,
    output: &Path,
    page: Option<usize>,
) -> Result<ExitCode, String> {
    let import = crate::load(input)?;
    let text =
        fs::read_to_string(ops).map_err(|e| format!("cannot read {}: {e}", ops.display()))?;
    let mut list: Vec<Op> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", ops.display()))?;
    let mut replica = Replica::from_document(&import.document, PEER)
        .map_err(|e| format!("{}: {e}", input.display()))?;

    if let Some(number) = page {
        let keys: Vec<&str> = replica.page_keys().collect();
        let key = number
            .checked_sub(1)
            .and_then(|i| keys.get(i))
            .ok_or_else(|| {
                format!(
                    "page {number} does not exist; the file has {} page(s)",
                    keys.len()
                )
            })?
            .to_string();
        for op in &mut list {
            if let Some(field) = page_field(op) {
                field.clone_from(&key);
            }
        }
    }

    for (index, op) in list.into_iter().enumerate() {
        let name = name(&op);
        if let Err(error) = replica.apply(op) {
            eprintln!("error: operation {index} ({name}) refused: {error}");
            if matches!(error, diagrove_replica::OpError::NoPage(_)) {
                let keys: Vec<&str> = replica.page_keys().collect();
                eprintln!("the page keys are {keys:?}; --page N addresses a page by number");
            }
            return Ok(ExitCode::from(REFUSED));
        }
    }

    let text = diagrove_compat_drawio::export(replica.document());
    fs::write(output, text).map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    Ok(ExitCode::SUCCESS)
}

/// A JSON Schema for the operations file.
pub fn schema() -> String {
    let schema = schemars::schema_for!(Vec<Op>);
    serde_json::to_string_pretty(&schema).expect("a schema is plain JSON")
}

/// The operation's name as it appears in JSON.
fn name(op: &Op) -> String {
    match serde_json::to_value(op) {
        Ok(serde_json::Value::Object(map)) => map.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

/// The `page` field of an operation; `AddPage` has none.
fn page_field(op: &mut Op) -> Option<&mut String> {
    match op {
        Op::AddPage { .. } => None,
        Op::CreateElement { page, .. }
        | Op::DeleteElements { page, .. }
        | Op::Move { page, .. }
        | Op::Resize { page, .. }
        | Op::Rotate { page, .. }
        | Op::SetOffset { page, .. }
        | Op::SetStyle { page, .. }
        | Op::ReplaceStyle { page, .. }
        | Op::SetLabel { page, .. }
        | Op::SpliceLabel { page, .. }
        | Op::Reparent { page, .. }
        | Op::Reorder { page, .. }
        | Op::SetTerminal { page, .. }
        | Op::SetWaypoints { page, .. }
        | Op::Group { page, .. }
        | Op::Ungroup { page, .. }
        | Op::Detach { page, .. }
        | Op::SetFlag { page, .. }
        | Op::SetProperty { page, .. }
        | Op::AddLayer { page, .. }
        | Op::RemoveLayer { page, .. }
        | Op::RemovePage { page }
        | Op::RenamePage { page, .. }
        | Op::MovePage { page, .. }
        | Op::SetPageSettings { page, .. } => Some(page),
    }
}
