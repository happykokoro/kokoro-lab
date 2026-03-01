use crate::alerts::channels;
use crate::alerts::config::{AlertPreferences, ChannelConfig};
use crate::AppState;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::Json;
use std::sync::Arc;

// ─── GET /api/alerts/channels ───────────────────────────────

pub(crate) async fn get_channels(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let channels = state.alert_config().get_channels().await;
    Json(serde_json::json!({ "channels": channels }))
}

// ─── POST /api/alerts/channels ──────────────────────────────

pub(crate) async fn upsert_channel(
    State(state): State<Arc<AppState>>,
    Json(channel): Json<ChannelConfig>,
) -> impl IntoResponse {
    state.alert_config().upsert_channel(channel).await;
    Json(serde_json::json!({ "ok": true }))
}

// ─── DELETE /api/alerts/channels/:id ────────────────────────

pub(crate) async fn delete_channel(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let removed = state.alert_config().remove_channel(&id).await;
    Json(serde_json::json!({ "removed": removed }))
}

// ─── POST /api/alerts/channels/:id/test ─────────────────────

pub(crate) async fn test_channel(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let all = state.alert_config().get_channels().await;
    let channel = match all.iter().find(|c| c.id == id) {
        Some(c) => c,
        None => {
            return Json(serde_json::json!({
                "success": false,
                "error": "Channel not found"
            }));
        }
    };

    match channels::send(
        channel,
        "Test Alert",
        "This is a test from Kokoro Alpha Lab.",
    )
    .await
    {
        Ok(()) => Json(serde_json::json!({ "success": true })),
        Err(e) => Json(serde_json::json!({
            "success": false,
            "error": e.to_string()
        })),
    }
}

// ─── GET /api/alerts/preferences ────────────────────────────

pub(crate) async fn get_preferences(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let prefs = state.alert_config().get_preferences().await;
    Json(prefs)
}

// ─── PUT /api/alerts/preferences ────────────────────────────

pub(crate) async fn update_preferences(
    State(state): State<Arc<AppState>>,
    Json(prefs): Json<AlertPreferences>,
) -> impl IntoResponse {
    state.alert_config().update_preferences(prefs).await;
    Json(serde_json::json!({ "ok": true }))
}

// ─── GET /api/alerts/history ────────────────────────────────

pub(crate) async fn get_history(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let history = state.alert_config().get_history(100).await;
    Json(serde_json::json!({ "history": history, "count": history.len() }))
}
