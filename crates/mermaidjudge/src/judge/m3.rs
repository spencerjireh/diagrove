//! M3: sources that must be refused (kind, line, exit status 2, the error JSON,
//! nothing written) and bad source (06, "Bad source": no crash, no hang, an answer
//! within 5 s for 1 MB, exit status 0 or 2 only).

use crate::corpus::Refused;
use crate::drawn::Drawn;
use crate::drive::{Driver, Ran};
use crate::structure::{Diagram, Refusal};
use std::path::Path;
use std::time::Duration;

/// "a source of 1 MB is answered within 5 s".
pub const LIMIT: Duration = Duration::from_secs(5);

fn refusal(ran: &Ran) -> Result<Refusal, String> {
    serde_json::from_slice(&ran.stdout).map_err(|e| {
        let text = ran.stdout_text();
        let shown: String = text.chars().take(120).collect();
        format!("standard output is not {{\"error\":{{\"kind\",\"line\",\"message\"}}}}: {e} ({shown:?})")
    })
}

pub fn refused(driver: &Driver, r: &Refused, work: &Path) -> Result<(), String> {
    let ran = driver.mermaid(&r.path, true, None, LIMIT)?;
    if ran.timed_out || ran.status != Some(2) {
        return Err(format!(
            "--structure: {}, not exit status 2",
            ran.describe()
        ));
    }
    let body = refusal(&ran)?.error;
    if body.kind != r.expect.kind {
        return Err(format!(
            "kind {}, not {}: {}",
            body.kind.name(),
            r.expect.kind.name(),
            body.message
        ));
    }
    if !r.expect.lines.contains(&body.line) {
        let lines: Vec<String> = r.expect.lines.iter().map(u64::to_string).collect();
        return Err(format!(
            "line {}, not {}: {}",
            body.line,
            lines.join(" or "),
            body.message
        ));
    }
    if body.message.trim().is_empty() {
        return Err("the message is empty".to_owned());
    }
    let wanted = format!("{}: line {}: {}", r.path.display(), body.line, body.message);
    let stderr = ran.stderr_text();
    let wanted = wanted.trim_end();
    if !stderr.lines().any(|l| l.trim_end() == wanted) && stderr.trim_end() != wanted {
        return Err(format!(
            "standard error is {:?}, not {wanted:?}",
            stderr.trim_end()
        ));
    }
    let out = work.join(format!("{}.drawio", r.name));
    let _ = std::fs::remove_file(&out);
    let ran = driver.mermaid(&r.path, true, Some(&out), LIMIT)?;
    if ran.timed_out || ran.status != Some(2) {
        return Err(format!("with -o: {}, not exit status 2", ran.describe()));
    }
    if out.exists() {
        let _ = std::fs::remove_file(&out);
        return Err("with -o: a refused source wrote the file".to_owned());
    }
    let ran = driver.mermaid(&r.path, false, Some(&out), LIMIT)?;
    if ran.timed_out || ran.status != Some(2) {
        return Err(format!(
            "with -o alone: {}, not exit status 2",
            ran.describe()
        ));
    }
    if out.exists() {
        let _ = std::fs::remove_file(&out);
        return Err("with -o alone: a refused source wrote the file".to_owned());
    }
    Ok(())
}

/// One bad source: it is answered in time, with status 0 and a structure (and a file
/// that reads) or with status 2 and an error that names a line of the source.
pub fn answered(
    driver: &Driver,
    label: &str,
    text: &str,
    write: bool,
    work: &Path,
    stem: &str,
) -> Result<(), String> {
    let input = work.join(format!("{stem}.mmd"));
    let out = work.join(format!("{stem}.drawio"));
    std::fs::write(&input, text).map_err(|e| format!("{}: {e}", input.display()))?;
    let _ = std::fs::remove_file(&out);
    let ran = driver.mermaid(&input, true, write.then_some(out.as_path()), LIMIT)?;
    let result = judge_answer(&ran, text, write.then_some(out.as_path()));
    let _ = std::fs::remove_file(&out);
    match result {
        Ok(()) => {
            let _ = std::fs::remove_file(&input);
            Ok(())
        }
        Err(e) => Err(format!(
            "{label}: {e} (the source is kept at {})",
            input.display()
        )),
    }
}

fn judge_answer(ran: &Ran, text: &str, out: Option<&Path>) -> Result<(), String> {
    if ran.timed_out {
        return Err(ran.describe());
    }
    match ran.status {
        Some(0) => {
            serde_json::from_slice::<Diagram>(&ran.stdout).map_err(|e| {
                format!("exit status 0 and standard output is not a structure: {e}")
            })?;
            if let Some(out) = out {
                let bytes = std::fs::read(out)
                    .map_err(|_| "exit status 0 and no file was written".to_owned())?;
                Drawn::read(&bytes)?;
            }
            Ok(())
        }
        Some(2) => {
            let body = refusal(ran)?.error;
            let lines = text.lines().count().max(1) as u64;
            if body.line < 1 || body.line > lines {
                return Err(format!(
                    "the error names line {} of a source of {lines} lines",
                    body.line
                ));
            }
            if out.is_some_and(Path::exists) {
                return Err("a refused source wrote the file".to_owned());
            }
            Ok(())
        }
        _ => Err(format!("{}, not exit status 0 or 2", ran.describe())),
    }
}
