//! Admin routes (08, "Admin"). Every change is audited.

use crate::auth::AdminAuth;
use crate::body;
use crate::config::SignupMode;
use crate::documents::time;
use crate::error::{ApiError, ApiResult};
use crate::{audit, effective_settings, AppState};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct UsersQuery {
    q: Option<String>,
}

pub async fn users(
    State(state): State<AppState>,
    Query(q): Query<UsersQuery>,
    AdminAuth(_, _): AdminAuth,
) -> ApiResult<Json<Vec<Value>>> {
    let users = state
        .store
        .search_users(q.q.as_deref().unwrap_or(""))
        .await?;
    let mut out = Vec::with_capacity(users.len());
    for u in users {
        let usage = state.store.usage(&u.id).await?;
        out.push(json!({
            "id": u.id,
            "email": u.email,
            "name": u.name,
            "admin": u.admin,
            "disabled": u.disabled(),
            "deleted_at": u.deleted_at.map(time),
            "created_at": time(u.created_at),
            "usage": {"documents": usage.documents, "bytes": usage.bytes},
        }));
    }
    Ok(Json(out))
}

pub async fn disable(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AdminAuth(p, ctx): AdminAuth,
) -> ApiResult<StatusCode> {
    state
        .store
        .user(&id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    state.store.disable_user(&id, state.clock.now()).await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "account_disabled",
        Some(&id),
        json!({"by": "admin"}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn enable(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AdminAuth(p, ctx): AdminAuth,
) -> ApiResult<StatusCode> {
    let u = state
        .store
        .user(&id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    state.store.enable_user(&id).await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "account_enabled",
        Some(&id),
        json!({"restored_deletion": u.deleted_at.is_some()}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AdminAuth(p, ctx): AdminAuth,
) -> ApiResult<StatusCode> {
    state
        .store
        .user(&id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let n = state.store.delete_owned_documents(&id).await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "admin_content_deleted",
        Some(&id),
        json!({"documents": n}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

fn settings_json(s: &crate::Settings) -> Value {
    json!({"signup": s.signup.as_str(), "signup_allow": s.signup_allow, "public_links": s.public_links})
}

pub async fn get_settings(
    State(state): State<AppState>,
    AdminAuth(_, _): AdminAuth,
) -> ApiResult<Json<Value>> {
    Ok(Json(settings_json(&effective_settings(&state).await?)))
}

#[derive(Deserialize)]
struct SettingsBody {
    signup: Option<String>,
    signup_allow: Option<Vec<String>>,
    public_links: Option<bool>,
}

pub async fn put_settings(
    State(state): State<AppState>,
    AdminAuth(p, ctx): AdminAuth,
    body: Body,
) -> ApiResult<Json<Value>> {
    let b: SettingsBody = body::json(body).await?;
    if let Some(s) = &b.signup {
        SignupMode::parse(s)
            .ok_or_else(|| ApiError::invalid("signup must be open, invite or allowlist"))?;
    }
    let allow = b.signup_allow.map(|v| {
        v.iter()
            .map(|x| x.trim().to_ascii_lowercase())
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
    });
    if let Some(a) = &allow {
        if a.iter().any(|x| !x.contains('@')) {
            return Err(ApiError::invalid(
                "signup_allow entries are emails or @domain",
            ));
        }
    }
    if let Some(s) = &b.signup {
        state.store.set_setting("signup", &json!(s)).await?;
    }
    if let Some(a) = &allow {
        state.store.set_setting("signup_allow", &json!(a)).await?;
    }
    if let Some(pl) = b.public_links {
        state.store.set_setting("public_links", &json!(pl)).await?;
    }
    let now = effective_settings(&state).await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "admin_settings_changed",
        None,
        settings_json(&now),
    )
    .await;
    Ok(Json(settings_json(&now)))
}

pub async fn blocked_domains(
    State(state): State<AppState>,
    AdminAuth(_, _): AdminAuth,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(
        state
            .store
            .blocked_domains()
            .await?
            .iter()
            .map(|d| json!({"domain": d.domain, "created_at": time(d.created_at)}))
            .collect(),
    ))
}

#[derive(Deserialize)]
struct DomainBody {
    domain: String,
}

fn clean_domain(d: &str) -> ApiResult<String> {
    let d = d.trim().trim_start_matches('@').to_ascii_lowercase();
    if d.is_empty()
        || d.len() > 253
        || !d
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(ApiError::invalid(
            "domain must be a host name such as example.com",
        ));
    }
    Ok(d)
}

pub async fn add_blocked_domain(
    State(state): State<AppState>,
    AdminAuth(p, ctx): AdminAuth,
    body: Body,
) -> ApiResult<Response> {
    let b: DomainBody = body::json(body).await?;
    let d = clean_domain(&b.domain)?;
    let now = state.clock.now();
    if !state.store.add_blocked_domain(&d, now).await? {
        return Err(ApiError::conflict("domain already blocked"));
    }
    let disabled = state.store.disable_domain(&d, now).await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "admin_domain_blocked",
        Some(&d),
        json!({"accounts_disabled": disabled.len()}),
    )
    .await;
    for id in &disabled {
        audit::by(
            &state,
            &p,
            &ctx,
            "account_disabled",
            Some(id),
            json!({"by": "domain_blocked", "domain": d}),
        )
        .await;
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({"domain": d, "created_at": time(now)})),
    )
        .into_response())
}

pub async fn remove_blocked_domain(
    State(state): State<AppState>,
    Path(domain): Path<String>,
    AdminAuth(p, ctx): AdminAuth,
) -> ApiResult<StatusCode> {
    let d = clean_domain(&domain)?;
    if !state.store.remove_blocked_domain(&d).await? {
        return Err(ApiError::not_found());
    }
    audit::by(
        &state,
        &p,
        &ctx,
        "admin_domain_unblocked",
        Some(&d),
        json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// Invites (08, "Signup": an invited verified email may sign up in invite mode).

fn invite_json(i: &diagrove_store::Invite) -> Value {
    json!({
        "id": i.id,
        "email": i.email,
        "created_at": time(i.created_at),
        "used_at": i.used_at.map(time),
    })
}

pub async fn invites(
    State(state): State<AppState>,
    AdminAuth(_, _): AdminAuth,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(
        state
            .store
            .invites()
            .await?
            .iter()
            .map(invite_json)
            .collect(),
    ))
}

#[derive(Deserialize)]
struct InviteBody {
    email: String,
}

pub async fn add_invite(
    State(state): State<AppState>,
    AdminAuth(p, ctx): AdminAuth,
    body: Body,
) -> ApiResult<Response> {
    let b: InviteBody = body::json(body).await?;
    let email = b.email.trim().to_ascii_lowercase();
    if !crate::providers::valid_email(&email) {
        return Err(ApiError::invalid("email is not a valid address"));
    }
    let i = state
        .store
        .create_invite(
            &crate::crypto::new_id(),
            &email,
            &p.user.id,
            state.clock.now(),
        )
        .await?
        .ok_or_else(|| ApiError::conflict("that email is already invited"))?;
    audit::by(&state, &p, &ctx, "invite_created", Some(&i.id), json!({})).await;
    Ok((StatusCode::CREATED, Json(invite_json(&i))).into_response())
}

pub async fn remove_invite(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AdminAuth(p, ctx): AdminAuth,
) -> ApiResult<StatusCode> {
    if !state.store.delete_invite(&id).await? {
        return Err(ApiError::not_found());
    }
    audit::by(&state, &p, &ctx, "invite_deleted", Some(&id), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}
