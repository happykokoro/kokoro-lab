use crate::AppState;
use factor_core::{AlphaSignal, Direction};
use prediction::{PredictionRecord, SignalTier};

/// Record predictions from a signal: handles both multi-horizon and legacy
/// single-horizon paths with shared context extraction.
pub(crate) async fn record_predictions(state: &AppState, signal: &AlphaSignal) {
    // Use virtual_timestamp from metadata (replay) or signal.timestamp (live)
    let prediction_ts = signal
        .metadata
        .get("virtual_timestamp")
        .and_then(|v| v.as_i64())
        .unwrap_or(signal.timestamp);

    // Extract signal quality context from metadata
    let innovation_spike = signal
        .metadata
        .get("hinf_internals")
        .and_then(|v| v.get("gated").or(v.get("inflated")))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let innovation_amplitude = signal
        .metadata
        .get("hinf_internals")
        .and_then(|v| v.get("innovation"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .abs();
    let flow_intensity = signal
        .metadata
        .get("order_flow")
        .and_then(|v| v.get("intensity"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let flow_event_count = signal
        .metadata
        .get("order_flow")
        .and_then(|v| v.get("event_count"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let whale_active = signal
        .metadata
        .get("whale_signals")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    let cluster_active = signal
        .metadata
        .get("active_clusters")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    let sig_confidence = signal.confidence;
    let signal_tier = SignalTier::classify(innovation_spike, flow_event_count);

    // Collect prediction sources: multi-horizon or legacy single
    let entry_price = state
        .blackboard
        .get::<f64>(&format!("price:{}", signal.token_mint))
        .unwrap_or(0.0);
    if entry_price <= 0.0 {
        return;
    }

    let mut predictions: Vec<(f64, u64, (f64, f64))> = Vec::new();

    if !signal.predictions.is_empty() {
        for hp in &signal.predictions {
            predictions.push((hp.predicted_price, hp.horizon_secs, hp.prediction_bounds));
        }
    } else if let (Some(pred_price), Some(horizon), Some(bounds)) = (
        signal.predicted_price,
        signal.prediction_horizon_secs,
        signal.prediction_bounds,
    ) {
        predictions.push((pred_price, horizon, bounds));
    }

    if predictions.is_empty() {
        return;
    }

    let mut store = state.prediction_store().lock().await;
    for (predicted_price, horizon_secs, prediction_bounds) in predictions {
        let pred_direction = if predicted_price > entry_price {
            Direction::Buy
        } else if predicted_price < entry_price {
            Direction::Sell
        } else {
            Direction::Hold
        };
        let regime_label = signal
            .metadata
            .get("regime")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        store.record(PredictionRecord {
            id: uuid::Uuid::new_v4().to_string(),
            factor_name: signal.factor_name.clone(),
            token_mint: signal.token_mint.clone(),
            direction: pred_direction,
            predicted_price,
            prediction_bounds,
            entry_price,
            created_at: prediction_ts,
            validate_at: prediction_ts + horizon_secs as i64,
            event_count: 0,
            horizon_secs: Some(horizon_secs),
            regime_label,
            confidence: sig_confidence,
            innovation_spike,
            innovation_amplitude,
            flow_intensity,
            flow_event_count,
            whale_active,
            cluster_active,
            signal_tier,
        });
    }
}
