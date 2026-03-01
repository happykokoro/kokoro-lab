use super::super::diagnostics::DistributionSummary;
use super::super::types::{PredictionOutcome, ProfitableSegment};
use super::super::validation::compute_signal_quality;
use crate::AppState;

pub async fn collect_results(
    state: &AppState,
    distributions: Option<&[DistributionSummary]>,
    segments: &[ProfitableSegment],
    outcomes: &[PredictionOutcome],
) -> serde_json::Value {
    let scorecards = state.attribution().all_scorecards();
    let positions: Vec<_> = state.positions.iter().map(|e| e.value().clone()).collect();

    let total_trades = positions.len();
    let open = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .count();
    let closed = total_trades - open;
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
    let total_pnl = realized_pnl + unrealized_pnl;
    let winners = positions
        .iter()
        .filter(|p| p.pnl_sol > 0.0 && p.status != shared::types::PositionStatus::Open)
        .count();
    let win_rate = if closed > 0 {
        winners as f64 / closed as f64
    } else {
        0.0
    };

    let expert_weights = {
        let experts = state.experts().lock().await;
        let weights = experts.weights();
        let names = experts.expert_names();
        names
            .iter()
            .zip(weights.iter())
            .map(|(name, &weight)| serde_json::json!({"expert": name, "weight": weight}))
            .collect::<Vec<_>>()
    };

    let parameter_changes = state
        .event_store()
        .as_ref()
        .map(|es| es.count_by_type(event_store::EventType::ParameterChange))
        .unwrap_or(0);

    let mut result = serde_json::json!({
        "summary": {
            "total_trades": total_trades,
            "open": open,
            "closed": closed,
            "winners": winners,
            "win_rate": win_rate,
            "realized_pnl": realized_pnl,
            "unrealized_pnl": unrealized_pnl,
            "total_pnl_sol": total_pnl,
        },
        "factors": scorecards.iter().map(|s| {
            let horizon_accuracy: serde_json::Map<String, serde_json::Value> = s.horizon_buckets.iter().map(|(k, b)| {
                (k.clone(), serde_json::json!({
                    "total": b.total,
                    "direction": b.direction_accuracy(),
                    "mae": b.mae(),
                    "calibration": b.calibration(),
                }))
            }).collect();

            let density_accuracy: serde_json::Map<String, serde_json::Value> = s.density_buckets.iter().map(|(k, b)| {
                (k.clone(), serde_json::json!({
                    "total": b.total,
                    "direction": b.direction_accuracy(),
                    "mae": b.mae(),
                }))
            }).collect();

            let regime_accuracy: serde_json::Map<String, serde_json::Value> = s.regime_buckets.iter().map(|(k, b)| {
                (k.clone(), serde_json::json!({
                    "total": b.total,
                    "direction": b.direction_accuracy(),
                    "mae": b.mae(),
                    "calibration": b.calibration(),
                }))
            }).collect();

            let horizon_regime_accuracy: serde_json::Map<String, serde_json::Value> = s.horizon_regime_buckets.iter().map(|(k, b)| {
                (k.clone(), serde_json::json!({
                    "total": b.total,
                    "direction": b.direction_accuracy(),
                    "mae": b.mae(),
                    "calibration": b.calibration(),
                }))
            }).collect();

            serde_json::json!({
                "name": s.factor_name,
                "signals": s.total_signals,
                "trades": s.winning_trades + s.losing_trades,
                "win_rate": s.win_rate(),
                "pnl_sol": s.total_pnl_sol,
                "predictions": s.predictions_made,
                "direction_accuracy": s.directional_accuracy(),
                "mae": s.mae(),
                "horizon_accuracy": horizon_accuracy,
                "density_accuracy": density_accuracy,
                "regime_accuracy": regime_accuracy,
                "horizon_regime_accuracy": horizon_regime_accuracy,
                "convergence_events": s.convergence_event_count,
                "signal_tier_buckets": s.signal_tier_buckets.iter().map(|(k, b)| {
                    (k.clone(), serde_json::json!({
                        "total": b.total,
                        "ev_bps": b.expected_value_bps(),
                        "win_rate": b.win_rate(),
                        "sharpe": b.sharpe(),
                        "max_win_bps": b.max_win_bps,
                        "max_loss_bps": b.max_loss_bps,
                    }))
                }).collect::<serde_json::Map<String, serde_json::Value>>(),
                "tier_horizon_buckets": s.tier_horizon_buckets.iter().map(|(k, b)| {
                    (k.clone(), serde_json::json!({
                        "total": b.total,
                        "ev_bps": b.expected_value_bps(),
                        "win_rate": b.win_rate(),
                        "sharpe": b.sharpe(),
                    }))
                }).collect::<serde_json::Map<String, serde_json::Value>>(),
            })
        }).collect::<Vec<_>>(),
        "expert_weights": expert_weights,
        "parameter_changes": parameter_changes,
        "positions": positions,
    });

    // Add distribution summaries if available
    if let Some(dists) = distributions {
        result["distributions"] = serde_json::to_value(dists).unwrap_or_default();
    }

    // Add profitable segments
    if !segments.is_empty() {
        result["profitable_segments"] = serde_json::to_value(segments).unwrap_or_default();
    }

    // Add signal quality analysis
    let sq = compute_signal_quality(outcomes);
    result["signal_quality"] = sq["signal_quality"].clone();
    result["signal_tier_horizon"] = sq["signal_tier_horizon"].clone();
    result["primary_metric"] = sq["primary_metric"].clone();
    result["overall_ev_bps"] = sq["overall_ev_bps"].clone();
    result["best_tier_ev_bps"] = sq["best_tier_ev_bps"].clone();
    result["best_tier"] = sq["best_tier"].clone();

    result
}
