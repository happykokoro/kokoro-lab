use super::responses::{DriftResponse, RebalanceConfigResponse, TradePlanResponse};
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

/// Build a default RebalanceConfig from current state.
/// In the future, this will read from a `[rebalance]` section in strategy TOML.
fn get_rebalance_config(_state: &AppState) -> rebalance::RebalanceConfig {
    // TODO: Parse from strategy TOML when the [rebalance] section is added.
    // For now, return a sensible default.
    rebalance::RebalanceConfig::default()
}

/// Collect current holdings from open positions in state.
fn collect_holdings(state: &AppState) -> Vec<rebalance::CurrentHolding> {
    let mut holdings: Vec<rebalance::CurrentHolding> = Vec::new();

    for entry in state.positions.iter() {
        let pos = entry.value();
        if pos.status != shared::types::PositionStatus::Open {
            continue;
        }
        // Aggregate by token_mint (multiple open positions on same token)
        if let Some(existing) = holdings.iter_mut().find(|h| h.token_mint == pos.token_mint) {
            existing.value_sol += pos.amount_sol;
        } else {
            holdings.push(rebalance::CurrentHolding {
                token_mint: pos.token_mint.clone(),
                token_symbol: pos.token_symbol.clone(),
                value_sol: pos.amount_sol,
                liquidity_depth_sol: None,
            });
        }
    }

    holdings
}

/// GET /api/rebalance/drift — Compute current portfolio drift vs allocation targets.
pub(crate) async fn get_drift(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let config = get_rebalance_config(&state);
    let holdings = collect_holdings(&state);
    let now = chrono::Utc::now().timestamp();
    let drift = rebalance::compute_drift(&holdings, &config.targets, now);

    Json(DriftResponse { drift })
}

/// POST /api/rebalance/plan — Generate a trade plan to reduce portfolio drift.
pub(crate) async fn post_plan(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let config = get_rebalance_config(&state);
    let holdings = collect_holdings(&state);
    let now = chrono::Utc::now().timestamp();
    let drift = rebalance::compute_drift(&holdings, &config.targets, now);
    let plan = rebalance::generate_plan(&drift, &config);

    Json(TradePlanResponse { plan })
}

/// GET /api/rebalance/targets — Return current allocation targets and config.
pub(crate) async fn get_targets(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let config = get_rebalance_config(&state);
    let validation_error = rebalance::validate_targets(&config).err();

    Json(RebalanceConfigResponse {
        config,
        validation_error,
    })
}

/// POST /api/rebalance/execute — Execute a rebalance trade plan.
pub(crate) async fn execute_plan(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let config = get_rebalance_config(&state);
    let holdings = collect_holdings(&state);
    let now = chrono::Utc::now().timestamp();
    let drift = rebalance::compute_drift(&holdings, &config.targets, now);
    let plan = rebalance::generate_plan(&drift, &config);
    let trade_count = plan.trades.len();

    // In paper mode, log trades but don't actually execute
    if let Some(es) = &state.event_store() {
        es.append(
            event_store::EventType::TradeExecution,
            serde_json::json!({
                "action": "rebalance_execute",
                "trade_count": trade_count,
                "trades": plan.trades,
            }),
        )
        .ok();
    }

    Json(serde_json::json!({
        "executed": true,
        "mode": "paper",
        "trade_count": trade_count,
        "plan": plan,
        "note": "Rebalance executed in paper mode. Set EXECUTION_VENUE for live trading.",
    }))
}
