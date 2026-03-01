use super::types::{PredictionOutcome, ProfitableSegment, PREDICTION_EXPIRY_SECS};
use crate::AppState;
use prediction::{EventDensity, PredictionStore, SignalTier};
use std::collections::HashMap;
use tracing::debug;

/// Look up the price at the first observation at or after a given timestamp.
/// This ensures that for sub-tick horizons (e.g. 30s with 66s ticks), the
/// evaluation uses the next available price, not the same entry-price tick.
pub(super) fn lookup_price_at(
    history: &HashMap<String, Vec<(i64, f64)>>,
    token: &str,
    ts: i64,
) -> Option<f64> {
    let prices = history.get(token)?;
    // Find first tick with timestamp >= ts
    let idx = prices.partition_point(|&(t, _)| t < ts);
    if idx < prices.len() {
        Some(prices[idx].1)
    } else if !prices.is_empty() {
        // If no tick at or after ts, use the last available price
        Some(prices.last().unwrap().1)
    } else {
        None
    }
}

pub(super) async fn validate_due_predictions(
    state: &AppState,
    now: i64,
    price_history: &HashMap<String, Vec<(i64, f64)>>,
    outcomes: &mut Vec<PredictionOutcome>,
) {
    let due = {
        let store = state.prediction_store().lock().await;
        store.due_for_validation(now)
    };

    if due.is_empty() {
        return;
    }

    let mut validated_ids = Vec::new();
    // Batch expert updates: group predictions by token -> (actual_price, Vec<(factor, predicted)>)
    let mut expert_batches: HashMap<String, (f64, Vec<(String, f64)>)> = HashMap::new();

    for pred in &due {
        // Use price history for accurate lookup at validate_at, fall back to blackboard
        let actual = lookup_price_at(price_history, &pred.token_mint, pred.validate_at)
            .or_else(|| {
                state
                    .blackboard
                    .get::<f64>(&format!("price:{}", pred.token_mint))
            })
            .unwrap_or(0.0);

        if actual <= 0.0 {
            // Expire predictions without price data after expiry window
            if pred.validate_at + PREDICTION_EXPIRY_SECS < now {
                validated_ids.push(pred.id.clone());
            }
            continue;
        }

        let result = PredictionStore::validate(pred, actual, 0.01);

        // Compute horizon and density labels for segmented attribution
        let horizon_secs = (pred.validate_at - pred.created_at).max(0);
        let horizon_label = match horizon_secs {
            0..=600 => "300s",
            601..=2400 => "1800s",
            _ => "3600s",
        };
        let density_label = EventDensity::from_count(pred.event_count).label();

        // Update global conformal wrapper
        state
            .conformal()
            .lock()
            .await
            .record_error(pred.predicted_price, actual);

        // Route error to per-horizon conformal wrappers inside the factor pipeline
        state.pipeline.lock().await.record_prediction_error(
            &pred.token_mint,
            horizon_secs as u64,
            pred.predicted_price,
            actual,
        );

        // Collect for batched expert update
        expert_batches
            .entry(pred.token_mint.clone())
            .or_insert((actual, Vec::new()))
            .1
            .push((pred.factor_name.clone(), pred.predicted_price));

        // Feed to attribution tracker with segmented labels
        state
            .attribution()
            .record_prediction_result(&attribution::PredictionAttribution {
                factor_name: pred.factor_name.clone(),
                direction_correct: result.direction_correct,
                within_bounds: result.within_bounds,
                price_error: result.price_error,
                event_density: Some(density_label.to_string()),
                horizon_label: Some(horizon_label.to_string()),
                regime_label: pred.regime_label.clone(),
                signal_tier: Some(pred.signal_tier),
                signed_pnl_bps: result.signed_pnl_bps,
                pnl_after_costs_bps: result.pnl_after_costs_bps,
            });

        // Collect outcome for segment and signal quality analysis
        outcomes.push(PredictionOutcome {
            created_at: pred.created_at,
            horizon_label: horizon_label.to_string(),
            direction_correct: result.direction_correct,
            price_at_prediction: pred.entry_price,
            predicted_price: pred.predicted_price,
            actual_price: actual,
            signed_pnl_bps: result.signed_pnl_bps,
            pnl_after_costs_bps: result.pnl_after_costs_bps,
            signal_tier: pred.signal_tier,
        });

        debug!(
            factor = %pred.factor_name,
            predicted = pred.predicted_price,
            actual = actual,
            correct = result.direction_correct,
            horizon = horizon_label,
            density = density_label,
            "replay: prediction validated"
        );

        validated_ids.push(pred.id.clone());
    }

    // Batched expert weight update: one call per token
    if !expert_batches.is_empty() {
        let mut experts = state.experts().lock().await;
        for (actual, preds) in expert_batches.values() {
            experts.update_weights(preds, *actual);
        }
        // Log expert weight changes
        let weight_snapshot: Vec<_> = experts
            .expert_names()
            .iter()
            .zip(experts.weights().iter())
            .map(|(name, &w)| serde_json::json!({"expert": name, "weight": w}))
            .collect();
        if let Some(es) = state.event_store() {
            es.append(
                event_store::EventType::ParameterChange,
                serde_json::json!({"parameter_type": "expert_weights", "weights": weight_snapshot}),
            )
            .ok();
        }
    }

    if !validated_ids.is_empty() {
        state
            .prediction_store()
            .lock()
            .await
            .remove_validated(&validated_ids);
    }
}

/// Compute signal quality stats from prediction outcomes for JSON and text output.
#[allow(clippy::type_complexity)]
pub(super) fn compute_signal_quality(outcomes: &[PredictionOutcome]) -> serde_json::Value {
    let mut tier_stats: HashMap<&str, (u64, u64, f64, f64, f64, f64, f64)> = HashMap::new(); // (total, wins, pnl_sum, pnl_after_costs_sum, abs_pnl_sum, sum_sq, max_win)
    let mut tier_horizon_stats: HashMap<String, (u64, u64, f64, f64, f64, f64, f64)> =
        HashMap::new();

    for o in outcomes {
        let key = o.signal_tier.key();
        let e = tier_stats.entry(key).or_default();
        e.0 += 1;
        if o.pnl_after_costs_bps > 0.0 {
            e.1 += 1;
        }
        e.2 += o.signed_pnl_bps;
        e.3 += o.pnl_after_costs_bps;
        e.4 += o.signed_pnl_bps.abs();
        e.5 += o.signed_pnl_bps * o.signed_pnl_bps;
        if o.signed_pnl_bps > e.6 {
            e.6 = o.signed_pnl_bps;
        }

        let th_key = format!("{}_{}", key, o.horizon_label);
        let th = tier_horizon_stats.entry(th_key).or_default();
        th.0 += 1;
        if o.pnl_after_costs_bps > 0.0 {
            th.1 += 1;
        }
        th.2 += o.signed_pnl_bps;
        th.3 += o.pnl_after_costs_bps;
        th.4 += o.signed_pnl_bps.abs();
        th.5 += o.signed_pnl_bps * o.signed_pnl_bps;
        if o.signed_pnl_bps > th.6 {
            th.6 = o.signed_pnl_bps;
        }
    }

    let make_bucket_json = |s: &(u64, u64, f64, f64, f64, f64, f64)| -> serde_json::Value {
        let total = s.0;
        let ev_bps = if total > 0 { s.3 / total as f64 } else { 0.0 };
        let win_rate = if total > 0 {
            s.1 as f64 / total as f64
        } else {
            0.0
        };
        let mean = if total > 0 { s.2 / total as f64 } else { 0.0 };
        let variance = if total >= 2 {
            s.5 / total as f64 - mean * mean
        } else {
            0.0
        };
        let sharpe = if variance > 0.0 {
            mean / variance.sqrt()
        } else {
            0.0
        };
        serde_json::json!({
            "total": total,
            "wins": s.1,
            "ev_bps": ev_bps,
            "win_rate": win_rate,
            "sharpe": sharpe,
            "max_win_bps": s.6,
            "total_pnl_bps": s.2,
            "total_pnl_after_costs_bps": s.3,
        })
    };

    let mut signal_quality = serde_json::Map::new();
    for tier in &SignalTier::ALL {
        let key = tier.key();
        if let Some(s) = tier_stats.get(key) {
            signal_quality.insert(key.to_string(), make_bucket_json(s));
        }
    }

    let tier_horizon: serde_json::Map<String, serde_json::Value> = tier_horizon_stats
        .iter()
        .map(|(k, s)| (k.clone(), make_bucket_json(s)))
        .collect();

    // Compute overall and best tier
    let overall_ev = if outcomes.is_empty() {
        0.0
    } else {
        outcomes.iter().map(|o| o.pnl_after_costs_bps).sum::<f64>() / outcomes.len() as f64
    };
    let best_tier = SignalTier::ALL
        .iter()
        .filter_map(|t| {
            tier_stats.get(t.key()).map(|s| {
                (
                    t,
                    if s.0 > 0 {
                        s.3 / s.0 as f64
                    } else {
                        f64::NEG_INFINITY
                    },
                )
            })
        })
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    serde_json::json!({
        "signal_quality": signal_quality,
        "signal_tier_horizon": tier_horizon,
        "primary_metric": "expected_value_bps",
        "overall_ev_bps": overall_ev,
        "best_tier_ev_bps": best_tier.map(|(_, ev)| ev).unwrap_or(0.0),
        "best_tier": best_tier.map(|(t, _)| t.key()).unwrap_or("Baseline"),
    })
}

pub(super) fn find_profitable_segments(
    outcomes: &[PredictionOutcome],
    window_size: usize,
    min_accuracy: f64,
) -> Vec<ProfitableSegment> {
    let horizons = ["300s", "1800s", "3600s"];
    let mut segments = Vec::new();

    for horizon in &horizons {
        // Filter and sort outcomes for this horizon
        let mut horizon_outcomes: Vec<&PredictionOutcome> = outcomes
            .iter()
            .filter(|o| o.horizon_label == *horizon)
            .collect();
        horizon_outcomes.sort_by_key(|o| o.created_at);

        if horizon_outcomes.len() < window_size {
            continue;
        }

        // Sliding window
        let mut in_segment = false;
        let mut seg_start = 0usize;

        for i in 0..=(horizon_outcomes.len() - window_size) {
            let window = &horizon_outcomes[i..i + window_size];
            let correct = window.iter().filter(|o| o.direction_correct).count();
            let accuracy = correct as f64 / window_size as f64;

            if accuracy >= min_accuracy && !in_segment {
                seg_start = i;
                in_segment = true;
            } else if accuracy < min_accuracy && in_segment {
                // End of segment -- compute stats
                let seg_end = i + window_size - 1;
                let seg_outcomes =
                    &horizon_outcomes[seg_start..=seg_end.min(horizon_outcomes.len() - 1)];
                if seg_outcomes.is_empty() {
                    in_segment = false;
                    continue;
                }
                let correct_count = seg_outcomes.iter().filter(|o| o.direction_correct).count();
                let prices: Vec<f64> = seg_outcomes.iter().map(|o| o.price_at_prediction).collect();
                let min_p = prices.iter().cloned().fold(f64::INFINITY, f64::min);
                let max_p = prices.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let avg_p = prices.iter().sum::<f64>() / prices.len() as f64;

                segments.push(ProfitableSegment {
                    start_ts: seg_outcomes.first().unwrap().created_at,
                    end_ts: seg_outcomes.last().unwrap().created_at,
                    horizon: horizon.to_string(),
                    num_predictions: seg_outcomes.len(),
                    direction_accuracy: correct_count as f64 / seg_outcomes.len() as f64,
                    avg_price: avg_p,
                    price_range_pct: if avg_p > 0.0 {
                        (max_p - min_p) / avg_p * 100.0
                    } else {
                        0.0
                    },
                });
                in_segment = false;
            }
        }

        // Close any open segment at end
        if in_segment {
            let seg_end = horizon_outcomes.len() - 1;
            let seg_outcomes = &horizon_outcomes[seg_start..=seg_end];
            if !seg_outcomes.is_empty() {
                let correct_count = seg_outcomes.iter().filter(|o| o.direction_correct).count();
                let prices: Vec<f64> =
                    seg_outcomes.iter().map(|o| o.price_at_prediction).collect();
                let min_p = prices.iter().cloned().fold(f64::INFINITY, f64::min);
                let max_p = prices.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let avg_p = prices.iter().sum::<f64>() / prices.len() as f64;

                segments.push(ProfitableSegment {
                    start_ts: seg_outcomes.first().unwrap().created_at,
                    end_ts: seg_outcomes.last().unwrap().created_at,
                    horizon: horizon.to_string(),
                    num_predictions: seg_outcomes.len(),
                    direction_accuracy: correct_count as f64 / seg_outcomes.len() as f64,
                    avg_price: avg_p,
                    price_range_pct: if avg_p > 0.0 {
                        (max_p - min_p) / avg_p * 100.0
                    } else {
                        0.0
                    },
                });
            }
        }
    }

    // Sort by accuracy descending
    segments.sort_by(|a, b| {
        b.direction_accuracy
            .partial_cmp(&a.direction_accuracy)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    segments
}
