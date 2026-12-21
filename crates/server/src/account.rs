//! The caller's account: `/api/me`, agent tokens (09, "Tokens"), export and deletion
//! (08, "Account export and deletion").

use crate::auth::{self, Auth, SessionAuth};
use crate::body;
use crate::crypto::{new_id, random_b64, sha256_hex};
use crate::documents::{access, image_ext, time};
use crate::error::{ApiError, ApiResult};
use crate::ratelimit::Bucket;
use crate::{audit, AppState};
use axum::body::Body;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use diagrove_store::Token;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub async fn me(State(state): State<AppState>, Auth(p, _): Auth) -> ApiResult<Json<Value>> {
    let identities = state.store.identities_of(&p.user.id).await?;
    let usage = state.store.usage(&p.user.id).await?;
    let csrf = match &p.via {
        auth::Via::Session { csrf, .. } => Value::String(csrf.clone()),
        auth::Via::Token(_) => Value::Null,
    };
    Ok(Json(json!({
        "id": p.user.id,
        "email": p.user.email,
        "name": p.user.name,
        "avatar_url": p.user.avatar_url,
        "admin": p.user.admin,
        "csrf": csrf,
        "identities": identities.iter().map(|i| json!({"provider": i.provider, "email": i.email})).collect::<Vec<_>>(),
        "usage": {"documents": usage.documents, "bytes": usage.bytes},
        "quota": {"documents": state.config.quota_documents, "bytes": state.config.quota_bytes},
    })))
}

fn token_json(t: &Token) -> Value {
    json!({
        "id": t.id,
        "name": t.name,
        "scope": t.scope,
        "documents": t.documents,
        "created_at": time(t.created_at),
        "last_used_at": t.last_used_at.map(time),
        "expires_at": t.expires_at.map(time),
    })
}

pub async fn tokens(
    State(state): State<AppState>,
    SessionAuth(p, _): SessionAuth,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(
        state
            .store
            .tokens(&p.user.id)
            .await?
            .iter()
            .map(token_json)
            .collect(),
    ))
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
    scope: String,
    #[serde(default)]
    documents: Option<Vec<String>>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    expires_at: Option<diagrove_store::Time>,
}

pub async fn create_token(
    State(state): State<AppState>,
    SessionAuth(p, ctx): SessionAuth,
    body: Body,
) -> ApiResult<Response> {
    let b: NewToken = body::json(body).await?;
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::invalid("name must be 1 to 100 characters"));
    }
    if b.scope != "read" && b.scope != "edit" {
        return Err(ApiError::invalid("scope must be read or edit"));
    }
    let now = state.clock.now();
    if b.expires_at.is_some_and(|e| e <= now) {
        return Err(ApiError::invalid("expires_at is in the past"));
    }
    if let Some(docs) = &b.documents {
        if docs.is_empty() || docs.len() > 1000 {
            return Err(ApiError::invalid(
                "documents must be null or a list of 1 to 1000 ids",
            ));
        }
        for d in docs {
            if access(&state, &p, d).await.is_err() {
                return Err(ApiError::invalid("every document must be one you can open"));
            }
        }
    }
    state
        .limiter
        .check(Bucket::Share, &p.user.id, state.config.rates.share, now)
        .await
        .map_err(ApiError::rate_limited)?;
    let secret = format!("dgv_{}", random_b64(32));
    let last4: String = secret[secret.len() - 4..].to_string();
    let t = state
        .store
        .create_token(
            &new_id(),
            &p.user.id,
            name,
            &sha256_hex(secret.as_bytes()),
            &last4,
            &b.scope,
            b.documents.as_deref(),
            b.expires_at,
            now,
        )
        .await?;
    audit::by(
        &state,
        &p,
        &ctx,
        "token_created",
        Some(&t.id),
        json!({"scope": t.scope, "limited": t.documents.is_some()}),
    )
    .await;
    let mut v = token_json(&t);
    v["token"] = Value::String(secret);
    let mut r = (StatusCode::CREATED, Json(v)).into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}

pub async fn delete_token(
    State(state): State<AppState>,
    Path(id): Path<String>,
    SessionAuth(p, ctx): SessionAuth,
) -> ApiResult<StatusCode> {
    if !state
        .store
        .revoke_token(&p.user.id, &id, state.clock.now())
        .await?
    {
        return Err(ApiError::not_found());
    }
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(&state, &p, &ctx, "token_revoked", Some(&id), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

/// File name for a document in the export: its title made safe, then its id.
fn export_name(title: &str, id: &str) -> String {
    let safe: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let safe = safe.trim().trim_matches('.');
    let safe = if safe.is_empty() { "document" } else { safe };
    format!("documents/{safe} ({id}).drawio")
}

/// Bytes handed to the response per write, so a large document or image is not copied
/// whole into the stream at once.
const EXPORT_CHUNK: usize = 256 * 1024;

/// What goes into the export, decided from metadata before anything is written, so the
/// length of the zip is known up front.
enum Source {
    /// A document's text at the version listed.
    Doc {
        id: String,
        version: i64,
    },
    Image {
        hash: String,
    },
    Manifest(Vec<u8>),
}

struct Entry {
    name: String,
    size: u64,
    source: Source,
}

fn entry_options(size: u64) -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(size >= u64::from(u32::MAX))
}

/// The entries of a user's export: every owned document at its current version, each
/// image once, and `manifest.json`.
async fn export_plan(state: &AppState, p: &auth::Principal) -> ApiResult<Vec<Entry>> {
    // Live documents are sealed first, so the archive has their latest state.
    for listed in state.store.list_owned(&p.user.id).await? {
        crate::sync::seal(state, &listed.doc.id).await?;
    }
    let docs = state.store.list_owned(&p.user.id).await?;
    let mut entries = Vec::new();
    let mut manifest = Vec::new();
    let mut written_images = std::collections::BTreeSet::new();
    for listed in &docs {
        let doc = &listed.doc;
        let name = export_name(&doc.title, &doc.id);
        entries.push(Entry {
            name: name.clone(),
            size: doc.size.max(0) as u64,
            source: Source::Doc {
                id: doc.id.clone(),
                version: doc.current_version,
            },
        });
        let mut image_files = Vec::new();
        for img in state.store.document_images(&doc.id).await? {
            let iname = format!("images/{}.{}", img.hash, image_ext(&img.mime));
            if written_images.insert(iname.clone()) {
                entries.push(Entry {
                    name: iname.clone(),
                    size: img.size.max(0) as u64,
                    source: Source::Image { hash: img.hash },
                });
            }
            image_files.push(iname);
        }
        manifest.push(json!({
            "id": doc.id,
            "title": doc.title,
            "version": doc.current_version,
            "updated_at": time(doc.updated_at),
            "file": name,
            "images": image_files,
        }));
    }
    let m = serde_json::to_vec_pretty(
        &json!({"user": p.user.id, "email": p.user.email, "documents": manifest}),
    )
    .expect("json");
    entries.push(Entry {
        name: "manifest.json".into(),
        size: m.len() as u64,
        source: Source::Manifest(m),
    });
    Ok(entries)
}

/// Counts what the zip writer produces.
#[derive(Default)]
struct Count(u64);

impl std::io::Write for Count {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The exact length of the zip: the same writer over zeros of each entry's size (the
/// stored layout depends only on names and sizes).
fn export_length(entries: &[(String, u64)]) -> zip::result::ZipResult<u64> {
    let zeros = vec![0u8; EXPORT_CHUNK];
    let mut zip = zip::ZipWriter::new_stream(Count::default());
    for (name, size) in entries {
        zip.start_file(name.as_str(), entry_options(*size))?;
        let mut left = *size;
        while left > 0 {
            let n = left.min(EXPORT_CHUNK as u64) as usize;
            zip.write_all(&zeros[..n])?;
            left -= n as u64;
        }
    }
    Ok(zip.finish()?.into_inner().0)
}

/// The zip writer's output, taken in chunks as it is written.
#[derive(Clone, Default)]
struct Chunks(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Chunks {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("export buffer").extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Chunks {
    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().expect("export buffer"))
    }
}

type ExportTx = mpsc::Sender<std::io::Result<Bytes>>;

/// Why an export stopped: the client went away, or something failed (logged).
enum Stop {
    Gone,
    Failed(String),
}

/// Writes the planned entries to `tx`, one document or image in memory at a time
/// (DP-12 F4), and returns the zip's last bytes unsent, so the export is audited before
/// the client holds all of it. An entry whose bytes no longer match the plan (a
/// document deleted or trimmed meanwhile) fails the export, since the length was
/// already sent.
async fn write_export(
    state: &AppState,
    entries: Vec<Entry>,
    tx: &ExportTx,
) -> Result<Vec<u8>, Stop> {
    let failed = |e: diagrove_store::Error| Stop::Failed(e.to_string());
    let zerr = |e: zip::result::ZipError| Stop::Failed(e.to_string());
    let out = Chunks::default();
    let mut zip = zip::ZipWriter::new_stream(out.clone());
    for entry in entries {
        let data: Vec<u8> = match entry.source {
            Source::Doc { id, version } => state
                .store
                .version_content(&id, version)
                .await
                .map_err(failed)?
                .ok_or_else(|| Stop::Failed(format!("document {id} changed during export")))?
                .into_bytes(),
            Source::Image { hash } => state.store.read_image(&hash).await.map_err(failed)?,
            Source::Manifest(m) => m,
        };
        if data.len() as u64 != entry.size {
            return Err(Stop::Failed(format!(
                "{} is {} bytes, {} expected",
                entry.name,
                data.len(),
                entry.size
            )));
        }
        zip.start_file(entry.name.as_str(), entry_options(entry.size))
            .map_err(zerr)?;
        for piece in data.chunks(EXPORT_CHUNK) {
            zip.write_all(piece)
                .map_err(|e| Stop::Failed(e.to_string()))?;
            let chunk = out.take();
            if !chunk.is_empty() {
                tx.send(Ok(Bytes::from(chunk)))
                    .await
                    .map_err(|_| Stop::Gone)?;
            }
        }
    }
    zip.finish().map_err(zerr)?;
    Ok(out.take())
}

/// `POST /api/me/export`: a zip with every owned document as `.drawio` (its last saved
/// text, byte for byte), its images under `images/`, and `manifest.json`. Streamed as
/// it is written with its length known up front, and limited per user by the `EXPORT`
/// bucket (DP-12 F4). A failure after the headers ends the response short of its
/// `Content-Length`, so the client sees a broken download, never a whole-looking one.
pub async fn export(
    State(state): State<AppState>,
    SessionAuth(p, ctx): SessionAuth,
) -> ApiResult<Response> {
    state
        .limiter
        .check(
            Bucket::Export,
            &p.user.id,
            state.config.rates.export,
            state.clock.now(),
        )
        .await
        .map_err(ApiError::rate_limited)?;
    let entries = export_plan(&state, &p).await?;
    let sizes: Vec<(String, u64)> = entries.iter().map(|e| (e.name.clone(), e.size)).collect();
    let length = tokio::task::spawn_blocking(move || export_length(&sizes))
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(|e| {
            tracing::error!(error = %e, "export length failed");
            ApiError::internal()
        })?;
    let documents = entries
        .iter()
        .filter(|e| matches!(e.source, Source::Doc { .. }))
        .count();
    let (tx, rx) = mpsc::channel::<std::io::Result<Bytes>>(4);
    tokio::spawn(async move {
        match write_export(&state, entries, &tx).await {
            Ok(rest) => {
                audit::by(
                    &state,
                    &p,
                    &ctx,
                    "account_exported",
                    Some(&p.user.id),
                    json!({"documents": documents}),
                )
                .await;
                let _ = tx.send(Ok(Bytes::from(rest))).await;
            }
            Err(Stop::Gone) => {}
            Err(Stop::Failed(why)) => {
                tracing::error!(error = %why, "export failed");
                let _ = tx.send(Err(std::io::Error::other("export failed"))).await;
            }
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let mut r = (StatusCode::OK, Body::from_stream(stream)).into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"diagrove-export.zip\""),
    );
    Ok(r)
}

#[derive(Deserialize)]
struct DeleteBody {
    confirm_email: String,
}

pub async fn delete_me(
    State(state): State<AppState>,
    SessionAuth(p, ctx): SessionAuth,
    body: Body,
) -> ApiResult<Response> {
    let b: DeleteBody = body::json(body).await?;
    if !b.confirm_email.trim().eq_ignore_ascii_case(&p.user.email) {
        return Err(ApiError::invalid(
            "confirm_email does not match the account's email",
        ));
    }
    state
        .store
        .delete_account(&p.user.id, state.clock.now())
        .await?;
    crate::sync::changed(&state, crate::sync::Scope::All).await;
    audit::by(
        &state,
        &p,
        &ctx,
        "account_deleted",
        Some(&p.user.id),
        json!({"purge_after_days": diagrove_store::DELETION_GRACE_DAYS}),
    )
    .await;
    audit::by(
        &state,
        &p,
        &ctx,
        "account_disabled",
        Some(&p.user.id),
        json!({"by": "account_deleted"}),
    )
    .await;
    let mut r = StatusCode::NO_CONTENT.into_response();
    if let Ok(v) = HeaderValue::from_str(&auth::clear_session_cookie()) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_names() {
        assert_eq!(
            super::export_name("a/b: c", "X1"),
            "documents/a_b_ c (X1).drawio"
        );
        assert_eq!(
            super::export_name("..", "X1"),
            "documents/document (X1).drawio"
        );
    }
}
