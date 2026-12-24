//! The server's environment for a judged run: the auth judge's settings (its
//! fake sign-in providers, the test clock) with the quotas and rate buckets
//! this judge needs. Every case signs in its own people, so the per-user
//! buckets are met only by the case about them.

use std::path::Path;

use diagrove_authjudge::setup::Setup;

/// Batches (saves) per user a minute: 09 "Batch", "each batch counts as one
/// save". High enough for a case's own batches, low enough to reach.
pub const SAVE_RATE_COUNT: usize = 120;
pub const SAVE_RATE: &str = "120/60";
pub const CREATE_RATE: &str = "60/60";
pub const TOKEN_RATE: &str = "600/60";
pub const SYNC_RATE: &str = "120/60";
pub const QUOTA_DOCUMENTS: u64 = 50;

/// A `Setup` with this judge's quota.
pub fn generate(public_url: &str, oidc_port: u16, github_port: u16) -> Setup {
    let mut s = Setup::generate(public_url, oidc_port, github_port);
    s.quota_documents = QUOTA_DOCUMENTS;
    s
}

/// The environment file `env` writes.
pub fn env_file(setup: &Setup) -> String {
    let mut out = String::new();
    for line in setup.env_file().lines() {
        let line = line.replace(
            "Written by `diagrove-authjudge env`",
            "Written by `diagrove-agentjudge env` (from the auth judge's settings)",
        );
        let key = line.split('=').next().unwrap_or("");
        match key {
            "DIAGROVE_RATE_SAVE" => out.push_str(&format!("DIAGROVE_RATE_SAVE={SAVE_RATE}\n")),
            "DIAGROVE_RATE_CREATE" => {
                out.push_str(&format!("DIAGROVE_RATE_CREATE={CREATE_RATE}\n"));
            }
            "DIAGROVE_RATE_TOKEN" => out.push_str(&format!("DIAGROVE_RATE_TOKEN={TOKEN_RATE}\n")),
            _ => {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out.push_str(
        "# The agent judge (docs/specs/12-evals.md, A2 and A3): new sync sockets per user.\n",
    );
    out.push_str(&format!("DIAGROVE_RATE_SYNC={SYNC_RATE}\n"));
    out
}

/// Reads an environment file and checks it is one this judge wrote.
pub fn read(path: &Path) -> Result<Setup, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    for need in [
        format!("DIAGROVE_RATE_SAVE={SAVE_RATE}"),
        format!("DIAGROVE_RATE_TOKEN={TOKEN_RATE}"),
        format!("DIAGROVE_QUOTA_DOCUMENTS={QUOTA_DOCUMENTS}"),
    ] {
        if !text.lines().any(|l| l.trim() == need) {
            return Err(format!(
                "{} does not set {need}; write it with `diagrove-agentjudge env`",
                path.display()
            ));
        }
    }
    Setup::from_env_file(path)
}
