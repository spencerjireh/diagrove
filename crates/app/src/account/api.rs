//! The HTTP API contract of docs/specs/08-collaboration-and-server.md, as the
//! editor uses it: request and response values without any network, the JSON
//! bodies, and the contract's errors in plain words.

use serde::{Deserialize, Deserializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }
}

/// A request for the host to send. `url` is a same-origin path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    pub fn json(self, body: serde_json::Value) -> Self {
        let mut request = self.header("Content-Type", "application/json");
        request.body = Some(body.to_string());
        request
    }

    pub fn drawio(self, text: String) -> Self {
        let mut request = self.header("Content-Type", "application/xml");
        request.body = Some(text);
        request
    }

    /// The value of a header, by case-insensitive name.
    pub fn header_value(&self, name: &str) -> Option<&str> {
        find_header(&self.headers, name)
    }
}

/// What came back. Status 0 means the request never reached a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with_header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    /// A request that failed before any answer (offline, no server, blocked).
    pub fn unreachable() -> Self {
        Self::default()
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        find_header(&self.headers, name)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn parse<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }
}

fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Ids and versions are opaque: accept a JSON string or number and keep text.
fn opaque<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        other => Err(serde::de::Error::custom(format!(
            "expected a string or number, got {other}"
        ))),
    }
}

fn opaque_option<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match Option::<serde_json::Value>::deserialize(d)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s)),
        Some(serde_json::Value::Number(n)) => Ok(Some(n.to_string())),
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected a string or number, got {other}"
        ))),
    }
}

/// A role on a document, strongest first (08, "Roles and sharing").
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    /// Reserved; behaves as a viewer until comments exist.
    Commenter,
    #[default]
    #[serde(other)]
    Viewer,
}

impl Role {
    pub fn parse(text: &str) -> Role {
        match text.trim().to_ascii_lowercase().as_str() {
            "owner" => Role::Owner,
            "editor" => Role::Editor,
            "commenter" => Role::Commenter,
            _ => Role::Viewer,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Editor => "editor",
            Role::Commenter => "commenter",
            Role::Viewer => "viewer",
        }
    }

    /// The word shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Role::Owner => "Owner",
            Role::Editor => "Can edit",
            Role::Commenter | Role::Viewer => "Can view",
        }
    }

    pub fn can_edit(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }

    pub fn is_owner(self) -> bool {
        self == Role::Owner
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Identity {
    pub provider: String,
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Amounts {
    #[serde(default)]
    pub documents: u64,
    #[serde(default)]
    pub bytes: u64,
}

/// `GET /api/me`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Me {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub csrf: String,
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(default)]
    pub usage: Amounts,
    #[serde(default)]
    pub quota: Amounts,
}

impl Me {
    /// The name shown, falling back to the email.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.email
        } else {
            &self.name
        }
    }

    /// One or two letters for the avatar circle.
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self.display_name().split_whitespace().collect();
        let letters: String = match words.as_slice() {
            [] => String::new(),
            [one] => one.chars().take(1).collect(),
            [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
        };
        letters.to_uppercase()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Person {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: Option<String>,
}

/// An entry of `GET /api/documents`, and `GET /api/documents/{id}/meta`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct DocumentMeta {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub owner: Option<Person>,
    #[serde(default)]
    pub role: Role,
    #[serde(deserialize_with = "opaque")]
    pub version: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub size: u64,
}

/// `POST /api/documents` answer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Created {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(deserialize_with = "opaque")]
    pub version: String,
}

/// `PUT /api/documents/{id}` answer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Saved {
    #[serde(deserialize_with = "opaque")]
    pub version: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Grant {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub user: Option<Person>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub pending: bool,
}

impl Grant {
    /// Who the grant is for, as shown: name and email, or the pending email.
    pub fn who(&self) -> String {
        let email = self
            .user
            .as_ref()
            .and_then(|u| u.email.clone())
            .or_else(|| self.email.clone())
            .unwrap_or_default();
        match self.user.as_ref().map(|u| u.name.trim()) {
            Some(name) if !name.is_empty() && !email.is_empty() => format!("{name} <{email}>"),
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => email,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Link {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub revoked: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Token {
    #[serde(deserialize_with = "opaque")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub documents: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Present only in the answer to its creation.
    #[serde(default)]
    pub token: Option<String>,
}

/// The contract's error body, with the extra field of a 409.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ErrorBody {
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, deserialize_with = "opaque_option")]
    pub current_version: Option<String>,
}

/// What went wrong with a request, from the contract's error format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No answer at all.
    Unreachable,
    Unauthenticated,
    Forbidden,
    NotFound,
    Conflict {
        current_version: Option<String>,
    },
    Invalid(String),
    QuotaExceeded,
    /// One request over a size cap (10 MB per save or image).
    TooLarge,
    RateLimited {
        retry_after: Option<u64>,
    },
    Csrf,
    Disabled,
    /// Anything else: the status and the server's message, if any.
    Other {
        status: u16,
        message: String,
    },
}

impl Problem {
    /// Reads a failed response.
    pub fn of(response: &Response) -> Problem {
        let body: ErrorBody = response.parse().unwrap_or_default();
        let retry_after = response
            .header("Retry-After")
            .and_then(|v| v.trim().parse::<u64>().ok());
        match (response.status, body.error.as_str()) {
            (0, _) => Problem::Unreachable,
            (_, "unauthenticated") | (401, _) => Problem::Unauthenticated,
            (_, "csrf") => Problem::Csrf,
            (_, "disabled") => Problem::Disabled,
            (_, "too_large") => Problem::TooLarge,
            (_, "quota_exceeded") | (413, _) => Problem::QuotaExceeded,
            (_, "rate_limited") | (429, _) => Problem::RateLimited { retry_after },
            (_, "conflict") | (409, _) => Problem::Conflict {
                current_version: body.current_version,
            },
            (_, "not_found") | (404, _) => Problem::NotFound,
            (_, "forbidden") | (403, _) => Problem::Forbidden,
            (_, "invalid") | (400, _) | (422, _) => Problem::Invalid(body.message),
            (status, _) => Problem::Other {
                status,
                message: body.message,
            },
        }
    }

    /// The problem in plain words.
    pub fn words(&self) -> String {
        match self {
            Problem::Unreachable => {
                "The server could not be reached. Check your connection and try again.".into()
            }
            Problem::Unauthenticated => "You are signed out. Sign in to continue.".into(),
            Problem::Forbidden => "You do not have permission to do that.".into(),
            Problem::NotFound => {
                "That document was not found, or you do not have access to it.".into()
            }
            Problem::Conflict { .. } => {
                "This document was saved elsewhere since you opened it.".into()
            }
            Problem::Invalid(message) if !message.trim().is_empty() => {
                format!("The server did not accept that: {}", message.trim())
            }
            Problem::Invalid(_) => "The server did not accept that request.".into(),
            Problem::QuotaExceeded => {
                "Your storage is full: you have reached your limit of documents or space. \
                 Delete some documents and try again. Nothing was changed."
                    .into()
            }
            Problem::TooLarge => {
                "The file is too large: the server takes diagrams and images up to 10 MB. \
                 Nothing was changed."
                    .into()
            }
            Problem::RateLimited {
                retry_after: Some(secs),
            } => format!("Too many requests. Try again in {}.", duration_words(*secs)),
            Problem::RateLimited { retry_after: None } => {
                "Too many requests. Wait a moment and try again.".into()
            }
            Problem::Csrf => {
                "The page's security check failed. Reload the page and try again.".into()
            }
            Problem::Disabled => "This account is disabled.".into(),
            Problem::Other { status, message } if !message.trim().is_empty() => {
                format!(
                    "The server answered with an error ({status}): {}",
                    message.trim()
                )
            }
            Problem::Other { status, .. } => {
                format!("The server answered with an error ({status}). Try again later.")
            }
        }
    }
}

/// `90` gives "90 seconds", `120` "2 minutes".
pub fn duration_words(secs: u64) -> String {
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit}")
        } else {
            format!("{n} {unit}s")
        }
    };
    if secs < 90 {
        plural(secs.max(1), "second")
    } else if secs < 90 * 60 {
        plural(secs.div_ceil(60), "minute")
    } else {
        plural(secs.div_ceil(3600), "hour")
    }
}

/// Why a sign-in was refused (`/auth/refused?reason=`), in plain words.
pub fn refusal_words(reason: &str) -> String {
    let words: String = match reason {
        "email_unverified" => "Your account with that provider has no verified email address. \
             Verify your email with the provider, or sign in with another provider."
            .into(),
        "signup_closed" => "Sign-up on this server is by invitation only, and your email \
             address has not been invited. Ask someone who uses this server to share a \
             document with you."
            .into(),
        "domain_blocked" => {
            "Sign-in with email addresses on your domain is not allowed on this server.".into()
        }
        "disabled" => "Your account on this server is disabled.".into(),
        "state_invalid" => "The sign-in took too long or was started in another window. \
             Please try again."
            .into(),
        "provider_error" => {
            "The sign-in provider reported a problem. Please try again later.".into()
        }
        _ => "The sign-in was refused.".into(),
    };
    // Only a refused sign-up leaves no account behind; a disabled or deleted
    // account still exists (08, "Sign-in").
    if matches!(
        reason,
        "email_unverified" | "signup_closed" | "domain_blocked"
    ) {
        format!("{words} No account was created.")
    } else {
        words
    }
}

/// Percent-encodes a query value.
pub fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Percent-encodes a header value such as a title (08, "Conventions"): `%`,
/// control characters and every non-ASCII byte; other ASCII passes unchanged.
pub fn encode_header(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte == b'%' || !(0x20..0x7f).contains(&byte) {
            out.push_str(&format!("%{byte:02X}"));
        } else {
            out.push(byte as char);
        }
    }
    out
}

/// Decodes a percent-encoded query value (`+` as space).
pub fn decode_component(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The value of `key` in a query string (`a=1&b=2`, with or without `?`).
pub fn query_value(query: &str, key: &str) -> Option<String> {
    query
        .trim_start_matches('?')
        .split('&')
        .filter_map(|pair| pair.split_once('=').or(Some((pair, ""))))
        .find(|(k, _)| decode_component(k) == key)
        .map(|(_, v)| decode_component(v))
}

/// A path segment for a URL: ids are opaque, so they are encoded.
pub fn segment(text: &str) -> String {
    encode_component(text)
}

/// RFC 3339 UTC time for a Unix time in seconds.
pub fn rfc3339(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs = unix_secs.rem_euclid(86_400);
    // Civil from days (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// An RFC 3339 time as shown: `2026-12-20 14:03` (UTC), or the text unchanged.
pub fn short_time(text: &str) -> String {
    if text.len() >= 16 && text.as_bytes().get(10) == Some(&b'T') {
        format!("{} {} UTC", &text[..10], &text[11..16])
    } else {
        text.to_owned()
    }
}

/// `1536` gives "1.5 KB".
pub fn bytes_words(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["bytes", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_read_from_the_contract_format() {
        let body = |code: &str| format!(r#"{{"error":"{code}","message":"m"}}"#);
        assert_eq!(
            Problem::of(&Response::new(401, body("unauthenticated"))),
            Problem::Unauthenticated
        );
        assert_eq!(
            Problem::of(&Response::new(413, body("quota_exceeded"))),
            Problem::QuotaExceeded
        );
        assert_eq!(
            Problem::of(&Response::new(403, body("csrf"))),
            Problem::Csrf
        );
        assert_eq!(
            Problem::of(&Response::new(403, body("disabled"))),
            Problem::Disabled
        );
        assert_eq!(
            Problem::of(&Response::new(
                409,
                r#"{"error":"conflict","message":"stale","current_version":7}"#
            )),
            Problem::Conflict {
                current_version: Some("7".into())
            }
        );
        let limited = Response::new(429, body("rate_limited")).with_header("retry-after", "120");
        let problem = Problem::of(&limited);
        assert_eq!(
            problem,
            Problem::RateLimited {
                retry_after: Some(120)
            }
        );
        assert_eq!(
            problem.words(),
            "Too many requests. Try again in 2 minutes."
        );
        assert_eq!(Problem::of(&Response::unreachable()), Problem::Unreachable);
        // A body that is not the contract's still gives words from the status.
        assert_eq!(
            Problem::of(&Response::new(404, "<html>")),
            Problem::NotFound
        );
        assert!(Problem::of(&Response::new(500, ""))
            .words()
            .contains("(500)"));
    }

    #[test]
    fn too_large_is_not_the_quota() {
        let r = Response::new(413, r#"{"error":"too_large","message":"m"}"#);
        assert_eq!(Problem::of(&r), Problem::TooLarge);
        assert!(Problem::TooLarge.words().contains("too large"));
        assert_ne!(Problem::TooLarge.words(), Problem::QuotaExceeded.words());
        assert_eq!(encode_header("Plan B: 50% done"), "Plan B: 50%25 done");
        assert_eq!(encode_header("Café"), "Caf%C3%A9");
        assert_eq!(decode_component("Caf%C3%A9"), "Café");
    }

    #[test]
    fn every_refusal_reason_has_its_own_words() {
        let reasons = [
            "email_unverified",
            "signup_closed",
            "domain_blocked",
            "disabled",
            "state_invalid",
            "provider_error",
        ];
        let words: std::collections::HashSet<String> =
            reasons.iter().map(|r| refusal_words(r)).collect();
        assert_eq!(words.len(), reasons.len());
        assert!(!words.contains(&refusal_words("something-else")));
    }

    #[test]
    fn only_a_refused_signup_says_no_account_was_created() {
        for reason in ["email_unverified", "signup_closed", "domain_blocked"] {
            assert!(
                refusal_words(reason).ends_with("No account was created."),
                "{reason}"
            );
        }
        // A deleted or disabled account still exists.
        for reason in ["disabled", "state_invalid", "provider_error", "other"] {
            assert!(!refusal_words(reason).contains("No account"), "{reason}");
        }
    }

    #[test]
    fn query_values_and_encoding() {
        assert_eq!(
            query_value("?reason=signup_closed&x=1", "reason").as_deref(),
            Some("signup_closed")
        );
        assert_eq!(query_value("doc=a%2Fb", "doc").as_deref(), Some("a/b"));
        assert_eq!(query_value("doc=1", "nope"), None);
        assert_eq!(encode_component("/?doc=a b"), "%2F%3Fdoc%3Da%20b");
        assert_eq!(decode_component("%2F%3Fdoc%3Da%20b+c%"), "/?doc=a b c%");
    }

    #[test]
    fn times_and_sizes() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_798_761_600), "2027-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(short_time("2026-12-20T14:03:09Z"), "2026-12-20 14:03 UTC");
        assert_eq!(bytes_words(999), "999 bytes");
        assert_eq!(bytes_words(1_536), "1.5 KB");
        assert_eq!(bytes_words(500_000_000), "500 MB");
        assert_eq!(duration_words(1), "1 second");
        assert_eq!(duration_words(5400), "2 hours");
    }

    #[test]
    fn bodies_parse_with_numbers_or_strings_for_ids() {
        let list: Vec<DocumentMeta> = serde_json::from_str(
            r#"[{"id":12,"title":"A","owner":{"id":"u1","name":"Ann"},"role":"editor",
                "version":3,"updated_at":"2026-12-20T10:00:00Z","size":120}]"#,
        )
        .unwrap();
        assert_eq!(list[0].id, "12");
        assert_eq!(list[0].version, "3");
        assert_eq!(list[0].role, Role::Editor);
        let grant: Grant = serde_json::from_str(
            r#"{"id":"g","user":null,"email":"x@example.com","role":"viewer","pending":true}"#,
        )
        .unwrap();
        assert_eq!(grant.who(), "x@example.com");
        let me: Me = serde_json::from_str(
            r#"{"id":"u","email":"ann@example.com","name":"Ann Lee","avatar_url":null,
                "admin":false,"csrf":"c","identities":[{"provider":"github","email":"ann@example.com"}],
                "usage":{"documents":1,"bytes":10},"quota":{"documents":200,"bytes":500000000}}"#,
        )
        .unwrap();
        assert_eq!(me.initials(), "AL");
        assert_eq!(Role::parse("Owner"), Role::Owner);
        assert_eq!(Role::parse("??"), Role::Viewer);
    }
}
