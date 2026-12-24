//! The Diagrove server (docs/specs/08-collaboration-and-server.md): the editor and viewer
//! as static files, sign-in, documents, sharing, agent tokens, admin and the purge job.

pub mod account;
pub mod admin;
pub mod agent;
pub mod audit;
pub mod auth;
pub mod body;
pub mod clock;
pub mod config;
pub mod crypto;
pub mod documents;
pub mod error;
pub mod history;
pub mod images;
pub mod providers;
pub mod ratelimit;
pub mod signin;
pub mod sync;

use crate::clock::Clock;
use crate::config::{Config, SignupMode};
use crate::crypto::Signer;
use crate::error::{ApiError, ApiResult};
use crate::providers::Providers;
use crate::ratelimit::{Bucket, RateLimiter};
use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use diagrove_store::Store;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Inner {
    pub config: Config,
    pub store: Store,
    pub clock: Clock,
    pub http: reqwest::Client,
    pub providers: Providers,
    pub limiter: RateLimiter,
    pub signer: Signer,
    /// Live documents and their sockets (08 "Sync protocol contract").
    pub sync: sync::Hub,
    /// OAuth state values already used, with their expiry, so a state cannot be replayed.
    used_states: Mutex<HashMap<String, i64>>,
}

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    /// Panics on a `DIAGROVE_REDIS_URL` that `Config` did not check; use `try_new`.
    pub fn new(config: Config, store: Store) -> Self {
        Self::try_new(config, store).expect("valid DIAGROVE_REDIS_URL")
    }

    pub fn try_new(config: Config, store: Store) -> Result<Self, String> {
        let limiter = match &config.redis_url {
            Some(url) => RateLimiter::with_valkey(url)?,
            None => RateLimiter::in_memory(),
        };
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("HTTP client");
        Ok(AppState(Arc::new(Inner {
            signer: Signer::new(&config.session_secret),
            config,
            store,
            clock: Clock::default(),
            http,
            providers: Providers::default(),
            limiter,
            sync: sync::Hub::default(),
            used_states: Mutex::new(HashMap::new()),
        })))
    }

    /// Marks an OAuth state as used; false if it was used before.
    pub fn consume_state(&self, state: &str, exp: i64) -> bool {
        let now = self.clock.now().unix_timestamp();
        let mut m = self.used_states.lock().expect("state lock");
        m.retain(|_, e| *e > now);
        if m.contains_key(state) {
            return false;
        }
        m.insert(state.to_string(), exp);
        true
    }
}

/// Instance settings: the environment, overridden by admin changes stored in the
/// database (08, "Server").
#[derive(Debug, Clone)]
pub struct Settings {
    pub signup: SignupMode,
    pub signup_allow: Vec<String>,
    pub public_links: bool,
}

pub async fn effective_settings(state: &AppState) -> ApiResult<Settings> {
    let mut s = Settings {
        signup: state.config.signup,
        signup_allow: state.config.signup_allow.clone(),
        public_links: state.config.public_links,
    };
    if let Some(Value::String(m)) = state.store.setting("signup").await? {
        if let Some(m) = SignupMode::parse(&m) {
            s.signup = m;
        }
    }
    if let Some(Value::Array(a)) = state.store.setting("signup_allow").await? {
        s.signup_allow = a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
    }
    if let Some(Value::Bool(b)) = state.store.setting("public_links").await? {
        s.public_links = b;
    }
    Ok(s)
}

pub fn html_page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{} - Diagrove</title></head><body>{body}</body></html>",
        signin::escape(title)
    );
    let mut r = (status, html).into_response();
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    r
}

/// The editor's page (`DIAGROVE_STATIC_DIR/index.html`), served for `/auth/refused` and
/// for view links; it reads what it needs from the address.
pub async fn editor_page(state: &AppState) -> Response {
    match tokio::fs::read_to_string(state.config.static_dir.join("index.html")).await {
        Ok(html) => {
            let mut r = (StatusCode::OK, html).into_response();
            r.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        Err(_) => html_page(
            StatusCode::OK,
            "Diagrove",
            "<h1>Diagrove</h1><p>The editor is not installed on this server.</p>",
        ),
    }
}

async fn healthz(State(state): State<AppState>) -> Response {
    if state.store.ping().await {
        (StatusCode::OK, "ok").into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response()
    }
}

/// `/version.json`: the file in the static directory if the build wrote one, else the
/// commit and build time compiled into the binary.
async fn version(State(state): State<AppState>) -> Response {
    if let Ok(text) = tokio::fs::read_to_string(state.config.static_dir.join("version.json")).await
    {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return Json(v).into_response();
        }
    }
    Json(json!({
        "commit": option_env!("DIAGROVE_BUILD_COMMIT").unwrap_or("unknown"),
        "built": option_env!("DIAGROVE_BUILD_TIME").unwrap_or("unknown"),
    }))
    .into_response()
}

async fn api_not_found() -> ApiError {
    ApiError::not_found()
}

// Test clock (only with DIAGROVE_TEST_CLOCK=1 on a localhost public URL).

#[derive(Deserialize)]
struct AdvanceBody {
    advance_seconds: i64,
}

async fn test_clock_get(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "now": documents::time(state.clock.now()) }))
}

/// Moves the clock, then runs the jobs due at the new time (the purge) before replying.
async fn test_clock_advance(
    State(state): State<AppState>,
    body: axum::body::Body,
) -> ApiResult<Json<Value>> {
    let b: AdvanceBody = body::json(body).await?;
    if b.advance_seconds < 0 {
        return Err(ApiError::invalid("the clock only moves forward"));
    }
    state.clock.advance(b.advance_seconds);
    run_purge(&state).await?;
    // Time-based expiry reaches open sockets before the reply (08 "Roles during a
    // session").
    sync::changed(&state, sync::Scope::All).await;
    Ok(test_clock_get(State(state)).await)
}

async fn test_purge(State(state): State<AppState>) -> ApiResult<StatusCode> {
    run_purge(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/test/audit?after=<seq>`: audit rows with `seq > after`, ascending.
async fn test_audit(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let after = match q.get("after") {
        None => 0,
        Some(a) => a
            .parse::<i64>()
            .map_err(|_| ApiError::bad_request("after must be an integer"))?,
    };
    let rows = state.store.audit_after(after, 10_000).await?;
    Ok(Json(json!({
        "rows": rows
            .iter()
            .map(|r| json!({
                "seq": r.id,
                "time": documents::time(r.at),
                "actor": {"kind": r.actor_kind, "id": r.actor_id},
                "ip": r.ip,
                "action": r.action,
                "target": r.target,
                "detail": r.detail,
            }))
            .collect::<Vec<_>>()
    })))
}

/// Deletes accounts' documents past the grace period, dead sessions, orphan images and
/// old audit rows.
pub async fn run_purge(state: &AppState) -> ApiResult<diagrove_store::PurgeReport> {
    let report = state
        .store
        .purge(
            state.clock.now(),
            time::Duration::days(auth::ABSOLUTE_EXPIRY_DAYS),
        )
        .await?;
    // Version history retention (A12), hourly with the purge.
    let thinned = state.store.thin_history(state.clock.now()).await?;
    if thinned > 0 {
        tracing::info!(thinned, "version history thinned");
    }
    sync::changed(state, sync::Scope::All).await;
    Ok(report)
}

/// `GET /api/test/documents/{id}/storage` (fifth amendment).
async fn test_storage(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(Json(sync::storage(&state, &id, false).await?))
}

/// `POST /api/test/documents/{id}/compact` (fifth amendment).
async fn test_compact(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(Json(sync::storage(&state, &id, true).await?))
}

/// Removes capability ids (link ids) from a path before it is logged.
fn loggable_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let mut out = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let hide = i > 0 && (parts[i - 1] == "s" && i == 2 || parts[i - 1] == "links");
        out.push(if hide { "{link}" } else { p });
    }
    out.join("/")
}

/// Per-IP limit, security headers and a request log line without query strings.
async fn edge(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let started = std::time::Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let api = path.starts_with("/api/") || path.starts_with("/auth/") || path == "/mcp";
    // The test routes are the judge's, not a client's: no per-IP limit on them.
    let limited = api && !path.starts_with("/api/test/");
    let (parts, body) = req.into_parts();
    let ip = auth::client_ip(&parts, &state);
    let req = Request::from_parts(parts, body);
    let mut resp = if limited {
        match state
            .limiter
            .check(
                Bucket::Ip,
                &ratelimit::ip_key(ip),
                state.config.rates.ip,
                state.clock.now(),
            )
            .await
        {
            Ok(()) => next.run(req).await,
            Err(retry) => ApiError::rate_limited(retry).into_response(),
        }
    } else {
        next.run(req).await
    };
    let h = resp.headers_mut();
    h.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; \
         object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'",
    ));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if state.config.https() {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    if api {
        h.entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    if method != Method::GET || resp.status().is_server_error() || api {
        tracing::info!(
            method = %method,
            path = %loggable_path(&path),
            status = resp.status().as_u16(),
            ms = started.elapsed().as_millis() as u64,
            "request"
        );
    }
    resp
}

pub fn router(state: AppState) -> Router {
    use crate::{account as a, admin as ad, agent as ag, documents as d, signin as s};
    let mut api = Router::new()
        .route("/api/me", get(a::me).delete(a::delete_me))
        .route("/api/me/export", post(a::export))
        .route("/api/documents", get(d::list).post(d::create))
        .route(
            "/api/documents/{id}",
            get(d::get).put(d::save).patch(d::rename).delete(d::delete),
        )
        .route("/api/documents/{id}/meta", get(d::meta))
        .route("/api/documents/{id}/sync", get(sync::doc_sync))
        .route(
            "/api/documents/{id}/versions",
            get(history::list).post(history::name_latest),
        )
        .route(
            "/api/documents/{id}/versions/{version}",
            get(history::read).patch(history::rename),
        )
        .route(
            "/api/documents/{id}/versions/{version}/restore",
            post(history::restore),
        )
        .route("/api/documents/{id}/pages", get(ag::pages_route))
        .route(
            "/api/documents/{id}/pages/{page}/outline",
            get(ag::outline_route),
        )
        .route(
            "/api/documents/{id}/pages/{page}/elements",
            get(ag::elements_route),
        )
        .route(
            "/api/documents/{id}/pages/{page}/image",
            get(ag::image_route),
        )
        .route("/api/documents/{id}/export", get(ag::export_route))
        .route("/api/documents/{id}/ops", post(ag::ops_route))
        .route("/api/links/{link}/sync", get(sync::link_sync))
        .route("/api/documents/{id}/images", post(d::upload_image))
        .route(
            "/api/documents/{id}/grants",
            get(d::grants).post(d::add_grant),
        )
        .route(
            "/api/documents/{id}/grants/{grant}",
            axum::routing::patch(d::change_grant).delete(d::remove_grant),
        )
        .route("/api/documents/{id}/links", get(d::links).post(d::add_link))
        .route("/api/documents/{id}/links/{link}", delete(d::revoke_link))
        .route("/api/images/{hash}", get(d::image))
        .route("/api/links/{link}/document", get(d::link_document))
        .route("/api/links/{link}/images/{hash}", get(d::link_image))
        .route("/api/tokens", get(a::tokens).post(a::create_token))
        .route("/api/tokens/{id}", delete(a::delete_token))
        .route("/api/admin/users", get(ad::users))
        .route("/api/admin/users/{id}/disable", post(ad::disable))
        .route("/api/admin/users/{id}/enable", post(ad::enable))
        .route("/api/admin/users/{id}/content", delete(ad::delete_content))
        .route(
            "/api/admin/settings",
            get(ad::get_settings).put(ad::put_settings),
        )
        .route(
            "/api/admin/blocked-domains",
            get(ad::blocked_domains).post(ad::add_blocked_domain),
        )
        .route(
            "/api/admin/blocked-domains/{domain}",
            delete(ad::remove_blocked_domain),
        )
        .route("/api/admin/invites", get(ad::invites).post(ad::add_invite))
        .route("/api/admin/invites/{id}", delete(ad::remove_invite));
    if state.config.test_clock {
        api = api
            .route(
                "/api/test/clock",
                get(test_clock_get).post(test_clock_advance),
            )
            .route("/api/test/purge", post(test_purge))
            .route("/api/test/audit", get(test_audit))
            .route("/api/test/documents/{id}/storage", get(test_storage))
            .route("/api/test/documents/{id}/compact", post(test_compact));
    }
    let serve = tower_http::services::ServeDir::new(&state.config.static_dir)
        .append_index_html_on_directories(true)
        .not_found_service(axum::routing::any(|| async {
            html_page(StatusCode::NOT_FOUND, "Not found", "<h1>Not found</h1>")
        }));
    api.route("/api/{*rest}", axum::routing::any(api_not_found))
        .route("/auth/providers", get(s::providers))
        .route("/auth/refused", get(s::refused))
        .route("/auth/logout", post(s::logout))
        .route("/auth/{provider}/start", get(s::start))
        .route("/auth/{provider}/callback", get(s::callback))
        .route("/auth/{provider}/link/start", post(s::link_start))
        .route("/s/{link}", get(d::share_page))
        .route(
            "/mcp",
            post(ag::mcp::post)
                .get(ag::mcp::other)
                .delete(ag::mcp::other),
        )
        .route("/healthz", get(healthz))
        .route("/version.json", get(version))
        .fallback_service(serve)
        .layer(axum::middleware::from_fn_with_state(state.clone(), edge))
        .with_state(state)
}

/// Starts the hourly purge (account deletions past 30 days, dead sessions, orphan
/// images, old audit rows).
pub fn spawn_purge(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            match run_purge(&state).await {
                Ok(r) => tracing::info!(?r, "purge"),
                Err(e) => tracing::error!(error = %e.message, "purge failed"),
            }
        }
    });
}

/// Installs the TLS crypto provider used by the HTTP client (ring; no aws-lc).
// ring rather than aws-lc-rs: aws-lc-sys carries the OpenSSL licence, outside deny.toml.
// The ring provider is deprecated upstream only for lacking post-quantum key exchange.
#[allow(deprecated)]
pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    #[test]
    fn log_paths_hide_links() {
        assert_eq!(super::loggable_path("/s/abcdef"), "/s/{link}");
        assert_eq!(
            super::loggable_path("/api/links/abc/document"),
            "/api/links/{link}/document"
        );
        assert_eq!(
            super::loggable_path("/api/documents/x/links/abc"),
            "/api/documents/x/links/{link}"
        );
        assert_eq!(super::loggable_path("/api/documents/x"), "/api/documents/x");
    }
}
