//! Configuration by `DIAGROVE_*` keys (08, "Server"). The environment wins over a file
//! named by `DIAGROVE_CONFIG_FILE`, which holds `KEY=value` lines.

use base64::Engine;
use diagrove_store::S3Config;
use ipnet::IpNet;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignupMode {
    Open,
    Invite,
    Allowlist,
}

impl SignupMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(SignupMode::Open),
            "invite" => Some(SignupMode::Invite),
            "allowlist" => Some(SignupMode::Allowlist),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            SignupMode::Open => "open",
            SignupMode::Invite => "invite",
            SignupMode::Allowlist => "allowlist",
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProviderKind {
    Oidc { issuer: String },
    Github { auth_url: String, api_url: String },
}

#[derive(Clone)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for ProviderConfig {
    // The client secret is left out on purpose.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// A rate limit: at most `count` requests per `seconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    pub count: u32,
    pub seconds: u32,
}

impl Rate {
    fn parse(s: &str) -> Option<Rate> {
        let (c, w) = s.split_once('/')?;
        let count = c.trim().parse().ok()?;
        let seconds = w.trim().parse().ok()?;
        (count > 0 && seconds > 0).then_some(Rate { count, seconds })
    }
}

/// Limits per bucket (`DIAGROVE_RATE_<BUCKET>`, value `<count>/<seconds>`).
#[derive(Debug, Clone, Copy)]
pub struct Rates {
    /// Sign-in starts per client IP.
    pub auth_start: Rate,
    /// Sign-in callbacks per client IP.
    pub auth_callback: Rate,
    /// Document creation per user.
    pub create: Rate,
    /// Saves and renames per user.
    pub save: Rate,
    /// Image uploads per user.
    pub upload: Rate,
    /// Grant, link and token changes per user.
    pub share: Rate,
    /// Account exports per user (DP-12 F4).
    pub export: Rate,
    /// Every request made with one agent token.
    pub token: Rate,
    /// Every `/api/` and `/auth/` request per client IP.
    pub ip: Rate,
    /// New sync sockets per user, or per IP when anonymous (fifth amendment).
    pub sync: Rate,
}

impl Default for Rates {
    fn default() -> Self {
        let r = |count, seconds| Rate { count, seconds };
        Rates {
            auth_start: r(30, 60),
            auth_callback: r(30, 60),
            create: r(60, 3600),
            save: r(600, 3600),
            upload: r(120, 3600),
            share: r(120, 3600),
            export: r(3, 3600),
            token: r(600, 60),
            ip: r(1200, 60),
            sync: r(60, 60),
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub public_url: Url,
    /// `scheme://host[:port]`, compared with the `Origin` header.
    pub public_origin: String,
    pub database_url: String,
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    pub session_secret: Vec<u8>,
    pub admin_emails: Vec<String>,
    pub signup: SignupMode,
    pub signup_allow: Vec<String>,
    pub public_links: bool,
    pub providers: Vec<ProviderConfig>,
    pub quota_documents: i64,
    pub quota_bytes: i64,
    /// Versions kept per document (`DIAGROVE_HISTORY_VERSIONS`, at least 2): version 1
    /// and the newest others; every stored version counts against `quota_bytes`.
    pub history_versions: i64,
    pub trusted_proxies: Vec<IpNet>,
    /// The Cloudflare part of `trusted_proxies` (the `cloudflare` entry): a request
    /// handed on by one of these addresses takes its client from `CF-Connecting-IP`.
    pub cloudflare_proxies: Vec<IpNet>,
    pub rates: Rates,
    pub listen: SocketAddr,
    pub test_clock: bool,
    /// Images in an S3 bucket (`DIAGROVE_S3_*`); `None` keeps them under `data_dir`.
    pub s3: Option<S3Config>,
    /// Rate-limit counters in Valkey (`DIAGROVE_REDIS_URL`); `None` keeps them in memory.
    pub redis_url: Option<String>,
}

impl std::fmt::Debug for Config {
    // Leaves out the database URL (it may hold a password) and the session secret.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("public_url", &self.public_url.as_str())
            .field("data_dir", &self.data_dir)
            .field("static_dir", &self.static_dir)
            .field("signup", &self.signup)
            .field("public_links", &self.public_links)
            .field("providers", &self.providers)
            .field("quota_documents", &self.quota_documents)
            .field("quota_bytes", &self.quota_bytes)
            .field("history_versions", &self.history_versions)
            .field("listen", &self.listen)
            .field("test_clock", &self.test_clock)
            .field("s3", &self.s3)
            // The URL may carry a password.
            .field("redis", &self.redis_url.is_some())
            .finish_non_exhaustive()
    }
}

pub const MB: i64 = 1024 * 1024;

/// Cloudflare's published edge ranges (<https://www.cloudflare.com/ips-v4> and
/// `ips-v6`, as of 2026-12-21), trusted with the `cloudflare` entry of
/// `DIAGROVE_TRUSTED_PROXIES`.
pub const CLOUDFLARE_RANGES: &[&str] = &[
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "2400:cb00::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2405:b500::/32",
    "2405:8100::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
];

fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_ascii_lowercase())
        .filter(|x| !x.is_empty())
        .collect()
}

fn parse_bool(key: &str, s: &str) -> Result<bool, String> {
    match s.trim() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(format!("{key}: expected true or false, got {other:?}")),
    }
}

/// True when the host is exactly `localhost`, `127.0.0.1` or `[::1]` (08, the test clock
/// and plain-HTTP OIDC issuers).
pub fn is_local_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
        Some(url::Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
        None => false,
    }
}

impl Config {
    /// Reads the process environment, plus the file named by `DIAGROVE_CONFIG_FILE`.
    pub fn from_env() -> Result<Config, String> {
        let mut map = HashMap::new();
        if let Ok(path) = std::env::var("DIAGROVE_CONFIG_FILE") {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("DIAGROVE_CONFIG_FILE {path}: {e}"))?;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    map.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
        for (k, v) in std::env::vars() {
            if k.starts_with("DIAGROVE_") {
                map.insert(k, v);
            }
        }
        Config::from_map(&map)
    }

    pub fn from_map(map: &HashMap<String, String>) -> Result<Config, String> {
        let get = |k: &str| map.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty());
        let req = |k: &str| get(k).ok_or_else(|| format!("{k} is required"));

        let public_url = Url::parse(req("DIAGROVE_PUBLIC_URL")?)
            .map_err(|e| format!("DIAGROVE_PUBLIC_URL: {e}"))?;
        if !matches!(public_url.scheme(), "http" | "https") || public_url.host().is_none() {
            return Err("DIAGROVE_PUBLIC_URL must be an http or https URL".into());
        }
        if public_url.path() != "/" || public_url.query().is_some() {
            return Err("DIAGROVE_PUBLIC_URL must not have a path or query".into());
        }
        let public_origin = public_url.origin().ascii_serialization();

        let secret_text = req("DIAGROVE_SESSION_SECRET")?;
        let session_secret = base64::engine::general_purpose::STANDARD
            .decode(secret_text.trim())
            .or_else(|_| {
                base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(secret_text.trim())
            })
            .or_else(|_| {
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(secret_text.trim())
            })
            .map_err(|_| "DIAGROVE_SESSION_SECRET must be base64".to_string())?;
        if session_secret.len() < 32 {
            return Err("DIAGROVE_SESSION_SECRET must decode to at least 32 bytes".into());
        }

        let signup = match get("DIAGROVE_SIGNUP") {
            None => SignupMode::Invite,
            Some(s) => SignupMode::parse(s.trim())
                .ok_or_else(|| format!("DIAGROVE_SIGNUP: unknown mode {s:?}"))?,
        };
        let public_links = match get("DIAGROVE_PUBLIC_LINKS") {
            None => true,
            Some(s) => parse_bool("DIAGROVE_PUBLIC_LINKS", s)?,
        };

        let mut providers = Vec::new();
        for id in split_list(get("DIAGROVE_PROVIDERS").unwrap_or("")) {
            if !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            {
                return Err(format!("DIAGROVE_PROVIDERS: bad provider id {id:?}"));
            }
            let up = id.to_ascii_uppercase().replace('-', "_");
            let key = |s: &str| format!("DIAGROVE_PROVIDER_{up}_{s}");
            let kind = match req(&key("KIND"))? {
                "oidc" => {
                    let issuer = req(&key("ISSUER"))?.trim_end_matches('/').to_string();
                    let u = Url::parse(&issuer).map_err(|e| format!("{}: {e}", key("ISSUER")))?;
                    // HTTPS, except an issuer on a loopback host (local tests).
                    if !(u.scheme() == "https" || (u.scheme() == "http" && is_local_host(&u))) {
                        return Err(format!(
                            "{}: an OIDC issuer must use https (plain http only on localhost, 127.0.0.1 or [::1])",
                            key("ISSUER")
                        ));
                    }
                    ProviderKind::Oidc { issuer }
                }
                "github" => ProviderKind::Github {
                    auth_url: get(&key("AUTH_URL"))
                        .unwrap_or("https://github.com")
                        .trim_end_matches('/')
                        .to_string(),
                    api_url: get(&key("API_URL"))
                        .unwrap_or("https://api.github.com")
                        .trim_end_matches('/')
                        .to_string(),
                },
                other => return Err(format!("{}: unknown kind {other:?}", key("KIND"))),
            };
            providers.push(ProviderConfig {
                name: get(&key("NAME")).unwrap_or(&id).to_string(),
                client_id: req(&key("CLIENT_ID"))?.to_string(),
                client_secret: req(&key("CLIENT_SECRET"))?.to_string(),
                kind,
                id,
            });
        }

        let int = |k: &str, default: i64| -> Result<i64, String> {
            match get(k) {
                None => Ok(default),
                Some(s) => s
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|v| *v >= 0)
                    .ok_or_else(|| format!("{k}: expected a non-negative integer")),
            }
        };

        let history_versions = int("DIAGROVE_HISTORY_VERSIONS", 100)?;
        if history_versions < 2 {
            return Err("DIAGROVE_HISTORY_VERSIONS must be at least 2".into());
        }

        let mut trusted_proxies = Vec::new();
        let mut cloudflare_proxies: Vec<IpNet> = Vec::new();
        for p in split_list(get("DIAGROVE_TRUSTED_PROXIES").unwrap_or("")) {
            if p == "cloudflare" {
                if cloudflare_proxies.is_empty() {
                    cloudflare_proxies = CLOUDFLARE_RANGES
                        .iter()
                        .map(|r| r.parse().expect("Cloudflare range"))
                        .collect();
                    trusted_proxies.extend(cloudflare_proxies.iter().copied());
                }
                continue;
            }
            let net = p
                .parse::<IpNet>()
                .or_else(|_| p.parse::<IpAddr>().map(IpNet::from))
                .map_err(|_| format!("DIAGROVE_TRUSTED_PROXIES: bad entry {p:?}"))?;
            trusted_proxies.push(net);
        }

        let mut rates = Rates::default();
        // `AUTH` sets both sign-in buckets (starts and callbacks are counted apart).
        if let Some(v) = get("DIAGROVE_RATE_AUTH") {
            let r = Rate::parse(v).ok_or("DIAGROVE_RATE_AUTH: expected <count>/<seconds>")?;
            rates.auth_start = r;
            rates.auth_callback = r;
        }
        for (name, slot) in [
            ("AUTH_START", &mut rates.auth_start),
            ("AUTH_CALLBACK", &mut rates.auth_callback),
            ("CREATE", &mut rates.create),
            ("SAVE", &mut rates.save),
            ("UPLOAD", &mut rates.upload),
            ("SHARE", &mut rates.share),
            ("EXPORT", &mut rates.export),
            ("TOKEN", &mut rates.token),
            ("IP", &mut rates.ip),
            ("SYNC", &mut rates.sync),
        ] {
            let k = format!("DIAGROVE_RATE_{name}");
            if let Some(v) = get(&k) {
                *slot = Rate::parse(v).ok_or_else(|| format!("{k}: expected <count>/<seconds>"))?;
            }
        }

        let listen = get("DIAGROVE_LISTEN")
            .unwrap_or("0.0.0.0:8080")
            .parse::<SocketAddr>()
            .map_err(|e| format!("DIAGROVE_LISTEN: {e}"))?;

        let test_clock = match get("DIAGROVE_TEST_CLOCK") {
            None => false,
            Some(s) => parse_bool("DIAGROVE_TEST_CLOCK", s)?,
        };
        if test_clock && !is_local_host(&public_url) {
            return Err(
                "DIAGROVE_TEST_CLOCK=1 is refused unless the host of DIAGROVE_PUBLIC_URL is localhost, 127.0.0.1 or [::1]"
                    .into(),
            );
        }

        let s3 = match get("DIAGROVE_S3_ENDPOINT") {
            None => None,
            Some(e) => {
                let endpoint =
                    Url::parse(e.trim()).map_err(|err| format!("DIAGROVE_S3_ENDPOINT: {err}"))?;
                if !matches!(endpoint.scheme(), "http" | "https")
                    || endpoint.host().is_none()
                    || endpoint.query().is_some()
                {
                    return Err("DIAGROVE_S3_ENDPOINT must be an http or https URL".into());
                }
                Some(S3Config {
                    endpoint,
                    bucket: req("DIAGROVE_S3_BUCKET")?.trim().to_string(),
                    region: get("DIAGROVE_S3_REGION")
                        .unwrap_or("us-east-1")
                        .trim()
                        .to_string(),
                    access_key: req("DIAGROVE_S3_ACCESS_KEY")?.trim().to_string(),
                    secret_key: req("DIAGROVE_S3_SECRET_KEY")?.trim().to_string(),
                })
            }
        };
        let redis_url = match get("DIAGROVE_REDIS_URL") {
            None => None,
            Some(u) => {
                let parsed = Url::parse(u.trim())
                    .map_err(|_| "DIAGROVE_REDIS_URL must be a redis:// URL".to_string())?;
                if parsed.scheme() != "redis" || parsed.host().is_none() {
                    return Err(
                        "DIAGROVE_REDIS_URL must be a redis:// URL (TLS is not supported)".into(),
                    );
                }
                crate::ratelimit::RateLimiter::with_valkey(u.trim())?;
                Some(u.trim().to_string())
            }
        };

        Ok(Config {
            public_origin,
            public_url,
            database_url: req("DIAGROVE_DATABASE_URL")?.to_string(),
            data_dir: PathBuf::from(req("DIAGROVE_DATA_DIR")?),
            static_dir: PathBuf::from(get("DIAGROVE_STATIC_DIR").unwrap_or("static")),
            session_secret,
            admin_emails: split_list(get("DIAGROVE_ADMIN_EMAILS").unwrap_or("")),
            signup,
            signup_allow: split_list(get("DIAGROVE_SIGNUP_ALLOW").unwrap_or("")),
            public_links,
            providers,
            quota_documents: int("DIAGROVE_QUOTA_DOCUMENTS", 200)?,
            quota_bytes: int("DIAGROVE_QUOTA_BYTES", 500 * MB)?,
            history_versions,
            trusted_proxies,
            cloudflare_proxies,
            rates,
            listen,
            test_clock,
            s3,
            redis_url,
        })
    }

    pub fn https(&self) -> bool {
        self.public_url.scheme() == "https"
    }

    /// An absolute URL on this instance for a local path.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.public_origin, path)
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> HashMap<String, String> {
        [
            ("DIAGROVE_PUBLIC_URL", "http://localhost:8080"),
            ("DIAGROVE_DATABASE_URL", "postgres://x"),
            ("DIAGROVE_DATA_DIR", "/tmp/x"),
            (
                "DIAGROVE_SESSION_SECRET",
                "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=",
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    #[test]
    fn defaults() {
        let c = Config::from_map(&base()).unwrap();
        assert_eq!(c.quota_documents, 200);
        assert_eq!(c.quota_bytes, 500 * MB);
        assert_eq!(c.history_versions, 100);
        assert!(c.public_links);
        assert_eq!(c.signup, SignupMode::Invite);
        assert_eq!(c.public_origin, "http://localhost:8080");
    }

    #[test]
    fn s3_and_valkey() {
        let c = Config::from_map(&base()).unwrap();
        assert!(c.s3.is_none() && c.redis_url.is_none());
        // Empty values (as compose writes for unset variables) mean unset.
        let mut m = base();
        m.insert("DIAGROVE_S3_ENDPOINT".into(), String::new());
        m.insert("DIAGROVE_REDIS_URL".into(), String::new());
        let c = Config::from_map(&m).unwrap();
        assert!(c.s3.is_none() && c.redis_url.is_none());

        m.insert(
            "DIAGROVE_S3_ENDPOINT".into(),
            "http://seaweedfs:8333".into(),
        );
        assert!(Config::from_map(&m)
            .unwrap_err()
            .contains("DIAGROVE_S3_BUCKET"));
        m.insert("DIAGROVE_S3_BUCKET".into(), "diagrove".into());
        m.insert("DIAGROVE_S3_ACCESS_KEY".into(), "ak".into());
        assert!(Config::from_map(&m)
            .unwrap_err()
            .contains("DIAGROVE_S3_SECRET_KEY"));
        m.insert("DIAGROVE_S3_SECRET_KEY".into(), "very-secret".into());
        let c = Config::from_map(&m).unwrap();
        let s3 = c.s3.as_ref().unwrap();
        assert_eq!(s3.region, "us-east-1");
        assert_eq!(s3.endpoint.as_str(), "http://seaweedfs:8333/");
        m.insert("DIAGROVE_S3_ENDPOINT".into(), "ftp://x".into());
        assert!(Config::from_map(&m).is_err());
        m.insert(
            "DIAGROVE_S3_ENDPOINT".into(),
            "http://seaweedfs:8333".into(),
        );

        m.insert(
            "DIAGROVE_REDIS_URL".into(),
            "redis://:pw-secret@valkey:6379/0".into(),
        );
        let c = Config::from_map(&m).unwrap();
        assert_eq!(
            c.redis_url.as_deref(),
            Some("redis://:pw-secret@valkey:6379/0")
        );
        let shown = format!("{c:?}");
        assert!(!shown.contains("pw-secret") && !shown.contains("very-secret"));
        for bad in ["rediss://valkey:6379", "http://valkey", "valkey:6379"] {
            m.insert("DIAGROVE_REDIS_URL".into(), bad.into());
            assert!(Config::from_map(&m).is_err(), "{bad}");
        }
    }

    #[test]
    fn test_clock_needs_localhost() {
        let mut m = base();
        m.insert("DIAGROVE_TEST_CLOCK".into(), "1".into());
        assert!(Config::from_map(&m).unwrap().test_clock);
        m.insert(
            "DIAGROVE_PUBLIC_URL".into(),
            "https://diagrove.example.com".into(),
        );
        assert!(Config::from_map(&m).is_err());
    }

    #[test]
    fn local_hosts_and_http_issuers() {
        for (u, ok) in [
            ("http://localhost:1", true),
            ("http://127.0.0.1", true),
            ("http://[::1]:9", true),
            ("http://127.0.0.2", false),
            ("http://x.localhost", false),
            ("https://example.com", false),
        ] {
            assert_eq!(is_local_host(&Url::parse(u).unwrap()), ok, "{u}");
        }
        let mut m = base();
        for (k, v) in [
            ("DIAGROVE_PROVIDERS", "corp"),
            ("DIAGROVE_PROVIDER_CORP_KIND", "oidc"),
            ("DIAGROVE_PROVIDER_CORP_ISSUER", "http://id.example.com"),
            ("DIAGROVE_PROVIDER_CORP_CLIENT_ID", "c"),
            ("DIAGROVE_PROVIDER_CORP_CLIENT_SECRET", "d"),
        ] {
            m.insert(k.into(), v.into());
        }
        assert!(Config::from_map(&m).is_err());
        m.insert(
            "DIAGROVE_PROVIDER_CORP_ISSUER".into(),
            "http://127.0.0.1:9010".into(),
        );
        assert!(Config::from_map(&m).is_ok());
        m.insert("DIAGROVE_RATE_AUTH".into(), "3/30".into());
        let c = Config::from_map(&m).unwrap();
        assert_eq!(
            c.rates.auth_start,
            Rate {
                count: 3,
                seconds: 30
            }
        );
        assert_eq!(
            c.rates.auth_callback,
            Rate {
                count: 3,
                seconds: 30
            }
        );
    }

    #[test]
    fn cloudflare_preset() {
        let mut m = base();
        m.insert(
            "DIAGROVE_TRUSTED_PROXIES".into(),
            "10.0.0.0/8, Cloudflare".into(),
        );
        let c = Config::from_map(&m).unwrap();
        assert_eq!(c.cloudflare_proxies.len(), CLOUDFLARE_RANGES.len());
        assert_eq!(c.trusted_proxies.len(), CLOUDFLARE_RANGES.len() + 1);
        let cf: IpAddr = "173.245.48.9".parse().unwrap();
        assert!(c.cloudflare_proxies.iter().any(|n| n.contains(&cf)));
        let c = Config::from_map(&base()).unwrap();
        assert!(c.cloudflare_proxies.is_empty() && c.trusted_proxies.is_empty());
        m.insert("DIAGROVE_TRUSTED_PROXIES".into(), "cloudflair".into());
        assert!(Config::from_map(&m).is_err());
    }

    #[test]
    fn short_secret_refused() {
        let mut m = base();
        m.insert("DIAGROVE_SESSION_SECRET".into(), "c2hvcnQ=".into());
        assert!(Config::from_map(&m).is_err());
    }

    #[test]
    fn providers_and_rates() {
        let mut m = base();
        for (k, v) in [
            ("DIAGROVE_PROVIDERS", "github,corp"),
            ("DIAGROVE_PROVIDER_GITHUB_KIND", "github"),
            ("DIAGROVE_PROVIDER_GITHUB_CLIENT_ID", "a"),
            ("DIAGROVE_PROVIDER_GITHUB_CLIENT_SECRET", "b"),
            ("DIAGROVE_PROVIDER_CORP_KIND", "oidc"),
            ("DIAGROVE_PROVIDER_CORP_ISSUER", "https://id.example.com/"),
            ("DIAGROVE_PROVIDER_CORP_CLIENT_ID", "c"),
            ("DIAGROVE_PROVIDER_CORP_CLIENT_SECRET", "d"),
            ("DIAGROVE_PROVIDER_CORP_NAME", "Corp"),
            ("DIAGROVE_RATE_SAVE", "5/10"),
        ] {
            m.insert(k.into(), v.into());
        }
        let c = Config::from_map(&m).unwrap();
        assert_eq!(c.providers.len(), 2);
        assert_eq!(c.providers[1].name, "Corp");
        assert!(
            matches!(&c.providers[1].kind, ProviderKind::Oidc { issuer } if issuer == "https://id.example.com")
        );
        assert!(!format!("{:?}", c.providers[0]).contains("\"b\""));
        assert_eq!(
            c.rates.save,
            Rate {
                count: 5,
                seconds: 10
            }
        );
    }
}
