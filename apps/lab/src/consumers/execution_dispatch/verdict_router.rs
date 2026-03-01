use crate::sse::{SSEEvent, TraceEvent};
use crate::AppState;
use decision_trace::DecisionTrace;
use factor_core::ComposedSignal;
use risk::RiskVerdict;
use tracing::{debug, info};

use super::position_recorder::{open_position, ExecutionData};

/// Dispatch a risk verdict: auto-execute, queue for approval, or reject.
pub(crate) async fn dispatch_verdict(
    state: &AppState,
    verdict: RiskVerdict,
    composed: &ComposedSignal,
    token_mint: &str,
    mut trace: DecisionTrace,
) {
    match verdict {
        RiskVerdict::AutoExecute(signal) => {
            info!(
                token = %signal.token_mint,
                action = ?signal.action,
                amount = signal.amount_sol,
                "auto-executing signal"
            );
            trace.record_risk_approval(signal.amount_sol, vec![]);

            // TODO(#302): Publish to StreamNames::APPROVED_SIGNALS here.
            // AppState does not hold a Redis publish connection. To wire this:
            //   1. Add a redis::aio::MultiplexedConnection (or shared::redis_streams::RedisStreamClient)
            //      field to AppState, initialised in main.rs alongside consumer setup.
            //   2. Publish the TradingSignal: redis_client.publish(StreamNames::APPROVED_SIGNALS, &signal).await;
            // This enables Engine / future executors to consume approved signals via Redis Streams.

            let current_price = state
                .blackboard
                .get::<f64>(&format!("price:{}", signal.token_mint))
                .unwrap_or(signal.price_at_signal);

            // Use modular ExecutionPipeline when available, fall back to legacy paper executor
            if let Some(exec_pipeline) = &state.execution_pipeline {
                let market_ctx = state.market_context.read().await;
                let exec_ctx = execution::ExecutionContext {
                    market_regime: format!("{:?}", market_ctx.regime),
                    volatility: market_ctx.volatility,
                    portfolio_heat: market_ctx.portfolio_heat,
                    open_positions: state.risk_positions.open_count().await,
                    max_open_positions: 10,
                    cost_model: exec_pipeline.get_config().await.into_cost_model(),
                };
                drop(market_ctx);

                match exec_pipeline
                    .execute(&signal, &exec_ctx, &composed.contributing_factors)
                    .await
                {
                    Ok(result) => {
                        trace.record_execution(
                            true,
                            result.execution.tx_signature.clone(),
                            result.report.slippage_bps as u32,
                            result.report.latency_ms,
                        );
                        let exec_data = ExecutionData {
                            intended_price: result.report.intended_price,
                            fill_price: result.execution.fill_price.unwrap_or(current_price),
                            slippage_bps: result.report.slippage_bps,
                            cost_bps: result.report.total_cost_bps,
                            latency_ms: result.report.latency_ms,
                            tx_signature: result.execution.tx_signature.clone(),
                            backend: result.order.execution_backend.clone(),
                            sized_amount_sol: result.order.sized_amount_sol(),
                        };
                        open_position(
                            state,
                            &signal,
                            current_price,
                            Some(composed.contributing_factors.clone()),
                            Some(exec_data),
                        )
                        .await;

                        state.log_event(
                            event_store::EventType::TradeExecution,
                            serde_json::json!({
                                "order_id": result.order.order_id,
                                "token": signal.token_mint,
                                "direction": composed.direction,
                                "amount_sol": result.order.sized_amount_sol(),
                                "fill_price": result.execution.fill_price,
                                "slippage_bps": result.report.slippage_bps,
                                "fill_quality": result.report.fill_quality,
                                "latency_ms": result.report.latency_ms,
                                "backend": result.order.execution_backend,
                                "tx_signature": result.execution.tx_signature,
                            }),
                        );
                    }
                    Err(rejection) => {
                        debug!(reason = %rejection, "execution pipeline rejected trade");
                        trace.record_execution(false, None::<String>, 0, 0);

                        state.log_event(
                            event_store::EventType::RiskDecision,
                            serde_json::json!({
                                "token": signal.token_mint,
                                "rejected": true,
                                "reason": format!("execution: {}", rejection),
                            }),
                        );
                    }
                }
            } else {
                // Legacy paper executor path
                let paper_trade = state.paper_executor.execute(
                    &signal.token_mint,
                    composed.direction,
                    signal.amount_sol,
                    current_price,
                );
                trace.record_execution(
                    true,
                    Some(paper_trade.trade_id.clone()),
                    paper_trade.simulated_slippage_bps,
                    100,
                );

                open_position(
                    state,
                    &signal,
                    current_price,
                    Some(composed.contributing_factors.clone()),
                    None,
                )
                .await;

                state.log_event(
                    event_store::EventType::TradeExecution,
                    serde_json::to_value(&paper_trade).unwrap_or_default(),
                );
            }
        }
        RiskVerdict::QueueForApproval(checked) => {
            info!(
                token = %checked.signal.token_mint,
                action = ?checked.signal.action,
                "signal queued for approval"
            );
            trace.record_risk_approval(checked.adjusted_amount, vec![]);

            // Store in pending signals for manual approval via API
            state
                .pending_signals
                .insert(checked.signal.signal_id.clone(), composed.clone());

            state.log_event(
                event_store::EventType::Signal,
                serde_json::json!({
                    "type": "pending_approval",
                    "signal_id": checked.signal.signal_id,
                    "token": checked.signal.token_mint,
                    "direction": composed.direction,
                    "confidence": composed.confidence,
                }),
            );
        }
        RiskVerdict::Rejected(reason) => {
            debug!(token = %token_mint, reason = %reason, "signal rejected by risk manager");
            trace.record_risk_rejection(&reason, vec![]);

            state.log_event(
                event_store::EventType::RiskDecision,
                serde_json::json!({
                    "token": token_mint,
                    "rejected": true,
                    "reason": reason,
                }),
            );
        }
    }

    // Persist trace
    state.log_event(event_store::EventType::CompositionDecision, trace.to_json());
    // Broadcast SSE event for real-time frontend updates
    state.sse_bus().publish(SSEEvent::Trace(TraceEvent {
        trace_id: trace.trace_id.clone(),
        token_mint: trace.token_mint.clone(),
        final_action: serde_json::to_value(trace.final_action)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| format!("{:?}", trace.final_action)),
        factor_count: trace.factor_signals.len(),
        timestamp: trace.timestamp,
    }));

    state.trace_store().push(trace);
}
