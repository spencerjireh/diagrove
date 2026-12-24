//! Documents, images, grants and links (contract "Documents" and "Sharing"; 08 "Roles
//! and sharing").

use crate::auth::{Auth, Ctx, MaybeAuth, Principal, PublicAuth, SessionAuth};
use crate::body::{self, CONTENT_MAX};
use crate::crypto::{new_id, random_b64, sha256_hex};
use crate::error::{ApiError, ApiResult};
use crate::ratelimit::Bucket;
use crate::{audit, html_page, AppState};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use diagrove_store::{Document, Grant, Link};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use serde::Deserialize;
use serde_json::{json, Value};

pub const TITLE_HEADER: &str = "x-diagrove-title";
pub const ROLE_HEADER: &str = "x-diagrove-role";
const TITLE_MAX_CHARS: usize = 500;
/// Characters escaped in `X-Diagrove-Title` besides non-ASCII: controls and `%`.
const TITLE_SET: &AsciiSet = &CONTROLS.add(b'%');

/// Role strength. `commenter` acts as viewer until comments exist (08).
pub fn level(role: &str) -> u8 {
    match role {
        "owner" => 3,
        "editor" => 2,
        "commenter" | "viewer" => 1,
        _ => 0,
    }
}

pub struct Access {
    pub doc: Document,
    /// The role reported to the caller (`X-Diagrove-Role`, `role` fields).
    pub role: String,
}

impl Access {
    pub fn level(&self) -> u8 {
        level(&self.role)
    }
}

/// The caller's role on a document, or 404 when they have none: missing, deleted, no
/// grant, a disabled owner (only admins may read), or outside a token's documents.
pub async fn access(state: &AppState, p: &Principal, id: &str) -> ApiResult<Access> {
    let doc = state
        .store
        .document(id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if let Some(docs) = p.token_documents() {
        if !docs.iter().any(|d| d == id) {
            return Err(ApiError::not_found());
        }
    }
    let mut role = if doc.owner_disabled {
        if p.user.admin {
            "viewer".to_string()
        } else {
            return Err(ApiError::not_found());
        }
    } else if doc.owner_id == p.user.id {
        "owner".to_string()
    } else {
        state
            .store
            .user_grant_role(id, &p.user.id)
            .await?
            .ok_or_else(ApiError::not_found)?
    };
    if p.read_only() && level(&role) > 1 {
        role = "viewer".to_string();
    }
    Ok(Access { doc, role })
}

/// The caller's role before a read token lowers it: what the user may read with any
/// token covering the document (08 "Version history", "Who").
pub(crate) async fn reading_access(state: &AppState, p: &Principal, id: &str) -> ApiResult<Access> {
    if !p.read_only() {
        return access(state, p, id).await;
    }
    let mut full = p.clone();
    if let crate::auth::Via::Token(t) = &mut full.via {
        t.scope = "edit".into();
    }
    access(state, &full, id).await
}

pub(crate) fn need(a: &Access, min: u8, what: &str) -> ApiResult<()> {
    if a.level() < min {
        return Err(ApiError::forbidden(format!(
            "your role does not allow {what}"
        )));
    }
    Ok(())
}

fn no_token(p: &Principal) -> ApiResult<()> {
    if p.token().is_some() {
        return Err(ApiError::forbidden(
            "agent tokens cannot manage grants or links",
        ));
    }
    Ok(())
}

/// The per-user bucket of a state-changing request. Token requests count here too, under
/// the token's user, besides the per-token limit checked when the token is resolved
/// (DP-12 F1): many tokens of one user share the user's buckets.
pub(crate) async fn limit(state: &AppState, p: &Principal, bucket: Bucket) -> ApiResult<()> {
    let rate = match bucket {
        Bucket::Create => state.config.rates.create,
        Bucket::Save => state.config.rates.save,
        Bucket::Upload => state.config.rates.upload,
        Bucket::Share => state.config.rates.share,
        _ => return Ok(()),
    };
    state
        .limiter
        .check(bucket, &p.user.id, rate, state.clock.now())
        .await
        .map_err(ApiError::rate_limited)
}

pub fn time(t: diagrove_store::Time) -> String {
    t.to_offset(time::UtcOffset::UTC)
        .replace_nanosecond(0)
        .unwrap_or(t)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub fn meta_json(doc: &Document, role: &str) -> Value {
    json!({
        "id": doc.id,
        "title": doc.title,
        "owner": {"id": doc.owner_id, "name": doc.owner_name},
        "role": role,
        "version": doc.current_version,
        "updated_at": time(doc.updated_at),
        "size": doc.size,
    })
}

pub fn encode_title(t: &str) -> String {
    utf8_percent_encode(t, TITLE_SET).to_string()
}

fn decode_title(headers: &HeaderMap) -> ApiResult<String> {
    let Some(v) = headers.get(TITLE_HEADER) else {
        return Ok("Untitled".into());
    };
    let raw = v
        .to_str()
        .map_err(|_| ApiError::invalid("X-Diagrove-Title must be percent-encoded UTF-8"))?;
    let t = percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| ApiError::invalid("X-Diagrove-Title must be percent-encoded UTF-8"))?;
    clean_title(&t)
}

fn clean_title(t: &str) -> ApiResult<String> {
    let t = t.trim();
    if t.is_empty() {
        return Err(ApiError::invalid("title must not be empty"));
    }
    if t.chars().count() > TITLE_MAX_CHARS || t.chars().any(|c| c.is_control()) {
        return Err(ApiError::invalid(
            "title too long or contains control characters",
        ));
    }
    Ok(t.to_string())
}

/// The body must be a `.drawio` file: UTF-8 XML without a DTD whose root is `mxfile`
/// or `mxGraphModel`. Nothing else is interpreted.
pub(crate) fn validate_drawio(bytes: &[u8]) -> ApiResult<&str> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| ApiError::invalid("document must be UTF-8"))?;
    let opts = roxmltree::ParsingOptions {
        allow_dtd: false,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, opts)
        .map_err(|e| ApiError::invalid(format!("document is not well-formed XML: {e}")))?;
    let root = doc.root_element().tag_name().name();
    if root != "mxfile" && root != "mxGraphModel" {
        return Err(ApiError::invalid(
            "document root must be mxfile or mxGraphModel",
        ));
    }
    Ok(text)
}

/// Policy for raw document text: nothing may load or run, and the page is sandboxed,
/// should a browser ever render it (DP-12 F3).
pub const RAW_CONTENT_CSP: &str = "default-src 'none'; sandbox";

/// Policy for an SVG image opened on its own (DP-12 F10).
pub const SVG_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

/// Marks a response carrying user-supplied markup (`.drawio` text) so a browser that
/// navigates to it downloads it instead of rendering it as XHTML on this origin
/// (DP-12 F3). The editor reads these with `fetch`, which the headers do not affect.
pub fn raw_content_headers(h: &mut HeaderMap) {
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"document.drawio\""),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(RAW_CONTENT_CSP),
    );
}

fn document_response(text: String, version: i64, title: &str, role: &str) -> Response {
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
    h.insert(ROLE_HEADER, HeaderValue::from_str(role).expect("ascii"));
    if let Ok(v) = HeaderValue::from_str(&encode_title(title)) {
        h.insert(TITLE_HEADER, v);
    }
    r
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    scope: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
    Auth(p, _): Auth,
) -> ApiResult<Json<Vec<Value>>> {
    let mut docs = match q.scope.as_deref().unwrap_or("owned") {
        "owned" => state.store.list_owned(&p.user.id).await?,
        "shared" => state.store.list_shared(&p.user.id).await?,
        _ => return Err(ApiError::bad_request("scope must be owned or shared")),
    };
    if let Some(only) = p.token_documents() {
        docs.retain(|d| only.contains(&d.doc.id));
    }
    let read_only = p.read_only();
    Ok(Json(
        docs.iter()
            .map(|d| {
                let role = if read_only && level(&d.role) > 1 {
                    "viewer"
                } else {
                    d.role.as_str()
                };
                meta_json(&d.doc, role)
            })
            .collect(),
    ))
}

pub(crate) async fn check_bytes_quota(
    state: &AppState,
    owner_id: &str,
    added: i64,
) -> ApiResult<()> {
    if added <= 0 {
        return Ok(());
    }
    let usage = state.store.usage(owner_id).await?;
    if usage.bytes + added > state.config.quota_bytes {
        return Err(ApiError::quota("storage quota exceeded"));
    }
    Ok(())
}

pub async fn create(
    State(state): State<AppState>,
    Auth(p, ctx): Auth,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    if p.read_only() {
        return Err(ApiError::forbidden("this token is read-only"));
    }
    if p.token_documents().is_some() {
        return Err(ApiError::forbidden(
            "a token limited to chosen documents cannot create documents",
        ));
    }
    limit(&state, &p, Bucket::Create).await?;
    let title = decode_title(&headers)?;
    let bytes = body::read(body, CONTENT_MAX).await?;
    let text = validate_drawio(&bytes)?;
    let usage = state.store.usage(&p.user.id).await?;
    if usage.documents >= state.config.quota_documents {
        return Err(ApiError::quota("document quota exceeded"));
    }
    check_bytes_quota(&state, &p.user.id, text.len() as i64).await?;
    let id = new_id();
    let now = state.clock.now();
    let version = state
        .store
        .create_document(
            &id,
            &p.user.id,
            &title,
            text,
            &p.user.id,
            p.token_id(),
            &crate::images::refs(text),
            now,
        )
        .await?;
    audit::by(
        &state,
        &p,
        &ctx,
        "document_created",
        Some(&id),
        json!({"version": version}),
    )
    .await;
    let mut r = (
        StatusCode::CREATED,
        Json(json!({"id": id, "version": version})),
    )
        .into_response();
    r.headers_mut().insert(
        header::ETAG,
        HeaderValue::from_str(&format!("\"{version}\"")).expect("ascii"),
    );
    r.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(&format!("/api/documents/{id}")).expect("ascii"),
    );
    Ok(r)
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, _): Auth,
) -> ApiResult<Response> {
    let a = access(&state, &p, &id).await?;
    crate::sync::seal(&state, &id).await?;
    let (text, version) = state
        .store
        .document_content(&id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(document_response(text, version, &a.doc.title, &a.role))
}

pub async fn meta(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, _): Auth,
) -> ApiResult<Json<Value>> {
    access(&state, &p, &id).await?;
    crate::sync::seal(&state, &id).await?;
    let a = access(&state, &p, &id).await?;
    Ok(Json(meta_json(&a.doc, &a.role)))
}

fn parse_if_match(headers: &HeaderMap) -> ApiResult<i64> {
    let Some(v) = headers.get(header::IF_MATCH) else {
        return Err(ApiError::new(
            StatusCode::PRECONDITION_REQUIRED,
            "invalid",
            "If-Match with the version the save started from is required",
        ));
    };
    let s = v.to_str().unwrap_or("").trim();
    let s = s.strip_prefix("W/").unwrap_or(s);
    let s = s
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(s);
    s.parse::<i64>()
        .map_err(|_| ApiError::bad_request("If-Match must be a version as given in ETag"))
}

pub async fn save(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let a = access(&state, &p, &id).await?;
    need(&a, 2, "saving")?;
    let base = parse_if_match(&headers)?;
    limit(&state, &p, Bucket::Save).await?;
    let bytes = body::read(body, CONTENT_MAX).await?;
    let text = validate_drawio(&bytes)?;
    // Every stored version counts; the versions this save trims are given back.
    let keep = state.config.history_versions;
    let trimmed = state.store.history_trim_bytes(&id, keep).await?;
    check_bytes_quota(&state, &a.doc.owner_id, text.len() as i64 - trimmed).await?;
    // The save is a change to the live state (08 "Whole-document saves alongside live
    // sessions").
    let req = crate::sync::PutRequest {
        text: text.to_owned(),
        base_version: base,
        principal: p.clone(),
    };
    match crate::sync::put(&state, &id, req).await? {
        crate::sync::PutOutcome::Saved(v) => {
            audit::by(
                &state,
                &p,
                &ctx,
                "document_saved",
                Some(&id),
                json!({"version": v}),
            )
            .await;
            let mut r = Json(json!({"version": v})).into_response();
            r.headers_mut().insert(
                header::ETAG,
                HeaderValue::from_str(&format!("\"{v}\"")).expect("ascii"),
            );
            Ok(r)
        }
        crate::sync::PutOutcome::Stale(current) => Err(ApiError::conflict(
            "the document changed since that version",
        )
        .with(json!({"current_version": current}))),
    }
}

#[derive(Deserialize)]
struct RenameBody {
    title: String,
}

pub async fn rename(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Json<Value>> {
    let a = access(&state, &p, &id).await?;
    need(&a, 2, "renaming")?;
    let b: RenameBody = body::json(body).await?;
    let title = clean_title(&b.title)?;
    limit(&state, &p, Bucket::Save).await?;
    state
        .store
        .rename_document(&id, &title, state.clock.now())
        .await?;
    audit::by(&state, &p, &ctx, "document_renamed", Some(&id), json!({})).await;
    crate::sync::seal(&state, &id).await?;
    let a = access(&state, &p, &id).await?;
    Ok(Json(meta_json(&a.doc, &a.role)))
}

/// Session only: no token may delete a document (08, fourth amendment).
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
    SessionAuth(p, ctx): SessionAuth,
) -> ApiResult<StatusCode> {
    let a = access(&state, &p, &id).await?;
    need(&a, 3, "deleting")?;
    state.store.delete_document(&id).await?;
    crate::sync::changed(&state, crate::sync::Scope::Doc(&id)).await;
    audit::by(&state, &p, &ctx, "document_deleted", Some(&id), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Recognises PNG, JPEG, GIF, WebP and SVG by content.
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    let text = std::str::from_utf8(b).ok()?;
    let opts = roxmltree::ParsingOptions {
        allow_dtd: false,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, opts).ok()?;
    (doc.root_element().tag_name().name() == "svg").then_some("image/svg+xml")
}

pub fn image_ext(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => "bin",
    }
}

pub async fn upload_image(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Response> {
    let a = access(&state, &p, &id).await?;
    need(&a, 2, "adding images")?;
    limit(&state, &p, Bucket::Upload).await?;
    let bytes = body::read(body, CONTENT_MAX).await?;
    let mime = sniff_image(&bytes)
        .ok_or_else(|| ApiError::invalid("not a PNG, JPEG, GIF, WebP or SVG image"))?;
    let hash = sha256_hex(&bytes);
    if !state.store.owner_has_image(&a.doc.owner_id, &hash).await? {
        check_bytes_quota(&state, &a.doc.owner_id, bytes.len() as i64).await?;
    }
    state
        .store
        .attach_image(&id, &p.user.id, &hash, &bytes, mime, state.clock.now())
        .await?;
    audit::by(
        &state,
        &p,
        &ctx,
        "image_uploaded",
        Some(&id),
        json!({"hash": hash, "size": bytes.len()}),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"hash": hash, "url": format!("/api/images/{hash}")})),
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct ImageQuery {
    /// A live view link to a document that uses the image, for signed-out readers.
    link: Option<String>,
}

pub async fn image(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    Query(q): Query<ImageQuery>,
    MaybeAuth(p, _): MaybeAuth,
) -> ApiResult<Response> {
    let img = state
        .store
        .image(&hash)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let docs = state.store.documents_using_image(&hash).await?;
    let mut allowed = false;
    if let Some(p) = &p {
        for d in &docs {
            if access(&state, p, d).await.is_ok() {
                allowed = true;
                break;
            }
        }
    }
    if !allowed {
        if let Some(link_id) = &q.link {
            if let Ok((link, _)) = live_view_link(&state, link_id, p.is_some()).await {
                allowed = docs.contains(&link.document_id);
            }
        }
    }
    if !allowed {
        return Err(ApiError::not_found());
    }
    image_response(&state, &img).await
}

/// `GET /api/links/{link}/images/{hash}` (seventh amendment): an image in the image set
/// of a live view link's document.
pub async fn link_image(
    State(state): State<AppState>,
    Path((link_id, hash)): Path<(String, String)>,
    PublicAuth(p, _): PublicAuth,
) -> ApiResult<Response> {
    let (link, _) = live_view_link(&state, &link_id, p.is_some()).await?;
    let img = state
        .store
        .document_image(&link.document_id, &hash)
        .await?
        .ok_or_else(ApiError::not_found)?;
    image_response(&state, &img).await
}

async fn image_response(state: &AppState, img: &diagrove_store::Image) -> ApiResult<Response> {
    let bytes = state.store.read_image(&img.hash).await?;
    let mut r = (StatusCode::OK, bytes).into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&img.mime).expect("ascii"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    if img.mime == "image/svg+xml" {
        // No script, and no external images, fonts or styles that would tell the
        // SVG's author who opened it (DP-12 F10).
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(SVG_CSP),
        );
    }
    Ok(r)
}

// Grants.

pub fn grant_json(g: &Grant) -> Value {
    let user = match (&g.user_id, &g.user_name, &g.user_email) {
        (Some(id), name, email) => {
            json!({"id": id, "name": name.clone().unwrap_or_default(), "email": email.clone().unwrap_or_else(|| g.email.clone())})
        }
        _ => Value::Null,
    };
    json!({
        "id": g.id,
        "user": user,
        "email": g.email,
        "role": g.role,
        "pending": g.user_id.is_none(),
    })
}

fn grant_role(r: &str) -> ApiResult<&str> {
    match r {
        "editor" | "commenter" | "viewer" => Ok(r),
        _ => Err(ApiError::invalid(
            "role must be editor, commenter or viewer",
        )),
    }
}

/// Session only: no token may read grants (08, fourth amendment).
pub async fn grants(
    State(state): State<AppState>,
    Path(id): Path<String>,
    SessionAuth(p, _): SessionAuth,
) -> ApiResult<Json<Vec<Value>>> {
    let a = access(&state, &p, &id).await?;
    need(&a, 2, "seeing who has access")?;
    Ok(Json(
        state
            .store
            .grants(&id)
            .await?
            .iter()
            .map(grant_json)
            .collect(),
    ))
}

#[derive(Deserialize)]
struct NewGrant {
    email: String,
    role: String,
}

pub async fn add_grant(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Response> {
    let a = access(&state, &p, &id).await?;
    no_token(&p)?;
    need(&a, 3, "sharing")?;
    let b: NewGrant = body::json(body).await?;
    let email = b.email.trim().to_ascii_lowercase();
    if !crate::providers::valid_email(&email) {
        return Err(ApiError::invalid("email is not a valid address"));
    }
    let role = grant_role(&b.role)?;
    limit(&state, &p, Bucket::Share).await?;
    let target = state.store.user_by_email(&email).await?;
    if target.as_ref().is_some_and(|u| u.id == a.doc.owner_id) {
        return Err(ApiError::conflict("that is the owner"));
    }
    let g = state
        .store
        .create_grant(
            &new_id(),
            &id,
            target.as_ref().map(|u| u.id.as_str()),
            &email,
            role,
            state.clock.now(),
        )
        .await?
        .ok_or_else(|| ApiError::conflict("that email already has a grant on this document"))?;
    crate::sync::changed(&state, crate::sync::Scope::Doc(&id)).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "grant_added",
        Some(&id),
        json!({"grant": g.id, "role": role, "pending": g.user_id.is_none()}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(grant_json(&g))).into_response())
}

#[derive(Deserialize)]
struct GrantPatch {
    role: String,
}

pub async fn change_grant(
    State(state): State<AppState>,
    Path((id, grant)): Path<(String, String)>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Json<Value>> {
    let a = access(&state, &p, &id).await?;
    no_token(&p)?;
    need(&a, 3, "sharing")?;
    let b: GrantPatch = body::json(body).await?;
    let role = grant_role(&b.role)?;
    state
        .store
        .grant(&id, &grant)
        .await?
        .ok_or_else(ApiError::not_found)?;
    limit(&state, &p, Bucket::Share).await?;
    state.store.set_grant_role(&id, &grant, role).await?;
    crate::sync::changed(&state, crate::sync::Scope::Doc(&id)).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "grant_changed",
        Some(&id),
        json!({"grant": grant, "role": role}),
    )
    .await;
    let g = state
        .store
        .grant(&id, &grant)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(grant_json(&g)))
}

pub async fn remove_grant(
    State(state): State<AppState>,
    Path((id, grant)): Path<(String, String)>,
    Auth(p, ctx): Auth,
) -> ApiResult<StatusCode> {
    let a = access(&state, &p, &id).await?;
    no_token(&p)?;
    need(&a, 3, "sharing")?;
    limit(&state, &p, Bucket::Share).await?;
    if !state.store.delete_grant(&id, &grant).await? {
        return Err(ApiError::not_found());
    }
    crate::sync::changed(&state, crate::sync::Scope::Doc(&id)).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "grant_removed",
        Some(&id),
        json!({"grant": grant}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// Links.

fn link_json(state: &AppState, l: &Link) -> Value {
    json!({
        "id": l.id,
        "url": state.config.url(&format!("/s/{}", l.id)),
        "role": l.role,
        "expires_at": l.expires_at.map(time),
        "revoked": l.revoked_at.is_some(),
    })
}

/// Session only: no token may read links (08, fourth amendment).
pub async fn links(
    State(state): State<AppState>,
    Path(id): Path<String>,
    SessionAuth(p, _): SessionAuth,
) -> ApiResult<Json<Vec<Value>>> {
    let a = access(&state, &p, &id).await?;
    need(&a, 3, "managing links")?;
    Ok(Json(
        state
            .store
            .links(&id)
            .await?
            .iter()
            .map(|l| link_json(&state, l))
            .collect(),
    ))
}

#[derive(Deserialize)]
struct NewLink {
    role: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    expires_at: Option<diagrove_store::Time>,
}

pub async fn add_link(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Response> {
    let a = access(&state, &p, &id).await?;
    no_token(&p)?;
    need(&a, 3, "managing links")?;
    let b: NewLink = body::json(body).await?;
    if b.role != "viewer" && b.role != "editor" {
        return Err(ApiError::invalid("role must be viewer or editor"));
    }
    let now = state.clock.now();
    if b.expires_at.is_some_and(|e| e <= now) {
        return Err(ApiError::invalid("expires_at is in the past"));
    }
    limit(&state, &p, Bucket::Share).await?;
    let l = state
        .store
        .create_link(&random_b64(32), &id, &b.role, b.expires_at, now)
        .await?;
    audit::by(
        &state,
        &p,
        &ctx,
        "link_created",
        Some(&id),
        json!({"link": l.id.chars().take(6).collect::<String>(), "role": l.role}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(link_json(&state, &l))).into_response())
}

pub async fn revoke_link(
    State(state): State<AppState>,
    Path((id, link)): Path<(String, String)>,
    Auth(p, ctx): Auth,
) -> ApiResult<StatusCode> {
    let a = access(&state, &p, &id).await?;
    no_token(&p)?;
    need(&a, 3, "managing links")?;
    limit(&state, &p, Bucket::Share).await?;
    if !state
        .store
        .revoke_link(&id, &link, state.clock.now())
        .await?
    {
        return Err(ApiError::not_found());
    }
    crate::sync::changed(&state, crate::sync::Scope::Doc(&id)).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "link_revoked",
        Some(&id),
        json!({"link": link.chars().take(6).collect::<String>()}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// A live link whose document is readable (owner enabled). For view links, also
/// requires public links on unless the caller is signed in.
async fn live_link(state: &AppState, link_id: &str) -> ApiResult<(Link, Document)> {
    let link = state
        .store
        .link(link_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !link.live(state.clock.now()) {
        return Err(ApiError::not_found());
    }
    let doc = state
        .store
        .document(&link.document_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if doc.owner_disabled {
        return Err(ApiError::not_found());
    }
    Ok((link, doc))
}

pub(crate) async fn live_view_link(
    state: &AppState,
    link_id: &str,
    signed_in: bool,
) -> ApiResult<(Link, Document)> {
    let (link, doc) = live_link(state, link_id).await?;
    if link.role != "viewer" {
        return Err(ApiError::not_found());
    }
    if !signed_in && !crate::effective_settings(state).await?.public_links {
        return Err(ApiError::unauthenticated());
    }
    Ok((link, doc))
}

/// `GET /api/links/{link}/document`.
pub async fn link_document(
    State(state): State<AppState>,
    Path(link_id): Path<String>,
    PublicAuth(p, _): PublicAuth,
) -> ApiResult<Response> {
    let (_, doc) = live_view_link(&state, &link_id, p.is_some()).await?;
    crate::sync::seal(&state, &doc.id).await?;
    let (text, version) = state
        .store
        .document_content(&doc.id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(document_response(text, version, &doc.title, "viewer"))
}

fn page_not_found() -> Response {
    html_page(
        StatusCode::NOT_FOUND,
        "Not found",
        "<h1>Not found</h1><p>This link does not exist or no longer works.</p>",
    )
}

/// `GET /s/{link}`.
pub async fn share_page(
    State(state): State<AppState>,
    Path(link_id): Path<String>,
    PublicAuth(p, ctx): PublicAuth,
) -> Response {
    match share_page_inner(&state, &link_id, p, &ctx).await {
        Ok(r) => r,
        Err(e) if e.status == StatusCode::NOT_FOUND => page_not_found(),
        Err(e) => e.into_response(),
    }
}

fn found(location: &str) -> Response {
    let mut r = StatusCode::FOUND.into_response();
    if let Ok(v) = HeaderValue::from_str(location) {
        r.headers_mut().insert(header::LOCATION, v);
    }
    r
}

/// Sign-in first: the editor shows the providers (08, `GET /s/{link}`). Link ids are
/// base64url, so the path needs no escaping.
fn signin_redirect(link_id: &str) -> Response {
    found(&format!("/?signin=1&return_to=/s/{link_id}"))
}

async fn share_page_inner(
    state: &AppState,
    link_id: &str,
    p: Option<Principal>,
    ctx: &Ctx,
) -> ApiResult<Response> {
    let (link, doc) = live_link(state, link_id).await?;
    if link.role == "viewer" {
        // The editor's page loads `/api/links/{link}/document` itself, which answers
        // 401 when public links are off and the reader is signed out.
        return Ok(crate::editor_page(state).await);
    }
    let Some(p) = p else {
        return Ok(signin_redirect(link_id));
    };
    if doc.owner_id != p.user.id {
        let raised = state
            .store
            .ensure_editor_grant(
                &new_id(),
                &doc.id,
                &p.user.id,
                &p.user.email,
                state.clock.now(),
            )
            .await?;
        if raised {
            crate::sync::changed(state, crate::sync::Scope::Doc(&doc.id)).await;
            audit::by(state, &p, ctx, "grant_added", Some(&doc.id),
                json!({"role": "editor", "by": "edit_link", "link": link.id.chars().take(6).collect::<String>()})).await;
        }
    }
    Ok(found(&format!("/?doc={}", doc.id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(sniff_image(b"GIF89a..."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            sniff_image(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Some("image/svg+xml")
        );
        assert_eq!(sniff_image(b"<!DOCTYPE svg [<!ENTITY a 'b'>]><svg/>"), None);
        assert_eq!(sniff_image(b"hello"), None);
    }

    #[test]
    fn drawio_validation() {
        assert!(validate_drawio(b"<mxfile><diagram/></mxfile>").is_ok());
        assert!(validate_drawio(b"<mxGraphModel/>").is_ok());
        assert!(validate_drawio(b"<html/>").is_err());
        assert!(validate_drawio(b"<mxfile>").is_err());
        assert!(validate_drawio(b"<!DOCTYPE x [<!ENTITY e 'x'>]><mxfile>&e;</mxfile>").is_err());
    }

    #[test]
    fn titles() {
        assert_eq!(encode_title("Plan 100% ü"), "Plan 100%25 %C3%BC");
        let mut h = HeaderMap::new();
        h.insert(TITLE_HEADER, HeaderValue::from_static("Plan%20%C3%BC"));
        assert_eq!(decode_title(&h).unwrap(), "Plan ü");
        assert_eq!(decode_title(&HeaderMap::new()).unwrap(), "Untitled");
    }
}
