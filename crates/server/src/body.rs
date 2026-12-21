//! Request bodies are read with a cap before any parsing (08, "Limits").

use crate::error::{ApiError, ApiResult};
use axum::body::{Body, Bytes};
use serde::de::DeserializeOwned;

/// Cap for JSON bodies.
pub const JSON_MAX: usize = 64 * 1024;
/// Cap for a `.drawio` save and for an image upload (08, "Limits").
pub const CONTENT_MAX: usize = 10 * 1024 * 1024;

pub async fn read(body: Body, max: usize) -> ApiResult<Bytes> {
    axum::body::to_bytes(body, max)
        .await
        .map_err(|_| ApiError::too_large(format!("request body over the limit of {max} bytes")))
}

pub async fn json<T: DeserializeOwned>(body: Body) -> ApiResult<T> {
    let bytes = read(body, JSON_MAX).await?;
    serde_json::from_slice(&bytes).map_err(|e| ApiError::invalid(format!("bad JSON body: {e}")))
}
