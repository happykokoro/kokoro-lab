use crate::AppState;
use factor_core::{FactorInput, FactorInputType};

pub(crate) fn parse_swap_input(_state: &AppState, value: serde_json::Value) -> Option<FactorInput> {
    let swap: shared::types::DetectedSwap = serde_json::from_value(value.clone()).ok()?;
    let token_mint = if swap.action == shared::types::SwapAction::Buy {
        swap.token_out.mint.clone()
    } else {
        swap.token_in.mint.clone()
    };
    Some(FactorInput {
        input_type: FactorInputType::Swap,
        token_mint,
        timestamp: swap.timestamp,
        payload: value,
        chain: None,
    })
}

pub(crate) fn parse_price_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let token_mint = value.get("token_mint")?.as_str()?.to_string();
    let timestamp = value
        .get("timestamp")
        .and_then(|t| t.as_i64())
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    Some(FactorInput {
        input_type: FactorInputType::PriceUpdate,
        token_mint,
        timestamp,
        payload: value,
        chain: None,
    })
}

pub(crate) fn parse_ofi_input(_state: &AppState, value: serde_json::Value) -> Option<FactorInput> {
    let token_mint = value.get("token_mint")?.as_str()?.to_string();
    let timestamp = value
        .get("timestamp")
        .and_then(|t| t.as_i64())
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    Some(FactorInput {
        input_type: FactorInputType::OfiUpdate,
        token_mint,
        timestamp,
        payload: value,
        chain: None,
    })
}

pub(crate) fn parse_cluster_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let token_mint = value.get("token_mint")?.as_str()?.to_string();
    let timestamp = value
        .get("timestamp")
        .and_then(|t| t.as_i64())
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    Some(FactorInput {
        input_type: FactorInputType::ClusterEvent,
        token_mint,
        timestamp,
        payload: value,
        chain: None,
    })
}

pub(crate) fn parse_pool_state_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let pool: shared::types::PoolState = serde_json::from_value(value.clone()).ok()?;
    // Use token_a as the primary token_mint for factor routing
    Some(FactorInput {
        input_type: FactorInputType::DepthUpdate,
        token_mint: pool.token_a.clone(),
        timestamp: pool.timestamp,
        payload: serde_json::json!({
            "tick_data": pool.tick_data,
            "current_tick": pool.current_tick,
            "pool_address": pool.pool_address,
            "dex": pool.dex,
            "fee_rate": pool.fee_rate,
        }),
        chain: None,
    })
}

pub(crate) fn parse_discovery_input(
    state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let event: shared::types::TokenDiscoveryEvent = serde_json::from_value(value).ok()?;
    state.universe().handle_discovery(&event);
    None
}
