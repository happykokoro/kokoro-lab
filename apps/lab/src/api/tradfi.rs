use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

// GET /api/tradfi/positions
pub(crate) async fn get_positions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // Filter positions with contributing_factors containing equity/options factors
    let tradfi_positions: Vec<_> = state
        .positions
        .iter()
        .filter(|e| {
            e.value()
                .contributing_factors
                .as_ref()
                .map(|fs| {
                    fs.iter()
                        .any(|f| f.starts_with("equity-") || f.starts_with("options-"))
                })
                .unwrap_or(false)
        })
        .map(|e| e.value().clone())
        .collect();
    let count = tradfi_positions.len();
    Json(serde_json::json!({
        "positions": tradfi_positions,
        "count": count,
    }))
}

// GET /api/tradfi/greeks
pub(crate) async fn get_greeks(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "Portfolio Greeks computation is not yet implemented"
        })),
    )
}

// GET /api/tradfi/risk
pub(crate) async fn get_risk(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "TradFi risk metrics are not yet implemented"
        })),
    )
}

// GET /api/tradfi/stress-test
pub(crate) async fn get_stress_test(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "error": "not_implemented",
            "message": "TradFi stress testing is not yet implemented"
        })),
    )
}
