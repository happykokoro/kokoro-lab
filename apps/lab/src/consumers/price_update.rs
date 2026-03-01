use crate::AppState;
use attribution::TradeAttribution;
use factor_core::{Direction, FactorInput, FactorInputType};

/// Process a price update: update blackboard, position P&L, SL/TP sync,
/// attribution feedback, and prediction event count increment.
pub(crate) async fn process_price_update(state: &AppState, token_mint: &str, input: &FactorInput) {
    if input.input_type == FactorInputType::PriceUpdate {
        if let Some(price) = input.payload.get("price").and_then(|p| p.as_f64()) {
            state
                .blackboard
                .set(&format!("price:{}", token_mint), price);

            // Update position P&L in dashboard DashMap
            for mut pos in state.positions.iter_mut() {
                if pos.token_mint == token_mint && pos.status == shared::types::PositionStatus::Open
                {
                    pos.current_price = price;
                    if pos.entry_price > 0.0 {
                        pos.pnl_pct = ((price - pos.entry_price) / pos.entry_price) * 100.0;
                        pos.pnl_sol = pos.amount_sol * pos.pnl_pct / 100.0;
                    }
                }
            }

            // Feed price to risk position store (SL/TP logic)
            let closed_ids = state
                .risk_positions
                .update_prices(&[(token_mint.to_string(), price)])
                .await;

            for position_id in &closed_ids {
                if let Some(closed_pos) = state.risk_positions.get_position_by_id(position_id).await
                {
                    // Sync status to dashboard DashMap
                    if let Some(mut dash_pos) = state.positions.get_mut(position_id) {
                        dash_pos.status = closed_pos.status.clone();
                        dash_pos.close_reason = closed_pos.close_reason.clone();
                        dash_pos.closed_at = closed_pos.closed_at;
                        // Risk store uses decimal pnl_pct; dashboard uses percentage
                        dash_pos.pnl_pct = closed_pos.pnl_pct * 100.0;
                        dash_pos.pnl_sol = closed_pos.pnl_sol;

                        state.log_event(
                            event_store::EventType::PositionClosed,
                            serde_json::to_value(&*dash_pos).unwrap_or_default(),
                        );

                        // Universe outcome tracking
                        state.universe().record_signal_outcome(
                            &dash_pos.token_mint,
                            dash_pos.pnl_sol >= 0.0,
                        );

                        // Attribution feedback
                        if let Some(factors) = &dash_pos.contributing_factors {
                            let direction = if dash_pos.pnl_sol >= 0.0 {
                                Direction::Buy
                            } else {
                                Direction::Sell
                            };
                            let factor_count = factors.len().max(1) as f64;
                            // Look up per-factor confidence from active signals store
                            let signal_confidences: std::collections::HashMap<String, f64> =
                                factors
                                    .iter()
                                    .filter_map(|f| {
                                        state
                                            .active_signals
                                            .signals_for_token(&dash_pos.token_mint)
                                            .iter()
                                            .find(|s| s.factor_name == *f)
                                            .map(|s| (f.clone(), s.confidence))
                                    })
                                    .collect();
                            for factor_name in factors {
                                // Use actual signal confidence if available, else fallback
                                // TODO: persist confidence on Position to avoid stale lookups
                                let confidence = signal_confidences
                                    .get(factor_name)
                                    .copied()
                                    .unwrap_or(0.5);
                                state.attribution().record_trade(&TradeAttribution {
                                    factor_name: factor_name.clone(),
                                    token_mint: dash_pos.token_mint.clone(),
                                    direction,
                                    pnl_sol: dash_pos.pnl_sol / factor_count,
                                    confidence_at_signal: confidence,
                                    timestamp: chrono::Utc::now().timestamp(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Increment event counts for pending predictions on this token
    let mut store = state.prediction_store().lock().await;
    store.increment_event_counts(token_mint);
}
