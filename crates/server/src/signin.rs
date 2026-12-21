//! Sign-in, linking, sign-out and the refusal page (08, "Identity", "Signup",
//! "Sessions"; contract "Sign-in").

use crate::auth::{self, Ctx, PublicAuth, SessionAuth};
use crate::config::SignupMode;
use crate::crypto::{new_id, random_b64, sha256_hex};
use crate::error::{ApiError, ApiResult};
use crate::providers::{email_domain, ProviderUser};
use crate::ratelimit::Bucket;
use crate::{audit, AppState};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

const FLOW_COOKIE: &str = "diagrove_oauth";
const FLOW_SECONDS: i64 = 600;

/// What the signed state cookie carries between start and callback.
#[derive(Serialize, Deserialize)]
struct Flow {
    provider: String,
    state: String,
    verifier: String,
    nonce: String,
    return_to: String,
    /// Set for "link account": the signed-in user the new identity joins.
    link_user: Option<String>,
    exp: i64,
}

fn redirect(location: &str) -> Response {
    let mut r = StatusCode::FOUND.into_response();
    r.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(location).unwrap_or(HeaderValue::from_static("/")),
    );
    r
}

fn set_cookie(r: &mut Response, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}

fn clear_flow_cookie() -> String {
    format!("{FLOW_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/auth; Max-Age=0")
}

/// A local path: starts with one `/`, no scheme, no host, no backslash or control.
pub fn local_path(p: &str) -> bool {
    p.starts_with('/')
        && !p.starts_with("//")
        && !p.contains('\\')
        && !p.chars().any(|c| c.is_control())
        && p.len() <= 2048
}

#[derive(Serialize)]
pub struct ProviderInfo {
    id: String,
    name: String,
}

pub async fn providers(State(state): State<AppState>) -> Json<Vec<ProviderInfo>> {
    Json(
        state
            .config
            .providers
            .iter()
            .map(|p| ProviderInfo {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
    )
}

#[derive(Deserialize)]
pub struct StartQuery {
    return_to: Option<String>,
}

/// Prepares a sign-in: the provider's authorize URL and the signed flow cookie.
async fn begin(
    state: &AppState,
    ctx: &Ctx,
    provider: &str,
    return_to: String,
    link_user: Option<String>,
) -> ApiResult<(String, String)> {
    let now = state.clock.now();
    state
        .limiter
        .check(
            Bucket::AuthStart,
            &ctx.rate_key(),
            state.config.rates.auth_start,
            now,
        )
        .await
        .map_err(ApiError::rate_limited)?;
    let p = state
        .config
        .provider(provider)
        .ok_or_else(ApiError::not_found)?;
    let flow = Flow {
        provider: p.id.clone(),
        state: random_b64(32),
        verifier: random_b64(32),
        nonce: random_b64(32),
        return_to,
        link_user,
        exp: now.unix_timestamp() + FLOW_SECONDS,
    };
    let redirect_uri = state.config.url(&format!("/auth/{}/callback", p.id));
    let url = state
        .providers
        .authorize_url(
            &state.http,
            p,
            &redirect_uri,
            &flow.state,
            &flow.verifier,
            &flow.nonce,
        )
        .await
        .map_err(|e| {
            tracing::warn!(provider = %p.id, error = %e, "sign-in start failed");
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "provider_error",
                "the sign-in provider is unavailable",
            )
        })?;
    let signed = state
        .signer
        .sign(&serde_json::to_vec(&flow).expect("flow serialises"));
    let cookie = format!(
        "{FLOW_COOKIE}={signed}; HttpOnly; Secure; SameSite=Lax; Path=/auth; Max-Age={FLOW_SECONDS}"
    );
    Ok((url, cookie))
}

pub async fn start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(q): Query<StartQuery>,
    PublicAuth(_, ctx): PublicAuth,
) -> ApiResult<Response> {
    let return_to = q.return_to.unwrap_or_else(|| "/".into());
    if !local_path(&return_to) {
        return Err(ApiError::bad_request("return_to must be a local path"));
    }
    let (url, cookie) = begin(&state, &ctx, &provider, return_to, None).await?;
    let mut r = redirect(&url);
    set_cookie(&mut r, &cookie);
    Ok(r)
}

/// `POST /auth/{provider}/link/start`: 200 `{"url"}`, the provider's authorize URL,
/// with the flow cookie set. `?return_to=` is optional (default `/`).
pub async fn link_start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(q): Query<StartQuery>,
    SessionAuth(p, ctx): SessionAuth,
) -> ApiResult<Response> {
    let return_to = q.return_to.unwrap_or_else(|| "/".into());
    if !local_path(&return_to) {
        return Err(ApiError::bad_request("return_to must be a local path"));
    }
    let (url, cookie) = begin(&state, &ctx, &provider, return_to, Some(p.user.id.clone())).await?;
    let mut r = Json(json!({ "url": url })).into_response();
    set_cookie(&mut r, &cookie);
    Ok(r)
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// A refused sign-in: the reason code, whether it is a refused signup (audited as
/// `signup_refused`, else `sign_in_failed`), and the account it concerns, if any.
struct Refusal {
    reason: &'static str,
    signup: bool,
    user: Option<String>,
}

fn no(reason: &'static str) -> Refusal {
    Refusal {
        reason,
        signup: false,
        user: None,
    }
}

fn no_signup(reason: &'static str) -> Refusal {
    Refusal {
        reason,
        signup: true,
        user: None,
    }
}

fn no_user(reason: &'static str, user: &str) -> Refusal {
    Refusal {
        reason,
        signup: false,
        user: Some(user.to_string()),
    }
}

pub async fn callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(q): Query<CallbackQuery>,
    req: Request,
) -> ApiResult<Response> {
    let (parts, _) = req.into_parts();
    let ctx = auth::ctx(&parts, &state);
    let now = state.clock.now();
    state
        .limiter
        .check(
            Bucket::AuthCallback,
            &ctx.rate_key(),
            state.config.rates.auth_callback,
            now,
        )
        .await
        .map_err(ApiError::rate_limited)?;
    if state.config.provider(&provider).is_none() {
        return Err(ApiError::not_found());
    }

    let flow: Option<Flow> = auth::cookie(&parts.headers, FLOW_COOKIE)
        .and_then(|v| state.signer.verify(v))
        .and_then(|b| serde_json::from_slice(&b).ok());
    let state_ok = match (&flow, &q.state) {
        (Some(f), Some(s)) => {
            f.provider == provider
                && f.exp > now.unix_timestamp()
                && crate::crypto::ct_eq(f.state.as_bytes(), s.as_bytes())
                && state.consume_state(&f.state, f.exp)
        }
        _ => false,
    };
    let flow = match flow {
        Some(f) if state_ok => f,
        _ => return Ok(refuse(&state, &ctx, &provider, no("state_invalid"), None).await),
    };
    if q.error.is_some() || q.code.is_none() {
        return Ok(refuse(&state, &ctx, &provider, no("provider_error"), None).await);
    }

    let p = state.config.provider(&provider).expect("checked above");
    let redirect_uri = state.config.url(&format!("/auth/{}/callback", p.id));
    let pu = match state
        .providers
        .complete(
            &state.http,
            p,
            q.code.as_deref().unwrap_or(""),
            &redirect_uri,
            &flow.verifier,
            &flow.nonce,
            now,
        )
        .await
    {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(provider = %p.id, error = %e, "sign-in callback failed");
            let detail = e.to_string();
            return Ok(refuse(&state, &ctx, &provider, no("provider_error"), Some(&detail)).await);
        }
    };

    match finish(&state, &ctx, &provider, &pu, flow.link_user.as_deref()).await? {
        Ok(session) => {
            let mut r = redirect(&flow.return_to);
            if let Some(sid) = session {
                set_cookie(&mut r, &auth::session_cookie(&sid));
            }
            set_cookie(&mut r, &clear_flow_cookie());
            Ok(r)
        }
        Err(refusal) => Ok(refuse(&state, &ctx, &provider, refusal, None).await),
    }
}

/// Audits a refusal (one row: `signup_refused` or `sign_in_failed`, detail
/// `{"reason"}`) and redirects to the refusal page.
async fn refuse(
    state: &AppState,
    ctx: &Ctx,
    provider: &str,
    r: Refusal,
    detail: Option<&str>,
) -> Response {
    let ip = ctx.ip_string();
    let mut d = json!({"reason": r.reason, "provider": provider});
    if let Some(x) = detail {
        d["detail"] = json!(x);
    }
    let action = if r.signup {
        "signup_refused"
    } else {
        "sign_in_failed"
    };
    audit::record(
        state,
        "anonymous",
        None,
        Some(&ip),
        action,
        r.user.as_deref(),
        d,
    )
    .await;
    let mut resp = redirect(&format!("/auth/refused?reason={}", r.reason));
    set_cookie(&mut resp, &clear_flow_cookie());
    resp
}

/// Decides the account for a provider identity. `Ok(Ok(Some(session_id)))` signs in,
/// `Ok(Ok(None))` linked an identity to the signed-in user, `Ok(Err(_))` refuses and
/// creates nothing.
async fn finish(
    state: &AppState,
    ctx: &Ctx,
    provider: &str,
    pu: &ProviderUser,
    link_user: Option<&str>,
) -> ApiResult<Result<Option<String>, Refusal>> {
    let now = state.clock.now();
    let store = &state.store;
    let ip = ctx.ip_string();
    let existing_identity = store.identity(provider, &pu.subject).await?;
    let known_user = existing_identity.as_ref().map(|i| i.user_id.clone());

    let Some(email) = pu.email.clone() else {
        return Ok(Err(match (&known_user, link_user) {
            (Some(u), _) => no_user("email_unverified", u),
            (None, Some(u)) => no_user("email_unverified", u),
            (None, None) => no_signup("email_unverified"),
        }));
    };
    if store.is_blocked_domain(email_domain(&email)).await? {
        let by_email = store.user_by_email(&email).await?.map(|u| u.id);
        return Ok(Err(match (known_user.or(by_email), link_user) {
            (Some(u), _) => no_user("domain_blocked", &u),
            (None, Some(u)) => no_user("domain_blocked", u),
            (None, None) => no_signup("domain_blocked"),
        }));
    }

    // "Link account", started while signed in.
    if let Some(uid) = link_user {
        let Some(user) = store.user(uid).await?.filter(|u| !u.disabled()) else {
            return Ok(Err(no_user("disabled", uid)));
        };
        match existing_identity {
            Some(i) if i.user_id != user.id => return Ok(Err(no_user("identity_in_use", uid))),
            Some(i) => {
                store
                    .update_identity_email(&i.id, Some(&email), true)
                    .await?
            }
            None => {
                if let Some(other) = store.user_by_email(&email).await? {
                    if other.id != user.id {
                        return Ok(Err(no_user("identity_in_use", uid)));
                    }
                }
                store
                    .add_identity(
                        &new_id(),
                        &user.id,
                        provider,
                        &pu.subject,
                        Some(&email),
                        true,
                        now,
                    )
                    .await?;
            }
        }
        audit::record(
            state,
            "user",
            Some(&user.id),
            Some(&ip),
            "account_linked",
            Some(&user.id),
            json!({"provider": provider}),
        )
        .await;
        return Ok(Ok(None));
    }

    let user = if let Some(identity) = existing_identity {
        store
            .update_identity_email(&identity.id, Some(&email), true)
            .await?;
        store
            .user(&identity.user_id)
            .await?
            .ok_or_else(ApiError::internal)?
    } else if let Some(user) = store.user_by_email(&email).await? {
        // A new identity whose verified email belongs to an account joins it.
        if user.disabled() {
            return Ok(Err(no_user("disabled", &user.id)));
        }
        store
            .add_identity(
                &new_id(),
                &user.id,
                provider,
                &pu.subject,
                Some(&email),
                true,
                now,
            )
            .await?;
        audit::record(
            state,
            "user",
            Some(&user.id),
            Some(&ip),
            "account_linked",
            Some(&user.id),
            json!({"provider": provider, "by": "verified_email"}),
        )
        .await;
        user
    } else {
        if !may_sign_up(state, &email).await? {
            return Ok(Err(no_signup("signup_closed")));
        }
        let admin = state.config.admin_emails.contains(&email);
        let user = store
            .create_user(
                &new_id(),
                &email,
                &pu.name,
                pu.avatar_url.as_deref(),
                admin,
                now,
            )
            .await?;
        store
            .add_identity(
                &new_id(),
                &user.id,
                provider,
                &pu.subject,
                Some(&email),
                true,
                now,
            )
            .await?;
        store.mark_invite_used(&email, now).await?;
        user
    };
    if user.disabled() {
        return Ok(Err(no_user("disabled", &user.id)));
    }
    store
        .update_profile(&user.id, &pu.name, pu.avatar_url.as_deref())
        .await?;
    if !user.admin
        && state
            .config
            .admin_emails
            .contains(&user.email.to_ascii_lowercase())
    {
        store.set_admin(&user.id).await?;
    }
    let applied = store.apply_pending_grants(&user.id, &user.email).await?;

    let sid = random_b64(32);
    let csrf = random_b64(32);
    store
        .create_session(
            &sha256_hex(sid.as_bytes()),
            &user.id,
            &csrf,
            now,
            Some(&ip),
            ctx.user_agent.as_deref(),
        )
        .await?;
    audit::record(
        state,
        "user",
        Some(&user.id),
        Some(&ip),
        "sign_in",
        Some(&user.id),
        json!({"provider": provider, "pending_grants_applied": applied}),
    )
    .await;
    Ok(Ok(Some(sid)))
}

/// Whether a new account may be created for this verified email (08, "Signup").
async fn may_sign_up(state: &AppState, email: &str) -> ApiResult<bool> {
    let s = crate::effective_settings(state).await?;
    let invited = state.config.admin_emails.iter().any(|a| a == email)
        || state.store.has_pending_grant(email).await?
        || state.store.is_invited(email).await?;
    Ok(match s.signup {
        SignupMode::Open => true,
        SignupMode::Invite => invited,
        SignupMode::Allowlist => {
            let domain = format!("@{}", email_domain(email));
            invited || s.signup_allow.iter().any(|a| a == email || *a == domain)
        }
    })
}

pub async fn logout(
    State(state): State<AppState>,
    SessionAuth(p, ctx): SessionAuth,
) -> ApiResult<Response> {
    if let auth::Via::Session { id_hash, .. } = &p.via {
        state.store.delete_session(id_hash).await?;
    }
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(&state, &p, &ctx, "sign_out", Some(&p.user.id), json!({})).await;
    let mut r = StatusCode::NO_CONTENT.into_response();
    set_cookie(&mut r, &auth::clear_session_cookie());
    Ok(r)
}

/// `GET /auth/refused?reason=`: the editor's page, which reads the reason from the
/// address and shows it.
pub async fn refused(State(state): State<AppState>) -> Response {
    crate::editor_page(&state).await
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_paths() {
        assert!(local_path("/"));
        assert!(local_path("/s/abc?x=1"));
        assert!(!local_path("//evil.example"));
        assert!(!local_path("https://evil.example/"));
        assert!(!local_path("/\\evil.example"));
        assert!(!local_path("evil"));
        assert!(!local_path("/\nx"));
    }
}
