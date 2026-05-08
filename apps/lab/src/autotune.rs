use crate::state::LabState;
use event_store::EventType;
use prediction::autotune::{tune_from_validation, ParamBound};
use tracing::info;

/// Run one autotune cycle: collect prediction errors, optimize filter params via
/// kernel regression over the observed (params, error) surface, log the result.
pub async fn run_autotune_cycle(state: &LabState) {
    let pending_count = {
        let store = state.prediction_store().lock().await;
        store.pending_count()
    };

    // Need at least some predictions to tune against
    if pending_count == 0 {
        tracing::debug!("autotune: no pending predictions, skipping cycle");
        return;
    }

    // Collect prediction errors from pending records as (params, error) pairs.
    // We use (confidence, innovation_amplitude, flow_intensity) as the parameter
    // vector — these are the observable signal-quality axes we want to optimize.
    // The error proxy is 1 − confidence (higher confidence → lower error).
    let (validation_errors, validated_ids): (Vec<(Vec<f64>, f64)>, Vec<String>) = {
        let store = state.prediction_store().lock().await;
        let all = store.due_for_validation(i64::MAX);
        all.iter()
            .map(|p| {
                let params = vec![p.confidence, p.innovation_amplitude, p.flow_intensity];
                let error = 1.0 - p.confidence.clamp(0.0, 1.0);
                ((params, error), p.id.clone())
            })
            .unzip()
    };

    if validation_errors.is_empty() {
        return;
    }

    // Compute mean prediction error as baseline (before optimization)
    let mean_error: f64 =
        validation_errors.iter().map(|(_, e)| e).sum::<f64>() / validation_errors.len() as f64;

    // Define tunable parameter bounds (confidence threshold, innovation scale, flow scale)
    let bounds = vec![
        ParamBound {
            name: "confidence_threshold".into(),
            min: 0.3,
            max: 0.95,
        },
        ParamBound {
            name: "innovation_scale".into(),
            min: 0.1,
            max: 5.0,
        },
        ParamBound {
            name: "flow_scale".into(),
            min: 0.1,
            max: 5.0,
        },
    ];

    // Initial params: midpoints of bounds
    let initial = vec![0.6, 1.0, 1.0];

    // Optimize via kernel regression over observed (params, error) surface.
    // tune_from_validation uses Nadaraya-Watson kernel regression so NelderMead
    // actually navigates toward lower-error parameter regions.
    let result = tune_from_validation(&bounds, &initial, &validation_errors);

    let improved = result.best_score < mean_error;

    info!(
        "autotune cycle: {} predictions, baseline_error={:.4}, tuned_score={:.4}, \
         converged={}, improved={}, best_params={:?}",
        validation_errors.len(),
        mean_error,
        result.best_score,
        result.converged,
        improved,
        result.best_params,
    );

    // Drain validated predictions so they don't accumulate unboundedly.
    {
        let mut store = state.prediction_store().lock().await;
        store.remove_validated(&validated_ids);
    }

    // Log autotune result to event store
    state.log_event(
        EventType::ParameterChange,
        serde_json::json!({
            "source": "autotune",
            "prediction_count": validation_errors.len(),
            "baseline_error": mean_error,
            "best_score": result.best_score,
            "best_params": result.best_params,
            "param_names": ["confidence_threshold", "innovation_scale", "flow_scale"],
            "iterations": result.iterations,
            "converged": result.converged,
            "improved": improved,
        }),
    );
}
