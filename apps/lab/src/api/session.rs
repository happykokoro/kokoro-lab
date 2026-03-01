use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Session snapshot persisted to disk for cross-restart recovery.
/// The frontend auto-saves this periodically; the Lab restores it on next load.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SessionSnapshot {
    /// Schema version for forward compatibility.
    pub version: u32,
    /// Unix timestamp (seconds) when saved.
    pub saved_at: i64,
    /// Serialized dashboard state (opaque JSON from frontend).
    pub dashboard: serde_json::Value,
}

const SESSION_FILE: &str = "data/lab-session.json";
const SESSION_VERSION: u32 = 1;

/// `POST /api/session/save` — persist dashboard state to disk.
pub(crate) async fn save_session(
    State(_state): State<Arc<AppState>>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let snapshot = SessionSnapshot {
        version: SESSION_VERSION,
        saved_at: chrono::Utc::now().timestamp(),
        dashboard: body,
    };

    // Ensure data directory exists
    if let Some(parent) = std::path::Path::new(SESSION_FILE).parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }

    match serde_json::to_string_pretty(&snapshot) {
        Ok(json) => match tokio::fs::write(SESSION_FILE, json).await {
            Ok(_) => Json(serde_json::json!({ "saved": true, "saved_at": snapshot.saved_at })),
            Err(e) => Json(serde_json::json!({ "saved": false, "error": e.to_string() })),
        },
        Err(e) => Json(serde_json::json!({ "saved": false, "error": e.to_string() })),
    }
}

/// `GET /api/session/restore` — load last saved dashboard state.
pub(crate) async fn restore_session(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    match tokio::fs::read_to_string(SESSION_FILE).await {
        Ok(contents) => match serde_json::from_str::<SessionSnapshot>(&contents) {
            Ok(snapshot) => Json(serde_json::json!({
                "found": true,
                "version": snapshot.version,
                "saved_at": snapshot.saved_at,
                "dashboard": snapshot.dashboard,
            })),
            Err(_) => Json(serde_json::json!({ "found": false })),
        },
        Err(_) => Json(serde_json::json!({ "found": false })),
    }
}
