use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct DeployRequest {
    strategy: String,
    #[serde(default)]
    config: serde_json::Value,
}

// GET /api/mev/bots
pub(crate) async fn get_bots(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "MEV bot listing is not yet implemented"
        })),
    )
}

// POST /api/mev/deploy
pub(crate) async fn deploy_bot(
    State(_state): State<Arc<AppState>>,
    Json(_req): Json<DeployRequest>,
) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "MEV bot deployment is not yet implemented"
        })),
    )
}

// POST /api/mev/bots/:id/stop
pub(crate) async fn stop_bot(
    State(_state): State<Arc<AppState>>,
    Path(_id): Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "MEV bot stopping is not yet implemented"
        })),
    )
}

// GET /api/mev/bots/:id/status
pub(crate) async fn bot_status(
    State(_state): State<Arc<AppState>>,
    Path(_id): Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "MEV bot status is not yet implemented"
        })),
    )
}

// GET /api/mev/bots/:id/opportunities
pub(crate) async fn bot_opportunities(
    State(_state): State<Arc<AppState>>,
    Path(_id): Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "MEV bot opportunities listing is not yet implemented"
        })),
    )
}
