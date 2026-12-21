//! Version history routes (08 "Version history", fifth amendment "Sync and history").

use crate::audit;
use crate::auth::Auth;
use crate::body;
use crate::documents::{
    access, check_bytes_quota, limit, need, raw_content_headers, reading_access,
};
use crate::error::{ApiError, ApiResult};
use crate::ratelimit::Bucket;
use crate::AppState;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use diagrove_store::{AuthorNames, VersionInfo};
use serde::Deserialize;
use serde_json::{json, Value};

const NAME_MAX: usize = 200;

fn time(t: diagrove_store::Time) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The version object of the history routes.
fn version_json(v: &VersionInfo, names: &AuthorNames) -> Value {
    let authors: Vec<Value> = v
        .author_ids()
        .iter()
        .map(|a| {
            let user = a["user"]
                .as_str()
                .and_then(|id| names.users.get(id).map(|n| json!({"id": id, "name": n})));
            let token = a["token"]
                .as_str()
                .map(|id| json!({"id": id, "name": names.tokens.get(id)}));
            json!({
                "user": user,
                "token": token,
                "agent": a["agent"].as_bool().unwrap_or(token.is_some()),
            })
        })
        .collect();
    json!({
        "version": v.version,
        "kind": v.kind,
        "name": v.name,
        "restored_from": v.restored_from,
        "created_at": time(v.created_at),
        "size": v.size,
        "authors": authors,
    })
}

async fn versions_json(state: &AppState, list: &[VersionInfo]) -> ApiResult<Vec<Value>> {
    let ids: Vec<Value> = list.iter().flat_map(VersionInfo::author_ids).collect();
    let names = state.store.author_names(&ids).await?;
    Ok(list.iter().map(|v| version_json(v, &names)).collect())
}

async fn one_json(state: &AppState, v: &VersionInfo) -> ApiResult<Value> {
    Ok(versions_json(state, std::slice::from_ref(v))
        .await?
        .remove(0))
}

/// Reading history: editor and up, by session or any token covering the document.
async fn may_read(state: &AppState, p: &crate::auth::Principal, id: &str) -> ApiResult<()> {
    let a = reading_access(state, p, id).await?;
    need(&a, 2, "reading version history")
}

/// Changing history: editor and up, by session or an `edit` token.
async fn may_write(
    state: &AppState,
    p: &crate::auth::Principal,
    id: &str,
) -> ApiResult<crate::documents::Access> {
    let a = access(state, p, id).await?;
    need(&a, 2, "changing version history")?;
    Ok(a)
}

#[derive(Deserialize)]
pub struct ListQuery {
    before: Option<String>,
    limit: Option<String>,
}

fn int_param(v: &Option<String>, what: &str) -> ApiResult<Option<i64>> {
    v.as_deref()
        .map(|s| {
            s.parse::<i64>()
                .map_err(|_| ApiError::bad_request(format!("{what} must be an integer")))
        })
        .transpose()
}

/// `GET /api/documents/{id}/versions`.
pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ListQuery>,
    Auth(p, _ctx): Auth,
) -> ApiResult<Json<Value>> {
    may_read(&state, &p, &id).await?;
    let before = int_param(&q.before, "before")?;
    let limit = int_param(&q.limit, "limit")?.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(ApiError::bad_request("limit must be 1 to 200"));
    }
    crate::sync::seal(&state, &id).await?;
    let list = state.store.list_versions(&id, before, limit).await?;
    Ok(Json(Value::Array(versions_json(&state, &list).await?)))
}

/// `GET /api/documents/{id}/versions/{version}`.
pub async fn read(
    State(state): State<AppState>,
    Path((id, version)): Path<(String, String)>,
    Auth(p, _ctx): Auth,
) -> ApiResult<Response> {
    may_read(&state, &p, &id).await?;
    let version: i64 = version.parse().map_err(|_| ApiError::not_found())?;
    let text = state
        .store
        .version_content(&id, version)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut r = (StatusCode::OK, text).into_response();
    let h = r.headers_mut();
    raw_content_headers(h);
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    h.insert(
        header::ETAG,
        HeaderValue::from_str(&format!("\"{version}\"")).expect("ascii"),
    );
    Ok(r)
}

fn clean_name(v: &Value) -> ApiResult<String> {
    let s = v
        .as_str()
        .ok_or_else(|| ApiError::invalid("name must be a string"))?
        .trim();
    let n = s.chars().count();
    if n == 0 || n > NAME_MAX {
        return Err(ApiError::invalid("name must be 1 to 200 characters"));
    }
    Ok(s.to_owned())
}

/// `POST /api/documents/{id}/versions`: seals live edits if any and names the latest
/// version.
pub async fn name_latest(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, _ctx): Auth,
    b: Body,
) -> ApiResult<Response> {
    let a = may_write(&state, &p, &id).await?;
    let v: Value = body::json(b).await?;
    let name = clean_name(&v["name"])?;
    let before = a.doc.current_version;
    crate::sync::seal(&state, &id).await?;
    let latest = state
        .store
        .latest_version(&id)
        .await?
        .ok_or_else(ApiError::not_found)?
        .version;
    let info = state
        .store
        .name_version(&id, latest, Some(&name))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let status = if latest > before {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(one_json(&state, &info).await?)).into_response())
}

/// `PATCH /api/documents/{id}/versions/{version}`: `{"name": text | null}`.
pub async fn rename(
    State(state): State<AppState>,
    Path((id, version)): Path<(String, String)>,
    Auth(p, _ctx): Auth,
    b: Body,
) -> ApiResult<Json<Value>> {
    may_write(&state, &p, &id).await?;
    let version: i64 = version.parse().map_err(|_| ApiError::not_found())?;
    let v: Value = body::json(b).await?;
    let name = match v.get("name") {
        None => return Err(ApiError::invalid("name is required (a string or null)")),
        Some(Value::Null) => None,
        Some(n) => Some(clean_name(n)?),
    };
    let info = state
        .store
        .name_version(&id, version, name.as_deref())
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(one_json(&state, &info).await?))
}

/// `POST /api/documents/{id}/versions/{version}/restore`.
pub async fn restore(
    State(state): State<AppState>,
    Path((id, version)): Path<(String, String)>,
    Auth(p, ctx): Auth,
) -> ApiResult<Response> {
    let a = may_write(&state, &p, &id).await?;
    let from: i64 = version.parse().map_err(|_| ApiError::not_found())?;
    limit(&state, &p, Bucket::Save).await?;
    let info = state
        .store
        .version_info(&id, from)
        .await?
        .ok_or_else(ApiError::not_found)?;
    // The restored version adds about its own size; the versions the cap removes are
    // given back (DP-12 F1).
    let keep = state.config.history_versions;
    let trimmed = state.store.history_trim_bytes(&id, keep).await?;
    check_bytes_quota(&state, &a.doc.owner_id, info.size - trimmed).await?;
    let v = crate::sync::restore(&state, &id, from, &p).await?;
    audit::by(
        &state,
        &p,
        &ctx,
        "version_restored",
        Some(&id),
        json!({"from": from, "version": v}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({"version": v}))).into_response())
}
