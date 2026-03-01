use crate::AppState;
use decision_trace::DecisionTrace;
use factor_core::FactorInput;
use tracing::warn;

use super::execution_dispatch::{composed_to_trading_signal, dispatch_verdict};
use super::prediction_recording::record_predictions;
use super::price_update::process_price_update;
use super::signal_storage::store_signal;

pub(crate) async fn run_pipeline(state: &AppState, input: FactorInput) {
    let token_mint = input.token_mint.clone();

    // Pre-step: update blackboard, position P&L, prediction event counts
    process_price_update(state, &token_mint, &input).await;

    // Step 1: Run all factors on this input
    let new_signals = {
        let mut pipeline = state.pipeline.lock().await;
        pipeline.process(&input, &state.blackboard)
    };

    if new_signals.is_empty() {
        return;
    }

    // Step 2: Store signals and record predictions
    for signal in &new_signals {
        store_signal(state, signal);
        record_predictions(state, signal).await;
    }

    // Step 3: Collect all active signals for this token and compose
    let all_signals = state.active_signals_for_token(&token_mint);

    let factor_accuracy: std::collections::HashMap<String, f64> = state
        .attribution()
        .all_scorecards()
        .into_iter()
        .filter(|c| c.predictions_made >= 5)
        .map(|c| (c.factor_name.clone(), c.directional_accuracy()))
        .collect();

    let (composed, observer_signals) = {
        let composer = state.composer.read().await;
        composer.compose_with_accuracy(&token_mint, &all_signals, &factor_accuracy)
    };

    for obs in &observer_signals {
        state.log_event(
            event_store::EventType::Signal,
            serde_json::json!({
                "type": "observer",
                "factor": obs.factor_name,
                "token": obs.token_mint,
                "direction": obs.direction,
                "confidence": obs.confidence,
            }),
        );
    }

    // Step 4: Build decision trace
    let mut trace = DecisionTrace::new(&token_mint);
    trace.record_factor_signals(&all_signals);

    let composed = match composed {
        Some(c) => c,
        None => {
            state.trace_store().push(trace);
            return;
        }
    };

    trace.record_composition(&composed);

    if composed.vetoed_by.is_some() {
        state.log_event(
            event_store::EventType::CompositionDecision,
            serde_json::json!({
                "token": token_mint,
                "direction": composed.direction,
                "vetoed_by": composed.vetoed_by,
            }),
        );
        state.trace_store().push(trace);
        return;
    }

    if composed.confidence < 0.3 {
        state.trace_store().push(trace);
        return;
    }

    // Step 5: Check factor circuit breakers
    for factor_name in &composed.contributing_factors {
        if state.circuit_breaker.is_tripped(factor_name) {
            warn!(factor = %factor_name, "circuit breaker tripped, skipping signal");
            trace.record_risk_rejection(
                &format!("circuit breaker tripped for factor '{}'", factor_name),
                vec![],
            );
            state.trace_store().push(trace);
            return;
        }
    }

    // Step 6: Universe diversification check
    {
        let probation_positions = state
            .positions
            .iter()
            .filter(|p| {
                p.status == shared::types::PositionStatus::Open
                    && state
                        .profiles()
                        .get(&p.token_mint)
                        .map(|prof| prof.tier == shared::types::TokenTier::Probation)
                        .unwrap_or(false)
            })
            .count();
        let total_open_sol: f64 = state
            .positions
            .iter()
            .filter(|p| p.status == shared::types::PositionStatus::Open)
            .map(|p| p.amount_sol)
            .sum();
        let low_tier_sol: f64 = state
            .positions
            .iter()
            .filter(|p| {
                p.status == shared::types::PositionStatus::Open
                    && state
                        .profiles()
                        .get(&p.token_mint)
                        .map(|prof| prof.tier != shared::types::TokenTier::Core)
                        .unwrap_or(true)
            })
            .map(|p| p.amount_sol)
            .sum();
        let low_tier_exposure_pct = if total_open_sol > 0.0 {
            low_tier_sol / total_open_sol
        } else {
            0.0
        };
        if let Err(reason) =
            state
                .universe()
                .check_diversification(&token_mint, probation_positions, low_tier_exposure_pct)
        {
            warn!(token = %token_mint, reason = %reason, "universe diversification check failed");
            trace.record_risk_rejection(&format!("universe: {}", reason), vec![]);
            state.trace_store().push(trace);
            return;
        }
    }

    // Step 7: Convert ComposedSignal -> TradingSignal for risk evaluation
    let trading_signal = composed_to_trading_signal(&composed, state).await;

    // Step 8: Risk evaluation + execution dispatch
    let ctx = state.market_context.read().await.clone();
    let verdict = state.risk_manager.evaluate(trading_signal, &ctx).await;

    dispatch_verdict(state, verdict, &composed, &token_mint, trace).await;
}
