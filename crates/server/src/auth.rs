//! Who is calling: the session cookie or an agent token (08, "Sessions"; 09, "Tokens"),
//! the CSRF and Origin checks for browser requests, and the client address.

use crate::error::ApiError;
use crate::ratelimit::Bucket;
use crate::AppState;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, Method};
use diagrove_store::{Token, User};
use ipnet::IpNet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use time::Duration;

pub const SESSION_COOKIE: &str = "diagrove_session";
pub const CSRF_HEADER: &str = "x-diagrove-csrf";
pub const IDLE_EXPIRY_DAYS: i64 = 14;
pub const ABSOLUTE_EXPIRY_DAYS: i64 = 30;

#[derive(Debug, Clone)]
pub enum Via {
    Session { id_hash: String, csrf: String },
    Token(Token),
}

#[derive(Debug, Clone)]
pub struct Principal {
    pub user: User,
    pub via: Via,
}

impl Principal {
    pub fn token(&self) -> Option<&Token> {
        match &self.via {
            Via::Token(t) => Some(t),
            Via::Session { .. } => None,
        }
    }
    pub fn token_id(&self) -> Option<&str> {
        self.token().map(|t| t.id.as_str())
    }
    /// A read-scope token: may read, never write.
    pub fn read_only(&self) -> bool {
        self.token().is_some_and(|t| t.scope != "edit")
    }
    /// Documents a token is limited to, if any.
    pub fn token_documents(&self) -> Option<&[String]> {
        self.token().and_then(|t| t.documents.as_deref())
    }
    pub fn actor_kind(&self) -> &'static str {
        if self.token().is_some() {
            "token"
        } else {
            "user"
        }
    }
}

/// Request facts every handler may need.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub ip: IpAddr,
    pub user_agent: Option<String>,
}

impl Ctx {
    pub fn ip_string(&self) -> String {
        self.ip.to_string()
    }
    /// The key for per-IP rate limits (an IPv6 client counts by its /64).
    pub fn rate_key(&self) -> String {
        crate::ratelimit::ip_key(self.ip)
    }
}

pub const CF_CONNECTING_IP: &str = "cf-connecting-ip";

/// The caller's address (DP-12 F2). The peer, unless it is a trusted proxy; then
/// `X-Forwarded-For` is walked from the right past trusted proxies to the first address
/// that is not one. When the last trusted hop of that walk (or the peer itself) is a
/// Cloudflare address (`cloudflare` in `DIAGROVE_TRUSTED_PROXIES`), `CF-Connecting-IP`
/// names the client instead, since Cloudflare sets it and a proxy between Cloudflare
/// and the server may have rewritten `X-Forwarded-For`. The header is never read from
/// a request that did not come through a Cloudflare address.
pub fn client_ip(parts: &Parts, state: &AppState) -> IpAddr {
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let forwarded = parts
        .headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok());
    let cf = parts
        .headers
        .get(CF_CONNECTING_IP)
        .and_then(|v| v.to_str().ok());
    pick_client(
        peer,
        forwarded,
        cf,
        &state.config.trusted_proxies,
        &state.config.cloudflare_proxies,
    )
}

/// `client_ip` without the request: the peer, the `X-Forwarded-For` values in order,
/// the `CF-Connecting-IP` value, the trusted ranges and their Cloudflare part.
pub fn pick_client<'a>(
    peer: IpAddr,
    forwarded: impl Iterator<Item = &'a str>,
    cf_connecting_ip: Option<&str>,
    trusted: &[IpNet],
    cloudflare: &[IpNet],
) -> IpAddr {
    let is_trusted = |ip: &IpAddr| trusted.iter().any(|n| n.contains(ip));
    if !is_trusted(&peer) {
        return peer;
    }
    let chain: Vec<IpAddr> = forwarded
        .flat_map(|s| s.split(','))
        .filter_map(|x| x.trim().parse::<IpAddr>().ok())
        .collect();
    let mut hop = peer;
    let mut client = None;
    for ip in chain.into_iter().rev() {
        if is_trusted(&ip) {
            hop = ip;
        } else {
            client = Some(ip);
            break;
        }
    }
    if cloudflare.iter().any(|n| n.contains(&hop)) {
        if let Some(ip) = cf_connecting_ip.and_then(|v| v.trim().parse::<IpAddr>().ok()) {
            return ip;
        }
    }
    client.unwrap_or(hop)
}

pub fn ctx(parts: &Parts, state: &AppState) -> Ctx {
    Ctx {
        ip: client_ip(parts, state),
        user_agent: parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(512).collect()),
    }
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, rest) = v.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| rest.trim())
}

pub fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// Checks `X-Diagrove-CSRF` and, when present, `Origin`.
pub fn check_csrf(headers: &HeaderMap, expected: &str, state: &AppState) -> Result<(), ApiError> {
    // Every Origin header sent must be ours.
    if headers
        .get_all(header::ORIGIN)
        .iter()
        .any(|o| o.as_bytes() != state.config.public_origin.as_bytes())
    {
        return Err(ApiError::csrf());
    }
    let given = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if given.is_empty() || !crate::crypto::ct_eq(given.as_bytes(), expected.as_bytes()) {
        return Err(ApiError::csrf());
    }
    Ok(())
}

/// Resolves the caller. `Ok(None)` when no credentials were sent or the session is
/// gone. Rejects bad or dead tokens, disabled token owners, and browser requests that
/// fail the CSRF check.
pub async fn resolve(parts: &Parts, state: &AppState) -> Result<Option<Principal>, ApiError> {
    if let Some(raw) = bearer(&parts.headers) {
        return resolve_token(parts, state, raw).await.map(Some);
    }
    resolve_session(parts, state).await
}

/// The caller by bearer token alone, for a route that does not accept the session
/// cookie (09 "MCP"). `Ok(None)` when no `Authorization: Bearer` header was sent.
pub async fn resolve_bearer(
    parts: &Parts,
    state: &AppState,
) -> Result<Option<Principal>, ApiError> {
    match bearer(&parts.headers) {
        Some(raw) => resolve_token(parts, state, raw).await.map(Some),
        None => Ok(None),
    }
}

/// A bearer token's principal, or 401 for a revoked, expired or unknown token and 403
/// for a disabled user.
async fn resolve_token(parts: &Parts, state: &AppState, raw: &str) -> Result<Principal, ApiError> {
    let now = state.clock.now();
    let hash = crate::crypto::sha256_hex(raw.as_bytes());
    let token = state
        .store
        .token_by_hash(&hash)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;
    if token.revoked_at.is_some() || token.expires_at.is_some_and(|e| e <= now) {
        return Err(ApiError::unauthenticated());
    }
    let user = state
        .store
        .user(&token.user_id)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;
    if user.disabled() {
        return Err(ApiError::disabled());
    }
    state
        .limiter
        .check(Bucket::Token, &token.id, state.config.rates.token, now)
        .await
        .map_err(ApiError::rate_limited)?;
    if state.store.touch_token(&token.id, now).await? {
        let ip = client_ip(parts, state).to_string();
        crate::audit::record(
            state,
            "token",
            Some(&token.id),
            Some(&ip),
            "token_used",
            Some(&token.id),
            serde_json::json!({"user": user.id}),
        )
        .await;
    }
    Ok(Principal {
        user,
        via: Via::Token(token),
    })
}

/// The caller's browser session, if any. Never looks at `Authorization`.
async fn resolve_session(parts: &Parts, state: &AppState) -> Result<Option<Principal>, ApiError> {
    let now = state.clock.now();
    let Some(sid) = cookie(&parts.headers, SESSION_COOKIE) else {
        return Ok(None);
    };
    let id_hash = crate::crypto::sha256_hex(sid.as_bytes());
    let Some(session) = state.store.session(&id_hash).await? else {
        return Ok(None);
    };
    if session.last_seen_at + Duration::days(IDLE_EXPIRY_DAYS) <= now
        || session.created_at + Duration::days(ABSOLUTE_EXPIRY_DAYS) <= now
    {
        state.store.delete_session(&id_hash).await?;
        return Ok(None);
    }
    let Some(user) = state.store.user(&session.user_id).await? else {
        return Ok(None);
    };
    if user.disabled() {
        state.store.delete_session(&id_hash).await?;
        return Ok(None);
    }
    if !is_safe(&parts.method) {
        check_csrf(&parts.headers, &session.csrf, state)?;
    }
    if now - session.last_seen_at > Duration::seconds(60) {
        let ip = client_ip(parts, state).to_string();
        state.store.touch_session(&id_hash, now, Some(&ip)).await?;
    }
    Ok(Some(Principal {
        user,
        via: Via::Session {
            id_hash,
            csrf: session.csrf,
        },
    }))
}

/// A signed-in caller, by session or token.
pub struct Auth(pub Principal, pub Ctx);
/// Any caller.
pub struct MaybeAuth(pub Option<Principal>, pub Ctx);
/// Any caller on a route open to anyone (08, fourth amendment): the `Authorization`
/// header is ignored, so a token, live or dead, is answered as signed out; only the
/// session cookie counts.
pub struct PublicAuth(pub Option<Principal>, pub Ctx);
/// A signed-in caller with a browser session; tokens are refused.
pub struct SessionAuth(pub Principal, pub Ctx);
/// An admin with a browser session.
pub struct AdminAuth(pub Principal, pub Ctx);

impl FromRequestParts<AppState> for MaybeAuth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let p = resolve(parts, state).await?;
        Ok(MaybeAuth(p, ctx(parts, state)))
    }
}

impl FromRequestParts<AppState> for PublicAuth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let p = resolve_session(parts, state).await?;
        Ok(PublicAuth(p, ctx(parts, state)))
    }
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let p = resolve(parts, state)
            .await?
            .ok_or_else(ApiError::unauthenticated)?;
        Ok(Auth(p, ctx(parts, state)))
    }
}

impl FromRequestParts<AppState> for SessionAuth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let p = resolve(parts, state)
            .await?
            .ok_or_else(ApiError::unauthenticated)?;
        if p.token().is_some() {
            return Err(ApiError::forbidden("agent tokens cannot use this route"));
        }
        Ok(SessionAuth(p, ctx(parts, state)))
    }
}

impl FromRequestParts<AppState> for AdminAuth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let SessionAuth(p, c) = SessionAuth::from_request_parts(parts, state).await?;
        if !p.user.admin {
            return Err(ApiError::forbidden("admins only"));
        }
        Ok(AdminAuth(p, c))
    }
}

/// `Set-Cookie` value for a new session.
pub fn session_cookie(value: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age={}",
        ABSOLUTE_EXPIRY_DAYS * 86400
    )
}

pub fn clear_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::pick_client;
    use ipnet::IpNet;
    use std::net::IpAddr;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn nets(v: &[&str]) -> Vec<IpNet> {
        v.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn client_address_through_cloudflare() {
        let cf = nets(&["173.245.48.0/20", "2400:cb00::/32"]);
        let mut trusted = nets(&["172.16.0.0/12"]);
        trusted.extend(cf.iter().copied());
        let traefik = ip("172.18.0.5");
        let pick =
            |peer, xff: &[&str], cfh| pick_client(peer, xff.iter().copied(), cfh, &trusted, &cf);

        // Cloudflare, then Traefik: the client from CF-Connecting-IP.
        assert_eq!(
            pick(
                traefik,
                &["198.51.100.7, 173.245.48.9"],
                Some("198.51.100.7")
            ),
            ip("198.51.100.7")
        );
        // Traefik replaced X-Forwarded-For with the edge address only.
        assert_eq!(
            pick(traefik, &["173.245.48.9"], Some("2001:db8::1")),
            ip("2001:db8::1")
        );
        // Without the header, the rightmost untrusted forwarded address.
        assert_eq!(
            pick(traefik, &["6.6.6.6, 198.51.100.7, 173.245.48.9"], None),
            ip("198.51.100.7")
        );
        // Straight from Cloudflare (no Traefik).
        assert_eq!(
            pick(ip("2400:cb00::1"), &[], Some("198.51.100.8")),
            ip("198.51.100.8")
        );
        // Through Traefik but not through Cloudflare (the origin reached directly):
        // the header is the client's own and is ignored, even with a forged edge entry.
        assert_eq!(
            pick(
                traefik,
                &["173.245.48.9, 203.0.113.9"],
                Some("198.51.100.7")
            ),
            ip("203.0.113.9")
        );
        // An untrusted peer is the client, whatever it sends.
        assert_eq!(
            pick(ip("203.0.113.9"), &["198.51.100.7"], Some("198.51.100.7")),
            ip("203.0.113.9")
        );
        // A bad header falls back to the forwarded chain.
        assert_eq!(
            pick(
                traefik,
                &["198.51.100.7, 173.245.48.9"],
                Some("not an address")
            ),
            ip("198.51.100.7")
        );
        // Without the Cloudflare preset the header is never read.
        assert_eq!(
            pick_client(
                traefik,
                ["198.51.100.7, 173.245.48.9"].into_iter(),
                Some("192.0.2.1"),
                &nets(&["172.16.0.0/12"]),
                &[],
            ),
            ip("173.245.48.9")
        );
    }
}
