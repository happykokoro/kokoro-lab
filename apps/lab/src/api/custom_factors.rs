use super::error::AppError;
use crate::AppState;
use axum::{
    extract::{Multipart, Path, State},
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

/// GET /api/custom-factors — List all uploaded WASM factors.
pub(crate) async fn list_factors(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let factors = state.wasm_factors().list();
    Json(serde_json::json!({ "factors": factors }))
}

/// POST /api/custom-factors/upload — Upload a WASM factor module.
/// Accepts multipart form with a "module" file field.
pub(crate) async fn upload_factor(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    let mut wasm_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(format!("multipart error: {e}")))?
    {
        if field.name() == Some("module") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::bad_request(format!("read error: {e}")))?;

            // Size limit: 5 MB
            if bytes.len() > 5 * 1024 * 1024 {
                return Err(AppError::bad_request("WASM module too large (max 5 MB)"));
            }

            wasm_bytes = Some(bytes.to_vec());
        }
    }

    let bytes = wasm_bytes.ok_or_else(|| AppError::bad_request("missing 'module' field"))?;
    let id = uuid::Uuid::new_v4().to_string();

    let meta = state
        .wasm_factors()
        .upload(id, bytes)
        .map_err(|e| AppError::internal(format!("upload failed: {e}")))?;

    Ok((axum::http::StatusCode::CREATED, Json(meta)))
}

/// GET /api/custom-factors/{id} — Get metadata for a specific factor.
pub(crate) async fn get_factor(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    match state.wasm_factors().get_meta(&id) {
        Some(meta) => Ok(Json(meta)),
        None => Err(AppError::not_found("factor not found")),
    }
}

/// DELETE /api/custom-factors/{id} — Delete an uploaded factor.
pub(crate) async fn delete_factor(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    if state.wasm_factors().delete(&id) {
        Ok(Json(serde_json::json!({ "deleted": true })))
    } else {
        Err(AppError::not_found("factor not found"))
    }
}
