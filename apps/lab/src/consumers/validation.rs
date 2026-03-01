use crate::AppState;
use attribution::PredictionAttribution;
use prediction::{EventDensity, PredictionStore};
use std::sync::Arc;
use tracing::debug;

/// Background task: validate predictions that have reached their horizon.
pub(super) async fn prediction_validation_loop(state: Arc<AppState>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;

        let now = chrono::Utc::now().timestamp();
        let due = {
            let store = state.prediction_store().lock().await;
            store.due_for_validation(now)
        };

        if due.is_empty() {
            continue;
        }

        let mut validated_ids = Vec::new();
        for pred in &due {
            let actual = state
                .blackboard
                .get::<f64>(&format!("price:{}", pred.token_mint))
                .unwrap_or(0.0);

            if actual <= 0.0 {
                // Expire predictions that have been waiting > 1h without price data
                if pred.validate_at + 3600 < now {
                    validated_ids.push(pred.id.clone());
                }
                continue;
            }

            let result = PredictionStore::validate(pred, actual, 0.01);

            // Compute horizon and density labels for segmented attribution
            let horizon_secs = (pred.validate_at - pred.created_at).max(0);
            let horizon_label = match horizon_secs {
                0..=45 => "30s",
                46..=90 => "60s",
                91..=600 => "300s",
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

            // Update expert aggregator
            state
                .experts()
                .lock()
                .await
                .update_weights(&[(pred.factor_name.clone(), pred.predicted_price)], actual);

            // Feed prediction result to attribution tracker with segmented labels
            state
                .attribution()
                .record_prediction_result(&PredictionAttribution {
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

            // Log validation event
            state.log_event(
                event_store::EventType::Signal,
                serde_json::json!({
                    "type": "prediction_validated",
                    "prediction_id": result.prediction_id,
                    "factor": result.factor_name,
                    "predicted": result.predicted_price,
                    "actual": result.actual_price,
                    "direction_correct": result.direction_correct,
                    "within_bounds": result.within_bounds,
                    "price_error": result.price_error,
                }),
            );

            debug!(
                factor = %pred.factor_name,
                token = %pred.token_mint,
                predicted = pred.predicted_price,
                actual = actual,
                correct = result.direction_correct,
                "prediction validated"
            );

            validated_ids.push(pred.id.clone());
        }

        if !validated_ids.is_empty() {
            state
                .prediction_store()
                .lock()
                .await
                .remove_validated(&validated_ids);
        }
    }
}
