use super::responses::{
    ConfidenceBreakdownResponse, ConfidenceComponent, ConvergenceHistoryResponse, FilterLayerState,
    FilterStateResponse, HorizonPrediction, PredictionInternalsResponse,
};
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

/// Extract the latest hierarchical-filters signal metadata.
fn get_hf_metadata(state: &AppState) -> Option<serde_json::Value> {
    for entry in state.active_signals.iter() {
        if entry.value().factor_name == "hierarchical-filters" {
            return Some(entry.value().metadata.clone());
        }
    }
    None
}

/// GET /api/diagnostics/filter-state
/// Returns H-infinity filter state for each layer (fast/medium/slow).
pub(crate) async fn get_filter_state(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let meta = get_hf_metadata(&state);

    let mut layers = Vec::new();
    let mut precision_active = false;
    let mut precision_ticks_remaining = 0usize;
    let mut precision_trigger = None;

    if let Some(ref meta) = meta {
        if let Some(fsm) = meta.get("filter_state_matrix") {
            for name in &["fast", "medium", "slow"] {
                if let Some(layer) = fsm.get(name) {
                    layers.push(FilterLayerState {
                        name: name.to_string(),
                        state: json_arr_f64_2(layer.get("state")),
                        p_matrix: json_arr_f64_4(layer.get("p_matrix")),
                        innovation: layer
                            .get("innovation")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        innovation_variance: layer
                            .get("innovation_variance")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        gain: json_arr_f64_2(layer.get("gain")),
                        r_effective: layer
                            .get("r_effective")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        reference_price: layer
                            .get("reference_price")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        gated: layer
                            .get("gated")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        inflated: layer
                            .get("inflated")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    });
                }
            }
        }

        precision_active = meta
            .get("precision_active")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        precision_ticks_remaining = meta
            .get("precision_ticks_remaining")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        precision_trigger = meta
            .get("precision_trigger")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
    }

    Json(FilterStateResponse {
        layers,
        precision_active,
        precision_ticks_remaining,
        precision_trigger,
    })
}

/// GET /api/diagnostics/confidence
/// Returns confidence breakdown with all components.
pub(crate) async fn get_confidence(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let meta = get_hf_metadata(&state);

    let mut total_confidence = 0.0;
    let mut filter_confidence = 0.0;
    let mut components = Vec::new();

    if let Some(ref meta) = meta {
        if let Some(cb) = meta.get("confidence_breakdown") {
            let fields = [
                "innovation_quality",
                "velocity_freshness",
                "filter_agreement",
                "uncertainty_conf",
                "regime_clarity",
                "regime_penalty",
                "reversal_penalty",
                "swap_pressure_mult",
                "volume_conf_mult",
                "momentum_quality",
                "innovation_consistency",
            ];
            for field in &fields {
                let value = cb.get(field).and_then(|v| v.as_f64()).unwrap_or(0.0);
                components.push(ConfidenceComponent {
                    name: field.to_string(),
                    value,
                });
            }
            filter_confidence = cb
                .get("filter_confidence")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            total_confidence = cb
                .get("full_confidence")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
        }
    }

    Json(ConfidenceBreakdownResponse {
        total_confidence,
        filter_confidence,
        components,
    })
}

/// GET /api/diagnostics/predictions
/// Returns per-horizon prediction internals.
pub(crate) async fn get_predictions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let meta = get_hf_metadata(&state);

    let mut horizons = Vec::new();

    if let Some(ref meta) = meta {
        if let Some(pds) = meta.get("prediction_diagnostics") {
            if let Some(arr) = pds.as_array() {
                for pd in arr {
                    horizons.push(HorizonPrediction {
                        horizon_secs: pd.get("horizon_secs").and_then(|v| v.as_u64()).unwrap_or(0),
                        branch: pd
                            .get("branch")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        predicted_price: pd
                            .get("predicted_price")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        drift: pd.get("drift").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        reversion_factor: pd
                            .get("reversion_factor")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        damping: pd.get("damping").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        filter_uncertainty: pd
                            .get("filter_uncertainty")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        conformal_low: pd
                            .get("conformal_low")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        conformal_high: pd
                            .get("conformal_high")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        hurst_exponent: pd
                            .get("hurst_exponent")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        prediction_source: pd
                            .get("prediction_source")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    });
                }
            }
        }
    }

    Json(PredictionInternalsResponse { horizons })
}

/// GET /api/diagnostics/convergence-history
/// Returns convergence gate event history.
pub(crate) async fn get_convergence_history(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let history = state.convergence_history().lock().await;
    let count = history.len();
    Json(ConvergenceHistoryResponse {
        events: history.clone(),
        count,
    })
}

/// GET /api/diagnostics/tenants
/// Returns multi-tenant resource usage and tenant list.
pub(crate) async fn get_tenant_info(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let usage = state.tenants().resource_usage();
    let tenant_ids = state.tenants().tenant_ids();

    let tenants: Vec<serde_json::Value> = tenant_ids
        .iter()
        .map(|tid| {
            let ctx = state.tenants().get_or_create(tid);
            serde_json::json!({
                "tenant_id": tid,
                "positions": ctx.positions.len(),
                "signals": ctx.signals.len(),
                "pending_signals": ctx.pending_signals.len(),
                "tracked_wallets": ctx.tracked_wallets.len(),
            })
        })
        .collect();

    Json(serde_json::json!({
        "tenant_count": usage.tenant_count,
        "total_positions": usage.total_positions,
        "total_signals": usage.total_signals,
        "tenants": tenants,
    }))
}

// ── Helpers ──

fn json_arr_f64_2(v: Option<&serde_json::Value>) -> [f64; 2] {
    match v.and_then(|v| v.as_array()) {
        Some(arr) if arr.len() >= 2 => [
            arr[0].as_f64().unwrap_or(0.0),
            arr[1].as_f64().unwrap_or(0.0),
        ],
        _ => [0.0, 0.0],
    }
}

fn json_arr_f64_4(v: Option<&serde_json::Value>) -> [f64; 4] {
    match v.and_then(|v| v.as_array()) {
        Some(arr) if arr.len() >= 4 => [
            arr[0].as_f64().unwrap_or(0.0),
            arr[1].as_f64().unwrap_or(0.0),
            arr[2].as_f64().unwrap_or(0.0),
            arr[3].as_f64().unwrap_or(0.0),
        ],
        _ => [0.0, 0.0, 0.0, 0.0],
    }
}
