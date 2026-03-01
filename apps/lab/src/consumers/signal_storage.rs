use crate::sse::{SSEEvent, SignalEvent};
use crate::state::ConvergenceEvent;
use crate::AppState;
use factor_core::AlphaSignal;
use tracing::debug;

/// Store a new signal: update active signals, signals map, correlation,
/// attribution, event store, and filter state events.
pub(crate) fn store_signal(state: &AppState, signal: &AlphaSignal) {
    // Update active signals map (latest signal per factor per token)
    state.active_signals.upsert(signal);

    // Track in signals map for API visibility
    let key = format!("{}:{}", signal.factor_name, signal.token_mint);
    state.signals.insert(key, signal.clone());

    // Record in correlation tracker
    state.correlation().record(signal);

    // Record in attribution tracker
    state
        .attribution()
        .record_signal(&signal.factor_name, signal.confidence);

    // Log to event store
    state.log_event(
        event_store::EventType::Signal,
        serde_json::json!({
            "factor": signal.factor_name,
            "token": signal.token_mint,
            "direction": signal.direction,
            "confidence": signal.confidence,
        }),
    );

    // Emit filter state parameter change event when present
    if signal.metadata.get("filter_state").is_some() {
        state.log_event(
            event_store::EventType::ParameterChange,
            serde_json::json!({
                "parameter_type": "filter_state",
                "factor": signal.factor_name,
                "token": signal.token_mint,
                "state": signal.metadata["filter_state"],
            }),
        );
    }

    // Record convergence gate events for diagnostics history
    if signal.factor_name == "hierarchical-filters" {
        let model_stress = signal
            .metadata
            .get("model_stress")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let spectral_magnitude = signal
            .metadata
            .get("spectral_event")
            .and_then(|v| v.get("event_intensity"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let gate_blocked = signal
            .metadata
            .get("convergence_blocked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let timestamp = signal
            .metadata
            .get("virtual_timestamp")
            .and_then(|v| v.as_i64())
            .unwrap_or(signal.timestamp);

        if let Ok(mut history) = state.convergence_history().try_lock() {
            // Only record when stress is nonzero or gate is blocked (skip boring ticks)
            if model_stress > 0.0 || gate_blocked {
                history.push(ConvergenceEvent {
                    timestamp,
                    model_stress,
                    spectral_magnitude,
                    gate_blocked,
                    signals_suppressed: if gate_blocked { 1 } else { 0 },
                });
                // Cap history at 10000 entries
                if history.len() > 10000 {
                    let drain = history.len() - 10000;
                    history.drain(..drain);
                }
            }
        }
    }

    // Broadcast SSE event for real-time frontend updates
    state.sse_bus().publish(SSEEvent::Signal(SignalEvent {
        factor_name: signal.factor_name.clone(),
        token_mint: signal.token_mint.clone(),
        direction: format!("{:?}", signal.direction),
        confidence: signal.confidence,
        timestamp: signal.timestamp,
    }));

    debug!(
        factor = signal.factor_name,
        token = %signal.token_mint,
        direction = ?signal.direction,
        confidence = signal.confidence,
        "signal produced"
    );
}
