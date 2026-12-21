//! The server's environment for a judged run: the auth judge's settings (its
//! fake sign-in providers, the test clock, quotas, rate buckets) plus the
//! sync bucket this judge needs (08 "Settings", `DIAGROVE_RATE_SYNC`).

use std::path::Path;

use diagrove_authjudge::setup::Setup;

/// New sync sockets per user a minute. Above the 08 default (60/60) so the
/// randomised runs, which reconnect often, meet it only in the case about it.
pub const SYNC_RATE_COUNT: usize = 120;
pub const SYNC_RATE: &str = "120/60";

/// The environment file `env` writes.
pub fn env_file(setup: &Setup) -> String {
    let mut out = setup.env_file().replace(
        "Written by `diagrove-authjudge env`",
        "Written by `diagrove-syncjudge env` (from the auth judge's settings)",
    );
    out.push_str(
        "# The sync judge (docs/specs/12-evals.md, C1 to C11): new sync sockets per user.\n",
    );
    out.push_str(&format!("DIAGROVE_RATE_SYNC={SYNC_RATE}\n"));
    out
}

/// Reads an environment file and checks it is one this judge wrote.
pub fn read(path: &Path) -> Result<Setup, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if !text
        .lines()
        .any(|l| l.trim() == format!("DIAGROVE_RATE_SYNC={SYNC_RATE}"))
    {
        return Err(format!(
            "{} does not set DIAGROVE_RATE_SYNC={SYNC_RATE}; write it with `diagrove-syncjudge env`",
            path.display()
        ));
    }
    Setup::from_env_file(path)
}

/// The variables of the file as pairs, for starting a server process.
pub fn pairs(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let v = if let Some(x) = v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
                x.replace("'\\''", "'")
            } else if let Some(x) = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
                x.replace("\\\"", "\"").replace("\\\\", "\\")
            } else {
                v.to_owned()
            };
            out.push((k.trim().to_owned(), v));
        }
    }
    Ok(out)
}
