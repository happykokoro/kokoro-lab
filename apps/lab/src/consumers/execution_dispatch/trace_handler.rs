use crate::AppState;
use factor_core::{ComposedSignal, Direction};
use shared::types::{SignalAction, SignalMetadata, TradingSignal, TrendDirection};

/// Convert a ComposedSignal to a TradingSignal for the risk manager.
pub(crate) async fn composed_to_trading_signal(
    composed: &ComposedSignal,
    state: &AppState,
) -> TradingSignal {
    let strategy = state.strategy.read().await;
    let amount_sol = strategy.risk.max_position * composed.confidence;

    let current_price = state
        .blackboard
        .get::<f64>(&format!("price:{}", composed.token_mint))
        .unwrap_or(0.0);

    TradingSignal {
        signal_id: uuid::Uuid::new_v4().to_string(),
        timestamp: composed.timestamp,
        action: match composed.direction {
            Direction::Buy => SignalAction::Buy,
            Direction::Sell => SignalAction::Sell,
            Direction::Hold => SignalAction::Hold,
        },
        token_mint: composed.token_mint.clone(),
        token_symbol: None,
        amount_sol,
        confidence: composed.confidence,
        urgency: 0.5,
        source_wallet: "lab-pipeline".to_string(),
        price_at_signal: current_price,
        metadata: SignalMetadata {
            dex_used: "composite".to_string(),
            liquidity_usd: 0.0,
            holder_count: None,
            safety_score: 1.0,
            trend_direction: TrendDirection::Neutral,
            volatility: 0.0,
        },
        chain: None,
    }
}
