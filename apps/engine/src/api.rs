use std::sync::Arc;

use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};
use serde::Serialize;

use crate::bot::BotManager;
use crate::state::EngineState;

/// Combined state passed to engine API handlers.
#[derive(Clone)]
pub struct EngineApiState {
    pub engine: Arc<EngineState>,
    pub bots: Arc<BotManager>,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct PositionsResponse {
    positions: Vec<shared::types::Position>,
    count: usize,
}

#[derive(Serialize)]
struct PositionsSummaryResponse {
    open_positions: usize,
    closed_positions: usize,
    total_positions: usize,
    total_pnl_sol: f64,
    total_deployed_sol: f64,
}

#[derive(Serialize)]
struct SignalEntry {
    factor_name: String,
    token_mint: String,
    direction: String,
    confidence: f64,
}

#[derive(Serialize)]
struct SignalsResponse {
    signals: Vec<SignalEntry>,
    count: usize,
}

#[derive(Serialize)]
struct BotSummary {
    bot_id: String,
    bot_name: String,
    state: String,
    started_at_ms: i64,
    uptime_secs: u64,
    open_positions: u32,
    total_pnl: f64,
    trades_executed: u32,
    artifact_version: String,
}

#[derive(Serialize)]
struct BotsResponse {
    bots: Vec<BotSummary>,
    count: usize,
    active_count: u32,
}

#[derive(Serialize)]
struct TradeEntry {
    token_mint: String,
    direction: String,
    amount_sol: f64,
    pnl_sol: f64,
    status: String,
    closed_at: Option<i64>,
}

#[derive(Serialize)]
struct TradesResponse {
    trades: Vec<TradeEntry>,
    count: usize,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn bot_proto_to_summary(b: &kokoro_proto::engine::BotStatusResponse) -> BotSummary {
    use kokoro_proto::engine::BotState;
    let state_str = match BotState::try_from(b.state).unwrap_or(BotState::Error) {
        BotState::Starting => "starting",
        BotState::Running => "running",
        BotState::Paused => "paused",
        BotState::Stopping => "stopping",
        BotState::Stopped => "stopped",
        BotState::Error | BotState::Unspecified => "error",
    };
    BotSummary {
        bot_id: b.bot_id.clone(),
        bot_name: b.bot_name.clone(),
        state: state_str.to_string(),
        started_at_ms: b.started_at_ms,
        uptime_secs: b.uptime_secs,
        open_positions: b.open_positions,
        total_pnl: b.total_pnl,
        trades_executed: b.trades_executed,
        artifact_version: b.artifact_version.clone(),
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/positions — aggregate positions from the default engine state.
pub async fn get_positions(State(state): State<EngineApiState>) -> impl IntoResponse {
    let positions: Vec<_> = state
        .engine
        .positions
        .iter()
        .map(|e| e.value().clone())
        .collect();
    let count = positions.len();
    Json(PositionsResponse { positions, count })
}

/// GET /api/positions/summary
pub async fn get_positions_summary(State(state): State<EngineApiState>) -> impl IntoResponse {
    let positions: Vec<_> = state
        .engine
        .positions
        .iter()
        .map(|e| e.value().clone())
        .collect();
    let total_positions = positions.len();
    let open_positions = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .count();
    let closed_positions = total_positions - open_positions;
    let total_pnl_sol: f64 = positions.iter().map(|p| p.pnl_sol).sum();
    let total_deployed_sol: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.amount_sol)
        .sum();

    Json(PositionsSummaryResponse {
        open_positions,
        closed_positions,
        total_positions,
        total_pnl_sol,
        total_deployed_sol,
    })
}

/// GET /api/signals — active signals from engine state.
pub async fn get_signals(State(state): State<EngineApiState>) -> impl IntoResponse {
    let signals: Vec<SignalEntry> = state
        .engine
        .active_signals
        .iter()
        .map(|e| {
            let s = e.value();
            SignalEntry {
                factor_name: s.factor_name.clone(),
                token_mint: s.token_mint.clone(),
                direction: format!("{:?}", s.direction),
                confidence: s.confidence,
            }
        })
        .collect();
    let count = signals.len();
    Json(SignalsResponse { signals, count })
}

/// GET /api/bots — list all bots with status/uptime/PnL.
pub async fn get_bots(State(state): State<EngineApiState>) -> impl IntoResponse {
    let proto_list = state.bots.list();
    let active_count = state.bots.active_count();
    let bots: Vec<BotSummary> = proto_list.iter().map(bot_proto_to_summary).collect();
    let count = bots.len();
    Json(BotsResponse {
        bots,
        count,
        active_count,
    })
}

/// GET /api/bots/:id — single bot detail.
pub async fn get_bot(
    State(state): State<EngineApiState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.bots.status(&id) {
        Some(b) => Json(serde_json::json!(bot_proto_to_summary(&b))).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "bot not found", "id": id})),
        )
            .into_response(),
    }
}

/// GET /api/trades — recent closed positions treated as trades.
pub async fn get_trades(State(state): State<EngineApiState>) -> impl IntoResponse {
    let trades: Vec<TradeEntry> = state
        .engine
        .positions
        .iter()
        .filter(|e| e.value().status != shared::types::PositionStatus::Open)
        .map(|e| {
            let p = e.value();
            TradeEntry {
                token_mint: p.token_mint.clone(),
                direction: p.direction.clone().unwrap_or_else(|| "unknown".to_string()),
                amount_sol: p.amount_sol,
                pnl_sol: p.pnl_sol,
                status: p.status.to_string(),
                closed_at: p.closed_at,
            }
        })
        .collect();
    let count = trades.len();
    Json(TradesResponse { trades, count })
}

// ---------------------------------------------------------------------------
// Attribution / prediction-accuracy / equity-curve response types
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct AttributionEntry {
    factor_name: String,
    total_signals: u64,
    signals_acted_on: u64,
    winning_trades: u64,
    losing_trades: u64,
    total_pnl_sol: f64,
    win_rate: f64,
    avg_confidence: f64,
}

#[derive(Serialize)]
struct AttributionResponse {
    factors: Vec<AttributionEntry>,
    count: usize,
}

#[derive(Serialize)]
struct PredictionAccuracyEntry {
    factor: String,
    predictions_made: u64,
    directional_accuracy: f64,
    mae: f64,
    rmse: f64,
    calibration: f64,
}

#[derive(Serialize)]
struct PredictionAccuracyResponse {
    results: Vec<PredictionAccuracyEntry>,
    count: usize,
}

#[derive(Serialize)]
struct EquityPoint {
    timestamp: i64,
    equity: f64,
}

#[derive(Serialize)]
struct EquityCurveResponse {
    points: Vec<EquityPoint>,
}

// ---------------------------------------------------------------------------
// Attribution handlers
// ---------------------------------------------------------------------------

/// GET /api/attribution — per-factor P&L attribution.
pub async fn get_attribution(State(state): State<EngineApiState>) -> impl IntoResponse {
    let scorecards = state.engine.attribution.all_scorecards();
    let factors: Vec<AttributionEntry> = scorecards
        .iter()
        .map(|s| AttributionEntry {
            factor_name: s.factor_name.clone(),
            total_signals: s.total_signals,
            signals_acted_on: s.signals_acted_on,
            winning_trades: s.winning_trades,
            losing_trades: s.losing_trades,
            total_pnl_sol: s.total_pnl_sol,
            win_rate: s.win_rate(),
            avg_confidence: s.avg_confidence,
        })
        .collect();
    let count = factors.len();
    Json(AttributionResponse { factors, count })
}

/// GET /api/prediction-accuracy — prediction accuracy per factor.
pub async fn get_prediction_accuracy(State(state): State<EngineApiState>) -> impl IntoResponse {
    let scorecards = state.engine.attribution.all_scorecards();
    let results: Vec<PredictionAccuracyEntry> = scorecards
        .iter()
        .filter(|s| s.predictions_made > 0)
        .map(|s| PredictionAccuracyEntry {
            factor: s.factor_name.clone(),
            predictions_made: s.predictions_made,
            directional_accuracy: s.directional_accuracy(),
            mae: s.mae(),
            rmse: s.rmse(),
            calibration: s.calibration(),
        })
        .collect();
    let count = results.len();
    Json(PredictionAccuracyResponse { results, count })
}

/// GET /api/equity-curve — cumulative equity curve data points.
pub async fn get_equity_curve(State(state): State<EngineApiState>) -> impl IntoResponse {
    let history = state.engine.equity_history.lock().await;
    let points: Vec<EquityPoint> = history
        .iter()
        .map(|p| EquityPoint {
            timestamp: p.timestamp,
            equity: p.equity,
        })
        .collect();
    Json(EquityCurveResponse { points })
}

/// Build and return the engine API sub-router.
pub fn router(state: EngineApiState) -> axum::Router {
    axum::Router::new()
        .route("/api/positions", axum::routing::get(get_positions))
        .route(
            "/api/positions/summary",
            axum::routing::get(get_positions_summary),
        )
        .route("/api/signals", axum::routing::get(get_signals))
        .route("/api/bots", axum::routing::get(get_bots))
        .route("/api/bots/{id}", axum::routing::get(get_bot))
        .route("/api/trades", axum::routing::get(get_trades))
        .route("/api/attribution", axum::routing::get(get_attribution))
        .route(
            "/api/prediction-accuracy",
            axum::routing::get(get_prediction_accuracy),
        )
        .route("/api/equity-curve", axum::routing::get(get_equity_curve))
        .with_state(state)
}
