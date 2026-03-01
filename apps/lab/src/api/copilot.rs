use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use copilot::{
    context::{CopilotContext, FactorSummary, RiskState, SignalCounts, TradeStats},
    strategy_generator::StrategySpec,
    trace_analyzer::{FactorSignalData, TraceData},
    types::{CopilotMessage, CopilotRole},
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct ChatRequest {
    message: String,
}

#[derive(Deserialize)]
pub struct GenerateStrategyRequest {
    #[serde(flatten)]
    spec: StrategySpec,
}

fn not_configured_response() -> impl IntoResponse {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(serde_json::json!({
            "error": "copilot_not_configured",
            "message": "Set COPILOT_API_KEY to enable AI copilot"
        })),
    )
}

/// Build a CopilotContext from the current lab state.
async fn build_context(state: &AppState) -> CopilotContext {
    let strategy = state.strategy.read().await;
    let factor_summary: Vec<FactorSummary> = strategy
        .factors
        .iter()
        .map(|f| {
            let scorecard = state.attribution().scorecard(&f.name);
            FactorSummary {
                name: f.name.clone(),
                role: format!("{:?}", f.role).to_lowercase(),
                enabled: f.enabled,
                win_rate: scorecard.as_ref().map(|s| s.win_rate()).unwrap_or(0.0),
                signal_count: scorecard
                    .as_ref()
                    .map(|s| s.total_signals as u32)
                    .unwrap_or(0),
                avg_confidence: scorecard.as_ref().map(|s| s.avg_confidence).unwrap_or(0.5),
                pnl_contribution: scorecard.as_ref().map(|s| s.total_pnl_sol).unwrap_or(0.0),
            }
        })
        .collect();

    let market_ctx = state.market_context.read().await;
    let risk_state = RiskState {
        portfolio_heat: market_ctx.portfolio_heat,
        current_drawdown: market_ctx.portfolio_drawdown,
        open_positions: state.positions.len() as u32,
        circuit_breaker_active: false,
        regime: format!("{:?}", market_ctx.regime),
    };

    let strategy_name = strategy.metadata.name.clone();
    drop(strategy);

    let mut buy = 0u32;
    let mut sell = 0u32;
    let mut hold = 0u32;
    for entry in state.signals.iter() {
        match entry.value().direction {
            factor_core::Direction::Buy => buy += 1,
            factor_core::Direction::Sell => sell += 1,
            factor_core::Direction::Hold => hold += 1,
        }
    }

    CopilotContext {
        factor_summary,
        trade_stats: TradeStats::default(),
        risk_state,
        market_regime: format!("{:?}", market_ctx.regime),
        strategy_name,
        signal_counts: SignalCounts {
            buy,
            sell,
            hold,
            vetoed: 0,
            risk_rejected: 0,
        },
    }
}

/// Convert a decision trace from the trace store into the copilot's TraceData.
fn trace_to_copilot(trace: &decision_trace::DecisionTrace) -> TraceData {
    TraceData {
        trace_id: trace.trace_id.clone(),
        token_mint: trace.token_mint.clone(),
        timestamp: trace.timestamp,
        factor_signals: trace
            .factor_signals
            .iter()
            .map(|s| FactorSignalData {
                factor_name: s.factor_name.clone(),
                direction: format!("{:?}", s.direction),
                confidence: s.confidence,
                expired: s.expired,
            })
            .collect(),
        composed_direction: trace
            .composition_result
            .as_ref()
            .map(|c| format!("{:?}", c.direction)),
        composed_confidence: trace.composition_result.as_ref().map(|c| c.confidence),
        contributing_factors: trace
            .composition_result
            .as_ref()
            .map(|c| c.contributing_factors.clone())
            .unwrap_or_default(),
        vetoed_by: trace
            .composition_result
            .as_ref()
            .and_then(|c| c.vetoed_by.clone()),
        risk_approved: trace.risk_result.as_ref().map(|r| r.approved),
        risk_reject_reason: trace
            .risk_result
            .as_ref()
            .and_then(|r| r.reject_reason.clone()),
        final_action: format!("{:?}", trace.final_action),
        execution_success: trace.execution_result.as_ref().map(|e| e.success),
    }
}

// POST /api/copilot/chat
pub(crate) async fn chat(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatRequest>,
) -> impl IntoResponse {
    if state.copilot().api_key.is_none() {
        return not_configured_response().into_response();
    }

    let now = chrono::Utc::now().timestamp();

    // Record user message
    let user_msg = CopilotMessage {
        role: CopilotRole::User,
        content: req.message.clone(),
        timestamp: now,
        attachments: vec![],
    };

    // Build context and produce analysis-based response
    let ctx = build_context(&state).await;
    let factor_analysis = state.copilot().factor_advisor.analyze(&ctx);
    let risk_analysis = state
        .copilot()
        .risk_explainer
        .explain_state(&ctx.risk_state);

    let response_content = format!(
        "Based on current state:\n\n**Factors**: {}\n\n**Risk**: {}\n\n{}\n\n{}",
        factor_analysis.summary,
        risk_analysis.summary,
        if !factor_analysis.recommendations.is_empty() {
            format!(
                "**Factor Recommendations**:\n{}",
                factor_analysis
                    .recommendations
                    .iter()
                    .map(|r| format!("- {} ({})", r.action, r.reason))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        } else {
            String::new()
        },
        if !risk_analysis.recommendations.is_empty() {
            format!(
                "**Risk Recommendations**:\n{}",
                risk_analysis
                    .recommendations
                    .iter()
                    .map(|r| format!("- {} ({})", r.action, r.reason))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        } else {
            String::new()
        },
    );

    let assistant_msg = CopilotMessage {
        role: CopilotRole::Assistant,
        content: response_content.clone(),
        timestamp: now,
        attachments: vec![],
    };

    // Store in history
    {
        let mut history = state.copilot().history.lock().await;
        history.push(user_msg);
        history.push(assistant_msg);
    }

    Json(serde_json::json!({
        "role": "assistant",
        "content": response_content,
        "timestamp": now,
        "context": {
            "factor_analysis": factor_analysis,
            "risk_analysis": risk_analysis,
        }
    }))
    .into_response()
}

// GET /api/copilot/history
pub(crate) async fn get_history(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let history = state.copilot().history.lock().await;
    let messages: Vec<_> = history.iter().cloned().collect();
    let count = messages.len();
    Json(serde_json::json!({
        "messages": messages,
        "count": count,
    }))
}

// DELETE /api/copilot/history
pub(crate) async fn clear_history(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut history = state.copilot().history.lock().await;
    let cleared = history.len();
    history.clear();
    Json(serde_json::json!({
        "cleared": cleared,
        "status": "ok",
    }))
}

// POST /api/copilot/analyze-trace/:id
pub(crate) async fn analyze_trace(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let trace = state.trace_store().find(&id);
    match trace {
        Some(t) => {
            let copilot_trace = trace_to_copilot(&t);
            let result = state.copilot().trace_analyzer.analyze_trace(&copilot_trace);
            Json(serde_json::json!({
                "trace_id": id,
                "analysis": result,
            }))
            .into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "error": "trace_not_found",
                "message": format!("No trace found with id '{}'", id),
            })),
        )
            .into_response(),
    }
}

// POST /api/copilot/suggest-factors
pub(crate) async fn suggest_factors(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let ctx = build_context(&state).await;
    let analysis = state.copilot().factor_advisor.analyze(&ctx);
    let regime_suggestions = state
        .copilot()
        .factor_advisor
        .suggest_for_regime(&ctx.market_regime);

    Json(serde_json::json!({
        "analysis": analysis,
        "regime": ctx.market_regime,
        "regime_suggestions": regime_suggestions,
    }))
}

// POST /api/copilot/generate-strategy
pub(crate) async fn generate_strategy(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GenerateStrategyRequest>,
) -> impl IntoResponse {
    let validation = state.copilot().strategy_generator.validate_spec(&req.spec);
    let toml_result = state.copilot().strategy_generator.generate(&req.spec);

    match toml_result {
        Ok(toml_str) => Json(serde_json::json!({
            "strategy_toml": toml_str,
            "validation": validation,
            "status": "ok",
        }))
        .into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "invalid_spec",
                "message": err,
                "validation": validation,
            })),
        )
            .into_response(),
    }
}
