use super::responses::MicrostructureResponse;
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use serde_json::json;
use std::sync::Arc;

pub(crate) async fn get_microstructure_state(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let mut order_flow = json!({});
    let mut whales = json!({ "active_signals": [], "net_pressure": 0.0, "whale_count_recent": 0 });
    let mut clusters = json!({ "active": [] });
    let mut convergence = json!({
        "model_stress": 0.0, "stress_threshold": 0.3, "stress_active": false,
        "spectral_event": false, "event_threshold": 6.0, "gate_blocked": false
    });

    for entry in state.active_signals.iter() {
        let signal = entry.value();
        if signal.factor_name != "hierarchical-filters" {
            continue;
        }

        if let Some(flow) = signal.metadata.get("order_flow") {
            order_flow = flow.clone();
        }
        if let Some(whale_signals) = signal.metadata.get("whale_signals") {
            let whale_arr = whale_signals.as_array().cloned().unwrap_or_default();
            let net = signal
                .metadata
                .get("whale_net_pressure")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            whales = json!({
                "active_signals": whale_arr,
                "net_pressure": net,
                "whale_count_recent": whale_arr.len(),
            });
        }
        if let Some(active_clusters) = signal.metadata.get("active_clusters") {
            clusters = json!({ "active": active_clusters });
        }
        if let Some(conv) = signal.metadata.get("convergence") {
            convergence = conv.clone();
        } else {
            let stress = signal
                .metadata
                .get("model_stress")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let spectral = signal
                .metadata
                .get("spectral_event")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let gate_blocked = signal
                .metadata
                .get("convergence_blocked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            convergence = json!({
                "model_stress": stress,
                "stress_threshold": 0.3,
                "stress_active": stress > 0.3,
                "spectral_event": spectral,
                "event_threshold": 6.0,
                "gate_blocked": gate_blocked,
            });
        }
    }

    let mut momentum_consensus = json!({
        "direction": 0.0, "magnitude": 0.0, "confidence": 0.0,
        "flow_weight": 0.0, "whale_weight": 0.0, "cluster_weight": 0.0, "velocity_weight": 0.0
    });
    for entry in state.active_signals.iter() {
        let signal = entry.value();
        if signal.factor_name == "hierarchical-filters" {
            if let Some(mc) = signal.metadata.get("momentum_consensus") {
                momentum_consensus = mc.clone();
            }
            break;
        }
    }

    Json(MicrostructureResponse {
        order_flow,
        whales,
        clusters,
        convergence,
        momentum_consensus,
    })
}
