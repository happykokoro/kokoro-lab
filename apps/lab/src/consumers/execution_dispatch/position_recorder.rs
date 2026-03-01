use crate::sse::{PositionEvent, SSEEvent};
use crate::AppState;
use shared::types::{PositionStatus, TradingSignal};

/// Execution metadata to propagate into a Position.
pub(crate) struct ExecutionData {
    pub intended_price: f64,
    pub fill_price: f64,
    pub slippage_bps: f64,
    pub cost_bps: f64,
    pub latency_ms: u64,
    pub tx_signature: Option<String>,
    pub backend: String,
    pub sized_amount_sol: f64,
}

/// Open a position in the dashboard state.
pub(crate) async fn open_position(
    state: &AppState,
    signal: &TradingSignal,
    current_price: f64,
    contributing_factors: Option<Vec<String>>,
    exec_data: Option<ExecutionData>,
) {
    // Use same ID for both stores so closed_ids from update_prices match dashboard
    let position_id = uuid::Uuid::new_v4().to_string();

    let entry_price = exec_data
        .as_ref()
        .map(|e| e.fill_price)
        .unwrap_or(current_price);
    let amount_sol = exec_data
        .as_ref()
        .map(|e| e.sized_amount_sol)
        .unwrap_or(signal.amount_sol);

    let position = shared::types::Position {
        id: position_id.clone(),
        token_mint: signal.token_mint.clone(),
        token_symbol: signal.token_symbol.clone(),
        entry_price,
        current_price,
        amount_sol,
        token_amount: if entry_price > 0.0 {
            amount_sol / entry_price
        } else {
            0.0
        },
        entry_timestamp: signal.timestamp,
        source_signal_id: signal.signal_id.clone(),
        source_wallet: signal.source_wallet.clone(),
        status: PositionStatus::Open,
        pnl_sol: 0.0,
        pnl_pct: 0.0,
        stop_loss_pct: -0.15,
        take_profit_pct: 0.50,
        close_reason: None,
        closed_at: None,
        user_id: None,
        stop_loss_breach_start: None,
        take_profit_breach_start: None,
        contributing_factors,
        intended_price: exec_data.as_ref().map(|e| e.intended_price),
        fill_price: exec_data.as_ref().map(|e| e.fill_price),
        execution_slippage_bps: exec_data.as_ref().map(|e| e.slippage_bps),
        execution_cost_bps: exec_data.as_ref().map(|e| e.cost_bps),
        execution_latency_ms: exec_data.as_ref().map(|e| e.latency_ms),
        tx_signature: exec_data.as_ref().and_then(|e| e.tx_signature.clone()),
        execution_backend: exec_data.as_ref().map(|e| e.backend.clone()),
        direction: Some(match signal.action {
            shared::types::SignalAction::Buy => "long".to_string(),
            shared::types::SignalAction::Sell => "short".to_string(),
            shared::types::SignalAction::Hold => "flat".to_string(),
        }),
    };

    // Also open in risk manager's position store with same ID
    state
        .risk_positions
        .open_position_with_id(signal, &position_id)
        .await;

    // Broadcast SSE event for real-time frontend updates
    state.sse_bus().publish(SSEEvent::Position(PositionEvent {
        id: position.id.clone(),
        token_mint: position.token_mint.clone(),
        direction: position.direction.clone().unwrap_or_default(),
        amount_sol: position.amount_sol,
        entry_price: position.entry_price,
        unrealized_pnl: 0.0,
        status: format!("{:?}", position.status),
    }));

    state.positions.insert(position.id.clone(), position);

    // Update blackboard token list
    state.blackboard.set(
        &format!("token:{}", signal.token_mint),
        signal.token_mint.clone(),
    );
}
