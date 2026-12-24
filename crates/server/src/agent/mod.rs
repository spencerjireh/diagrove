//! The agent API (docs/specs/09-agent-api.md, "Agent API contract (M4)"): live reads
//! of a page in forms suited to a model (pages, outline, elements, image, export),
//! the atomic batch of operations, and the MCP endpoint over the same routes.
//!
//! Every route reads or writes the live document through its task (`sync`) and does
//! not seal a version. The functions that take a [`Principal`] are the routes
//! themselves; the HTTP handlers and the MCP tools both call them, so permissions,
//! limits and errors are one definition.

pub mod batch;
pub mod elements;
pub mod image;
pub mod mcp;
pub mod outline;
pub mod schema;
pub mod text;

use crate::auth::{Auth, Ctx, Principal};
use crate::documents::{access, limit, need, Access};
use crate::error::{ApiError, ApiResult};
use crate::ratelimit::Bucket;
use crate::sync::{LivePages, LiveRead};
use crate::{audit, body, AppState};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use diagrove_model::Page;
use image::{Crop, Format};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub const STATE_HEADER: &str = "x-diagrove-state";
/// Cap on the body of a batch, read before parsing.
const BATCH_MAX: usize = 4 * 1024 * 1024;

type Params = HashMap<String, String>;

/// The caller's access (viewer and up) and the live document.
async fn open(state: &AppState, p: &Principal, id: &str) -> ApiResult<(Access, LiveRead)> {
    let a = access(state, p, id).await?;
    let live = crate::sync::read(state, id).await?;
    Ok((a, live))
}

/// The page `name` names (a key or `@N`): its position, key and content.
fn find_page<'a>(pages: &'a LivePages, name: &str) -> ApiResult<(usize, &'a str, &'a Page)> {
    let keys: Vec<&str> = pages.keys.iter().map(String::as_str).collect();
    let key = batch::resolve_page(&keys, name).ok_or_else(ApiError::not_found)?;
    let index = keys
        .iter()
        .position(|k| *k == key)
        .ok_or_else(ApiError::not_found)?;
    let page = pages
        .document
        .pages
        .get(index)
        .ok_or_else(ApiError::not_found)?;
    Ok((index, &pages.keys[index], page))
}

/// Runs picture work off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        tracing::error!(error = %e, "a picture task failed");
        ApiError::internal()
    })?
}

/// `GET /api/documents/{id}/pages`.
pub async fn pages(state: &AppState, p: &Principal, id: &str) -> ApiResult<Value> {
    let (_, live) = open(state, p, id).await?;
    let pages = live.pages;
    blocking(move || {
        let list: Vec<Value> = pages
            .document
            .pages
            .iter()
            .zip(&pages.keys)
            .enumerate()
            .map(|(index, (page, key))| {
                json!({
                    "key": key,
                    "name": page.name,
                    "index": index,
                    "elements": elements::count(page),
                    "bounds": elements::page_bounds(page).map(elements::rect),
                })
            })
            .collect();
        Ok(Value::Array(list))
    })
    .await
}

/// `GET /api/documents/{id}/pages/{page}/outline`: the outline and the state.
pub async fn read_outline(
    state: &AppState,
    p: &Principal,
    id: &str,
    page: &str,
) -> ApiResult<(String, String)> {
    let (_, live) = open(state, p, id).await?;
    let pages = live.pages;
    let name = page.to_owned();
    let text = blocking(move || {
        let (_, key, page) = find_page(&pages, &name)?;
        Ok(outline::outline(page, key, elements::page_bounds(page)))
    })
    .await?;
    Ok((text, live.state))
}

/// `GET /api/documents/{id}/pages/{page}/elements?ids=a,b`: the body and the state.
pub async fn read_elements(
    state: &AppState,
    p: &Principal,
    id: &str,
    page: &str,
    ids: Option<&[String]>,
) -> ApiResult<(Value, String)> {
    let (_, live) = open(state, p, id).await?;
    let (_, key, page) = find_page(&live.pages, page)?;
    if let Some(ids) = ids {
        if ids.iter().any(|id| !page.contains(id)) {
            return Err(ApiError::not_found());
        }
    }
    let list: Vec<Value> = page
        .tree_order()
        .into_iter()
        .filter(|e| ids.is_none_or(|ids| ids.contains(&e.id)))
        .map(|e| elements::element(page, e))
        .collect();
    let body = json!({
        "page": {"key": key, "name": page.name, "settings": page.settings},
        "elements": list,
    });
    Ok((body, live.state))
}

/// What the image route was asked for.
pub struct ImageRequest {
    pub format: Format,
    pub scale: f64,
    pub crop: Crop,
}

impl ImageRequest {
    /// From `format`, `scale`, `ids` and `region` (400 `invalid` for a bad value or
    /// for both `ids` and `region`).
    pub fn parse(
        format: Option<&str>,
        scale: Option<&str>,
        ids: Option<&str>,
        region: Option<&str>,
    ) -> ApiResult<ImageRequest> {
        let format = match format.unwrap_or("png") {
            "png" => Format::Png,
            "svg" => Format::Svg,
            _ => return Err(ApiError::bad_request("format must be png or svg")),
        };
        let crop = match (ids, region) {
            (Some(_), Some(_)) => {
                return Err(ApiError::bad_request("give ids or region, not both"))
            }
            (Some(ids), None) => Crop::Ids(image::parse_ids(ids)?),
            (None, Some(r)) => Crop::Region(image::parse_region(r)?),
            (None, None) => Crop::Page,
        };
        Ok(ImageRequest {
            format,
            scale: image::parse_scale(scale)?,
            crop,
        })
    }
}

/// `GET /api/documents/{id}/pages/{page}/image`: the picture and the state.
pub async fn page_image(
    state: &AppState,
    p: &Principal,
    id: &str,
    page: &str,
    req: ImageRequest,
) -> ApiResult<(Vec<u8>, String)> {
    let (_, live) = open(state, p, id).await?;
    let pages: Arc<LivePages> = live.pages;
    let name = page.to_owned();
    let bytes = blocking(move || {
        let (_, _, page) = find_page(&pages, &name)?;
        image::render(page, req.format, req.scale, &req.crop)
    })
    .await?;
    Ok((bytes, live.state))
}

/// What the export route answers with.
pub struct Exported {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub extension: &'static str,
    pub title: String,
    pub state: String,
}

/// `GET /api/documents/{id}/export?format=drawio|svg|png&page=<page>&scale=<n>`.
pub async fn export(
    state: &AppState,
    p: &Principal,
    id: &str,
    format: Option<&str>,
    page: Option<&str>,
    scale: Option<&str>,
) -> ApiResult<Exported> {
    let (a, live) = open(state, p, id).await?;
    let title = a.doc.title;
    let pages = live.pages;
    let done = |bytes, mime, extension| Exported {
        bytes,
        mime,
        extension,
        title,
        state: live.state,
    };
    match format {
        Some("drawio") => {
            if page.is_some() {
                return Err(ApiError::bad_request(
                    "a .drawio export holds every page: page is not allowed",
                ));
            }
            let text =
                blocking(move || Ok(diagrove_compat_drawio::export(&pages.document))).await?;
            Ok(done(
                text.into_bytes(),
                "application/xml; charset=utf-8",
                "drawio",
            ))
        }
        Some(f @ ("svg" | "png")) => {
            let format = if f == "svg" { Format::Svg } else { Format::Png };
            let scale = image::parse_scale(scale)?;
            let name = page.unwrap_or("@1").to_owned();
            let bytes = blocking(move || {
                let (_, _, page) = find_page(&pages, &name)?;
                image::render(page, format, scale, &Crop::Page)
            })
            .await?;
            let extension = if format == Format::Svg { "svg" } else { "png" };
            Ok(done(bytes, format.mime(), extension))
        }
        _ => Err(ApiError::bad_request("format must be drawio, svg or png")),
    }
}

/// `POST /api/documents/{id}/ops`: applies a batch; the answer is the route's body.
pub async fn apply(
    state: &AppState,
    p: &Principal,
    ctx: &Ctx,
    id: &str,
    body: Value,
) -> ApiResult<Value> {
    let a = access(state, p, id).await?;
    need(&a, 2, "editing")?;
    let batch = batch::parse(body)?;
    // Each batch counts as one save (08 "Limits").
    limit(state, p, Bucket::Save).await?;
    let ops = batch.ops.len();
    let req = crate::sync::BatchRequest {
        batch,
        principal: p.clone(),
    };
    let answer = crate::sync::batch(state, id, req).await?;
    // The audit log records each batch, not its content.
    audit::by(state, p, ctx, "ops_applied", Some(id), json!({"ops": ops})).await;
    Ok(answer)
}

// The HTTP handlers.

fn with_state(mut r: Response, state: &str) -> Response {
    if let Ok(v) = HeaderValue::from_str(state) {
        r.headers_mut().insert(STATE_HEADER, v);
    }
    r
}

fn typed(bytes: Vec<u8>, mime: &'static str) -> Response {
    let mut r = bytes.into_response();
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    r
}

pub async fn pages_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, _): Auth,
) -> ApiResult<Json<Value>> {
    Ok(Json(pages(&state, &p, &id).await?))
}

pub async fn outline_route(
    State(state): State<AppState>,
    Path((id, page)): Path<(String, String)>,
    Auth(p, _): Auth,
) -> ApiResult<Response> {
    let (text, tag) = read_outline(&state, &p, &id, &page).await?;
    Ok(with_state(
        typed(text.into_bytes(), "text/plain; charset=utf-8"),
        &tag,
    ))
}

pub async fn elements_route(
    State(state): State<AppState>,
    Path((id, page)): Path<(String, String)>,
    Query(q): Query<Params>,
    Auth(p, _): Auth,
) -> ApiResult<Response> {
    let ids = q.get("ids").map(|s| image::parse_ids(s)).transpose()?;
    let (body, tag) = read_elements(&state, &p, &id, &page, ids.as_deref()).await?;
    Ok(with_state(Json(body).into_response(), &tag))
}

pub async fn image_route(
    State(state): State<AppState>,
    Path((id, page)): Path<(String, String)>,
    Query(q): Query<Params>,
    Auth(p, _): Auth,
) -> ApiResult<Response> {
    let get = |k: &str| q.get(k).map(String::as_str);
    let req = ImageRequest::parse(get("format"), get("scale"), get("ids"), get("region"))?;
    let mime = req.format.mime();
    let (bytes, tag) = page_image(&state, &p, &id, &page, req).await?;
    let mut r = with_state(typed(bytes, mime), &tag);
    if mime == Format::Svg.mime() {
        // An SVG opened on its own runs nothing (as stored SVG images, DP-12 F10).
        r.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(crate::documents::SVG_CSP),
        );
    }
    Ok(r)
}

/// `attachment` with the document's title as the file name: an ASCII fallback and
/// the exact name in `filename*` (RFC 6266).
fn attachment(title: &str, extension: &str) -> HeaderValue {
    let ascii: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii = ascii.trim();
    let ascii = if ascii.is_empty() { "document" } else { ascii };
    let exact = percent_encoding::utf8_percent_encode(
        &format!("{title}.{extension}"),
        percent_encoding::NON_ALPHANUMERIC,
    )
    .to_string();
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{ascii}.{extension}\"; filename*=UTF-8''{exact}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

pub async fn export_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Params>,
    Auth(p, _): Auth,
) -> ApiResult<Response> {
    let get = |k: &str| q.get(k).map(String::as_str);
    let e = export(&state, &p, &id, get("format"), get("page"), get("scale")).await?;
    let mut r = with_state(typed(e.bytes, e.mime), &e.state);
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_DISPOSITION,
        attachment(&e.title, e.extension),
    );
    // User-supplied markup must not render on this origin (DP-12 F3).
    if e.extension != "png" {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(crate::documents::RAW_CONTENT_CSP),
        );
    }
    Ok(r)
}

pub async fn ops_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Auth(p, ctx): Auth,
    body: Body,
) -> ApiResult<Json<Value>> {
    // Access first, so a caller without it learns nothing from the body's fate.
    let a = access(&state, &p, &id).await?;
    need(&a, 2, "editing")?;
    let bytes = body::read(body, BATCH_MAX).await?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|e| ApiError::bad_request(format!("bad JSON body: {e}")))?;
    Ok(Json(apply(&state, &p, &ctx, &id, value).await?))
}
