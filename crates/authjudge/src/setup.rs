//! What the judge, its fake providers and the server under test agree on: the
//! URLs, provider ids, OAuth clients and the instance settings the cases
//! assume. `diagrove-authjudge env` writes it as the server's environment, with
//! client secrets generated at that moment; `run --env` reads the same file.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::jwt::random_id;

pub const OIDC: &str = "judgeoidc";
pub const GITHUB: &str = "judgegh";
pub const ADMIN_EMAIL: &str = "admin@judge.test";
/// A second admin, so the judge can delete an admin's own account and keep
/// the first (08: `DIAGROVE_ADMIN_EMAILS` is a comma-separated list).
pub const SECOND_ADMIN_EMAIL: &str = "admin2@judge.test";

#[derive(Clone, Debug)]
pub struct Setup {
    /// `DIAGROVE_PUBLIC_URL`: the base URL the judge drives.
    pub public_url: String,
    /// The loopback host the fake providers listen on.
    pub provider_host: String,
    pub oidc_port: u16,
    pub github_port: u16,
    pub oidc_client_id: String,
    pub oidc_client_secret: String,
    pub github_client_id: String,
    pub github_client_secret: String,
    pub quota_documents: u64,
    pub quota_bytes: u64,
    /// Whether the server's `DIAGROVE_ADMIN_EMAILS` names [`SECOND_ADMIN_EMAIL`]
    /// (an environment file from before it was added does not).
    pub second_admin: bool,
}

impl Setup {
    pub fn generate(public_url: &str, oidc_port: u16, github_port: u16) -> Setup {
        Setup {
            public_url: public_url.trim_end_matches('/').to_owned(),
            provider_host: "127.0.0.1".to_owned(),
            oidc_port,
            github_port,
            oidc_client_id: "diagrove-judge-oidc".to_owned(),
            oidc_client_secret: random_id(24),
            github_client_id: "diagrove-judge-gh".to_owned(),
            github_client_secret: random_id(24),
            quota_documents: 5,
            quota_bytes: 30 * 1024 * 1024,
            second_admin: true,
        }
    }

    pub fn oidc_issuer(&self) -> String {
        format!("http://{}:{}", self.provider_host, self.oidc_port)
    }
    pub fn github_url(&self) -> String {
        format!("http://{}:{}", self.provider_host, self.github_port)
    }
    pub fn github_api_url(&self) -> String {
        format!("{}/api", self.github_url())
    }
    pub fn callback(&self, provider: &str) -> String {
        format!("{}/auth/{provider}/callback", self.public_url)
    }

    /// The judge's part of the server's environment, in order.
    pub fn env(&self) -> Vec<(String, String)> {
        let o = OIDC.to_ascii_uppercase();
        let g = GITHUB.to_ascii_uppercase();
        let pairs: Vec<(String, String)> = vec![
            ("DIAGROVE_PUBLIC_URL".into(), self.public_url.clone()),
            ("DIAGROVE_TEST_CLOCK".into(), "1".into()),
            (
                "DIAGROVE_ADMIN_EMAILS".into(),
                if self.second_admin {
                    format!("{ADMIN_EMAIL},{SECOND_ADMIN_EMAIL}")
                } else {
                    ADMIN_EMAIL.into()
                },
            ),
            ("DIAGROVE_SIGNUP".into(), "open".into()),
            ("DIAGROVE_PUBLIC_LINKS".into(), "true".into()),
            ("DIAGROVE_TRUSTED_PROXIES".into(), "127.0.0.1,::1".into()),
            (
                "DIAGROVE_QUOTA_DOCUMENTS".into(),
                self.quota_documents.to_string(),
            ),
            ("DIAGROVE_QUOTA_BYTES".into(), self.quota_bytes.to_string()),
            // Small enough that each bucket gives a 429 well inside
            // `--rate-attempts`, large enough that no other case meets one; the
            // per-IP limit is set out of reach because the admin's browser
            // reads after every refused change (the reference stub uses the same).
            ("DIAGROVE_RATE_AUTH".into(), "300/60".into()),
            ("DIAGROVE_RATE_CREATE".into(), "20/60".into()),
            ("DIAGROVE_RATE_SAVE".into(), "30/60".into()),
            ("DIAGROVE_RATE_UPLOAD".into(), "30/60".into()),
            ("DIAGROVE_RATE_SHARE".into(), "30/60".into()),
            ("DIAGROVE_RATE_TOKEN".into(), "50/60".into()),
            ("DIAGROVE_RATE_IP".into(), "100000/60".into()),
            ("DIAGROVE_PROVIDERS".into(), format!("{OIDC},{GITHUB}")),
            (format!("DIAGROVE_PROVIDER_{o}_KIND"), "oidc".into()),
            (format!("DIAGROVE_PROVIDER_{o}_NAME"), "Judge OIDC".into()),
            (format!("DIAGROVE_PROVIDER_{o}_ISSUER"), self.oidc_issuer()),
            (
                format!("DIAGROVE_PROVIDER_{o}_CLIENT_ID"),
                self.oidc_client_id.clone(),
            ),
            (
                format!("DIAGROVE_PROVIDER_{o}_CLIENT_SECRET"),
                self.oidc_client_secret.clone(),
            ),
            (format!("DIAGROVE_PROVIDER_{g}_KIND"), "github".into()),
            (format!("DIAGROVE_PROVIDER_{g}_NAME"), "Judge GitHub".into()),
            (format!("DIAGROVE_PROVIDER_{g}_AUTH_URL"), self.github_url()),
            (
                format!("DIAGROVE_PROVIDER_{g}_API_URL"),
                self.github_api_url(),
            ),
            (
                format!("DIAGROVE_PROVIDER_{g}_CLIENT_ID"),
                self.github_client_id.clone(),
            ),
            (
                format!("DIAGROVE_PROVIDER_{g}_CLIENT_SECRET"),
                self.github_client_secret.clone(),
            ),
        ];
        pairs
    }

    pub fn env_file(&self) -> String {
        let mut out = String::from(
            "# Written by `diagrove-authjudge env` (docs/specs/12-evals.md, \"Accounts and\n\
             # permissions\"). The client secrets were generated just now for the judge's fake\n\
             # providers; they open nothing else. Add DIAGROVE_DATABASE_URL (an empty database),\n\
             # DIAGROVE_DATA_DIR, DIAGROVE_STATIC_DIR and DIAGROVE_SESSION_SECRET before starting\n\
             # the server, and capture its output for `run --server-log`.\n",
        );
        for (k, v) in self.env() {
            out.push_str(&format!("{k}={}\n", quote(&v)));
        }
        out
    }

    pub fn from_env_file(path: &Path) -> Result<Setup, String> {
        let text =
            fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut map = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_owned(), unquote(v.trim()));
            }
        }
        let get = |k: &str| {
            map.get(k)
                .cloned()
                .ok_or_else(|| format!("{} does not set {k}", path.display()))
        };
        let o = OIDC.to_ascii_uppercase();
        let g = GITHUB.to_ascii_uppercase();
        let port = |url: String| -> Result<u16, String> {
            crate::http::Url::parse(&url)
                .map(|u| u.port)
                .ok_or_else(|| format!("not an http URL: {url}"))
        };
        let issuer = get(&format!("DIAGROVE_PROVIDER_{o}_ISSUER"))?;
        let host = crate::http::Url::parse(&issuer)
            .map(|u| u.host)
            .ok_or_else(|| format!("not an http URL: {issuer}"))?;
        Ok(Setup {
            public_url: get("DIAGROVE_PUBLIC_URL")?.trim_end_matches('/').to_owned(),
            provider_host: host,
            oidc_port: port(issuer)?,
            github_port: port(get(&format!("DIAGROVE_PROVIDER_{g}_AUTH_URL"))?)?,
            oidc_client_id: get(&format!("DIAGROVE_PROVIDER_{o}_CLIENT_ID"))?,
            oidc_client_secret: get(&format!("DIAGROVE_PROVIDER_{o}_CLIENT_SECRET"))?,
            github_client_id: get(&format!("DIAGROVE_PROVIDER_{g}_CLIENT_ID"))?,
            github_client_secret: get(&format!("DIAGROVE_PROVIDER_{g}_CLIENT_SECRET"))?,
            quota_documents: get("DIAGROVE_QUOTA_DOCUMENTS")?
                .parse()
                .map_err(|_| "DIAGROVE_QUOTA_DOCUMENTS is not a number")?,
            quota_bytes: get("DIAGROVE_QUOTA_BYTES")?
                .parse()
                .map_err(|_| "DIAGROVE_QUOTA_BYTES is not a number")?,
            second_admin: map.get("DIAGROVE_ADMIN_EMAILS").is_some_and(|v| {
                v.split(',')
                    .any(|e| e.trim().eq_ignore_ascii_case(SECOND_ADMIN_EMAIL))
            }),
        })
    }

    /// Client secrets: a server must never show them.
    pub fn secrets(&self) -> Vec<String> {
        vec![
            self.oidc_client_secret.clone(),
            self.github_client_secret.clone(),
        ]
    }
}

/// A value as sh and zsh read it after `set -a; . ./judge.env`: bare when it
/// is only safe characters, otherwise in single quotes (a `'` inside becomes
/// `'\''`).
fn quote(v: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_-.,:/@%+=".contains(c);
    if !v.is_empty() && v.chars().all(safe) {
        v.to_owned()
    } else {
        format!("'{}'", v.replace('\'', "'\\''"))
    }
}

/// Reads a value [`quote`] wrote, or one in double quotes, or a bare one.
fn unquote(v: &str) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                for d in chars.by_ref() {
                    if d == '\'' {
                        break;
                    }
                    out.push(d);
                }
            }
            '"' => {
                while let Some(d) = chars.next() {
                    match d {
                        '"' => break,
                        '\\' => out.extend(chars.next()),
                        _ => out.push(d),
                    }
                }
            }
            '\\' => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_env_file_reads_back() {
        let s = Setup::generate("http://127.0.0.1:8080", 9101, 9102);
        let dir = std::env::temp_dir().join(format!("authjudge-env-{}", random_id(6)));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("judge.env");
        fs::write(&f, s.env_file()).unwrap();
        let back = Setup::from_env_file(&f).unwrap();
        assert_eq!(back.oidc_client_secret, s.oidc_client_secret);
        assert_eq!(back.github_port, 9102);
        assert_eq!(back.public_url, "http://127.0.0.1:8080");
        assert!(back.second_admin);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn values_with_spaces_are_quoted_and_read_back() {
        let s = Setup::generate("http://127.0.0.1:8080", 9101, 9102);
        let text = s.env_file();
        assert!(text.contains("DIAGROVE_PROVIDER_JUDGEOIDC_NAME='Judge OIDC'\n"));
        for v in ["Judge OIDC", "it's", "a\"b", "plain", "", "$HOME `x`"] {
            assert_eq!(unquote(&quote(v)), v, "{v:?}");
        }
        assert_eq!(unquote("\"Judge OIDC\""), "Judge OIDC");
    }

    /// The file sources in sh: every value comes back as written.
    #[test]
    fn the_env_file_sources_in_sh() {
        let s = Setup::generate("http://127.0.0.1:8080", 9101, 9102);
        let dir = std::env::temp_dir().join(format!("authjudge-sh-{}", random_id(6)));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("judge.env");
        fs::write(&f, s.env_file()).unwrap();
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg("set -a; . \"$1\"; env")
            .arg("sh")
            .arg(&f)
            .output();
        let _ = fs::remove_dir_all(dir);
        let Ok(out) = out else { return };
        assert!(
            out.status.success(),
            "sh: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let env = String::from_utf8_lossy(&out.stdout);
        for (k, v) in s.env() {
            assert!(
                env.lines().any(|l| l == format!("{k}={v}")),
                "{k} does not read back"
            );
        }
    }
}
