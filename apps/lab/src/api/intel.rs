use crate::AppState;
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

// GET /api/intel/whales
pub(crate) async fn get_whales(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let txs = state.intel.transactions.lock().await;
    let alerts = state.intel.whale_tracker.scan(&txs);
    let count = alerts.len();
    Json(serde_json::json!({
        "whales": alerts,
        "count": count,
        "threshold_usd": 100_000.0,
    }))
}

// GET /api/intel/whales/:address/profile
pub(crate) async fn get_whale_profile(
    State(state): State<Arc<AppState>>,
    Path(address): Path<String>,
) -> impl IntoResponse {
    let profiles = state.intel.wallet_profiles.lock().await;
    if let Some(profile) = profiles.iter().find(|p| p.address == address) {
        Json(serde_json::json!({
            "found": true,
            "profile": profile,
        }))
        .into_response()
    } else {
        Json(serde_json::json!({
            "found": false,
            "address": address,
            "profile": null,
        }))
        .into_response()
    }
}

// GET /api/intel/smart-money
pub(crate) async fn get_smart_money(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let txs = state.intel.transactions.lock().await;
    let profiles = state.intel.wallet_profiles.lock().await;
    let qualified = state.intel.smart_money_tracker.qualify_wallets(&profiles);
    let signals = state
        .intel
        .smart_money_tracker
        .generate_signals(&txs, &qualified);
    let count = signals.len();
    Json(serde_json::json!({
        "signals": signals,
        "count": count,
        "qualified_wallets": qualified.len(),
    }))
}

// GET /api/intel/smart-money/wallets
pub(crate) async fn get_smart_money_wallets(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let profiles = state.intel.wallet_profiles.lock().await;
    let qualified = state.intel.smart_money_tracker.qualify_wallets(&profiles);
    let wallets: Vec<_> = qualified.into_iter().cloned().collect();
    let count = wallets.len();
    Json(serde_json::json!({
        "wallets": wallets,
        "count": count,
    }))
}

// GET /api/intel/token/:mint/flow
pub(crate) async fn get_token_flow(
    State(state): State<Arc<AppState>>,
    Path(mint): Path<String>,
) -> impl IntoResponse {
    let txs = state.intel.transactions.lock().await;
    let now = chrono::Utc::now().timestamp();
    let one_hour_ago = now - 3600;
    let all_flows = state
        .intel
        .token_flow_analyzer
        .analyze(&txs, one_hour_ago, now);
    let flow = all_flows.into_iter().find(|f| f.token_mint == mint);
    match flow {
        Some(f) => Json(serde_json::json!({
            "found": true,
            "flow": f,
        }))
        .into_response(),
        None => Json(serde_json::json!({
            "found": false,
            "token_mint": mint,
            "flow": null,
        }))
        .into_response(),
    }
}

// GET /api/intel/clusters
pub(crate) async fn get_clusters(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let txs = state.intel.transactions.lock().await;
    let clusters = state.intel.cluster_detector.detect(&txs);
    let count = clusters.len();
    Json(serde_json::json!({
        "clusters": clusters,
        "count": count,
    }))
}
