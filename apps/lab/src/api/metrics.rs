use super::responses::MetricsResponse;
use crate::AppState;
use axum::{extract::State, http::header, response::IntoResponse, Json};
use shared::prometheus::PrometheusBuffer;
use std::sync::Arc;

pub(crate) async fn get_metrics(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(MetricsResponse {
        signals_count: state.signals.len(),
        pending_count: state.pending_signals.len(),
        positions_count: state.positions.len(),
        events_count: state
            .event_store()
            .as_ref()
            .map(|es| es.count())
            .unwrap_or(0),
        traces_count: state.trace_store().count(),
    })
}

pub(crate) async fn get_prometheus_metrics(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let mut buf = PrometheusBuffer::new();

    // ── Signals ──
    buf.counter(
        "app_signals_generated_total",
        "Total signals generated",
        state.signals.len() as u64,
    );
    buf.counter(
        "app_signals_approved_total",
        "Total signals approved (pending tracks pre-approval)",
        state
            .signals
            .len()
            .saturating_sub(state.pending_signals.len()) as u64,
    );
    buf.counter("app_signals_rejected_total", "Total signals rejected", 0);

    // ── Events ──
    buf.counter(
        "app_events_received_total",
        "Total events received",
        state
            .event_store()
            .as_ref()
            .map(|es| es.count())
            .unwrap_or(0),
    );

    // ── Positions ──
    let positions: Vec<_> = state.positions.iter().map(|e| e.value().clone()).collect();
    let open = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .count();
    let closed = positions.len() - open;
    let total_pnl: f64 = positions.iter().map(|p| p.pnl_sol).sum();
    let realized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let unrealized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let deployed_sol: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.amount_sol)
        .sum();
    let winning = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open && p.pnl_sol > 0.0)
        .count();
    let total_closed_for_wr = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open)
        .count();
    let win_rate = if total_closed_for_wr > 0 {
        winning as f64 / total_closed_for_wr as f64
    } else {
        0.0
    };

    buf.gauge_u64(
        "app_positions_open",
        "Currently open positions",
        open as u64,
    );
    buf.counter(
        "app_positions_closed_total",
        "Total closed positions",
        closed as u64,
    );
    buf.gauge_f64("app_total_pnl_sol", "Total PnL in SOL", total_pnl);
    buf.gauge_f64("app_realized_pnl_sol", "Realized PnL in SOL", realized_pnl);
    buf.gauge_f64(
        "app_unrealized_pnl_sol",
        "Unrealized PnL in SOL",
        unrealized_pnl,
    );
    buf.gauge_f64("app_win_rate", "Win rate across closed positions", win_rate);
    buf.gauge_f64(
        "app_deployed_sol",
        "Total SOL deployed in open positions",
        deployed_sol,
    );

    // ── Placeholder counters (tracked elsewhere / future) ──
    buf.counter("app_swaps_detected_total", "Total swaps detected", 0);
    buf.counter("app_parse_errors_total", "Total parse errors", 0);
    buf.counter(
        "app_trades_executed_total",
        "Total trades executed",
        closed as u64,
    );

    // ── Factor scorecards ──
    for card in state.attribution().all_scorecards() {
        let label = format!("factor=\"{}\"", card.factor_name);
        buf.gauge_f64_labeled(
            "app_factor_win_rate",
            "Win rate per factor",
            &label,
            card.win_rate(),
        );
        buf.gauge_f64_labeled(
            "app_factor_pnl_sol",
            "PnL per factor in SOL",
            &label,
            card.total_pnl_sol,
        );
        buf.counter_labeled(
            "app_factor_signals_total",
            "Total signals per factor",
            &label,
            card.total_signals,
        );
        buf.counter_labeled(
            "app_factor_trades_total",
            "Total trades per factor",
            &label,
            card.winning_trades + card.losing_trades,
        );
    }

    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        buf.finish(),
    )
}
