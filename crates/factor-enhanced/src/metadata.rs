use crate::hierarchical::types::FilterTickState;
use crate::hierarchical::{HierarchicalSignalGenerator, IntervalStats};
use factor_core::{Direction, HorizonPrediction};
use signal_core::types::{HierarchicalSignal, PredictionDiagnostics};

/// Convert signal-core Prediction to factor-core HorizonPrediction.
pub fn to_horizon_prediction(p: signal_core::Prediction) -> HorizonPrediction {
    HorizonPrediction {
        horizon_secs: p.horizon_secs,
        predicted_price: p.predicted_price,
        prediction_bounds: p.prediction_bounds,
    }
}

/// Derive direction from multi-horizon prediction consensus instead of
/// instantaneous velocity sign. The 0.01% dead zone prevents noise from
/// flipping direction on negligible price differences.
pub fn direction_from_predictions(
    predictions: &[HorizonPrediction],
    current_price: f64,
) -> Direction {
    if predictions.is_empty() {
        return Direction::Hold;
    }
    let mut up = 0;
    let mut down = 0;
    for p in predictions {
        if p.predicted_price > current_price * 1.0001 {
            up += 1;
        } else if p.predicted_price < current_price * 0.9999 {
            down += 1;
        }
    }
    if up > down {
        Direction::Buy
    } else if down > up {
        Direction::Sell
    } else {
        Direction::Hold
    }
}

fn interval_stats_json(s: &IntervalStats) -> serde_json::Value {
    serde_json::json!({
        "reversal_count": s.reversal_count,
        "avg_reversal_strength_pct": (s.avg_reversal_strength_pct * 1000.0).round() / 1000.0,
        "max_reversal_strength_pct": (s.max_reversal_strength_pct * 1000.0).round() / 1000.0,
        "min_price": s.min_price,
        "max_price": s.max_price,
        "range_pct": (s.range_pct * 1000.0).round() / 1000.0,
    })
}

fn filter_tick_json(f: &FilterTickState) -> serde_json::Value {
    serde_json::json!({
        "state": f.state,
        "p_matrix": f.p_matrix,
        "predicted_state": f.predicted_state,
        "measurement": f.measurement,
        "innovation": f.innovation,
        "innovation_variance": f.innovation_variance,
        "gain": f.gain,
        "r_effective": f.r_effective,
        "reference_price": f.reference_price,
        "gated": f.gated,
        "inflated": f.inflated,
    })
}

/// Build the full metadata JSON for a hierarchical signal.
pub fn build_signal_metadata(
    gen: &mut HierarchicalSignalGenerator,
    signal: &HierarchicalSignal,
    prediction_diagnostics: &[PredictionDiagnostics],
    tick_count: usize,
    timestamp: i64,
) -> serde_json::Value {
    let mut metadata = serde_json::json!({
        "filtered_price": signal.filtered_price,
        "trend_velocity": signal.trend_velocity,
        "conditioned_velocity": signal.conditioned_velocity,
        "trend_acceleration": signal.trend_output.trend_acceleration,
        "trend_confidence": signal.trend_output.trend_confidence,
        "filter_confidence": signal.filter_confidence,
        "regime": format!("{:?}", signal.regime),
        "regime_change": signal.regime_change,
        "reversal_flag": signal.reversal_flag,
        "velocity_sign_age": signal.trend_output.velocity_sign_age,
        "precision_uncertainty": signal.precision_output.uncertainty,
        "interval_stats": {
            "300s": interval_stats_json(&gen.compute_interval_stats(300)),
            "1800s": interval_stats_json(&gen.compute_interval_stats(1800)),
            "3600s": interval_stats_json(&gen.compute_interval_stats(3600)),
        },
    });

    // Order flow indicator state
    {
        let flow = gen.order_flow().state();
        metadata["order_flow"] = serde_json::json!({
            "cumulative_ofi": (flow.cumulative_ofi * 1000.0).round() / 1000.0,
            "flow_momentum": (flow.flow_momentum * 10000.0).round() / 10000.0,
            "flow_momentum_ema": (flow.flow_momentum_ema * 10000.0).round() / 10000.0,
            "buy_volume_ratio": (flow.buy_volume_ratio * 1000.0).round() / 1000.0,
            "event_count": flow.event_count,
            "intensity": (flow.intensity * 100.0).round() / 100.0,
        });
    }

    // Whale signals
    {
        let whale = gen.whale_detector().state();
        if !whale.active_signals.is_empty() {
            let signals_json: Vec<serde_json::Value> = whale
                .active_signals
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "timestamp": s.timestamp,
                        "is_buy": s.is_buy,
                        "volume": (s.volume * 100.0).round() / 100.0,
                        "volume_sol": (s.volume * 100.0).round() / 100.0,
                        "sigma": (s.sigma_above_median * 100.0).round() / 100.0,
                        "strength": (s.strength * 1000.0).round() / 1000.0,
                    })
                })
                .collect();
            metadata["whale_signals"] = serde_json::json!(signals_json);
            metadata["net_whale_pressure"] =
                serde_json::json!((whale.net_whale_pressure * 100.0).round() / 100.0);
        }
    }

    // Active clusters
    {
        let clusters = gen.cluster_detector().active_clusters();
        if !clusters.is_empty() {
            let clusters_json: Vec<serde_json::Value> = clusters
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "direction": if c.direction { "buy" } else { "sell" },
                        "trade_count": c.trade_count,
                        "total_volume": (c.total_volume * 100.0).round() / 100.0,
                        "phase": format!("{:?}", c.phase),
                        "strength": (c.strength * 1000.0).round() / 1000.0,
                    })
                })
                .collect();
            metadata["active_clusters"] = serde_json::json!(clusters_json);
        }
    }

    if let Some(sm) = gen.swap_metrics() {
        metadata["swap_pressure"] = serde_json::json!({
            "net_pressure": (sm.net_pressure * 1000.0).round() / 1000.0,
            "swap_intensity": (sm.swap_intensity * 100.0).round() / 100.0,
            "buy_ratio": (sm.buy_ratio * 1000.0).round() / 1000.0,
            "swap_count": sm.swap_count,
            "burst_ratio": (sm.burst_ratio * 1000.0).round() / 1000.0,
            "weighted_net_pressure": (sm.weighted_net_pressure * 1000.0).round() / 1000.0,
        });
    }

    metadata["realized_volatility"] = serde_json::json!(gen.realized_volatility_20());

    if let Some(vs) = gen.volume_state() {
        metadata["volume"] = serde_json::json!({
            "volume_ema": (vs.volume_ema * 100.0).round() / 100.0,
            "relative_volume": (vs.relative_volume * 1000.0).round() / 1000.0,
            "volume_trend": (vs.volume_trend * 100.0).round() / 100.0,
            "buy_pressure_ratio": (vs.buy_pressure_ratio * 1000.0).round() / 1000.0,
            "gk_volatility": (vs.gk_volatility * 100000.0).round() / 100000.0,
            "tick_count": vs.tick_count,
        });
    }

    if let Some(hr) = gen.last_hinf_result() {
        metadata["hinf_internals"] = serde_json::json!({
            "innovation": (hr.innovation * 100000.0).round() / 100000.0,
            "innovation_variance": (hr.innovation_variance * 100000.0).round() / 100000.0,
            "gated": hr.gated,
            "inflated": hr.inflated,
        });
    }

    // Augmentation metrics: statistical (Hurst, fractal, entropy), Hilbert, Mellin
    let aug = gen.augmentation_metrics();
    if let Some(obj) = aug.as_object() {
        for (k, v) in obj {
            metadata[k] = v.clone();
        }
    }

    if tick_count.is_multiple_of(50) {
        metadata["filter_state_snapshot"] = gen.parameter_snapshot();
    }

    if let Some(cb) = &signal.confidence_breakdown {
        metadata["confidence_breakdown"] = serde_json::json!({
            "innovation_quality": (cb.innovation_quality * 10000.0).round() / 10000.0,
            "velocity_freshness": (cb.velocity_freshness * 10000.0).round() / 10000.0,
            "filter_agreement": (cb.filter_agreement * 10000.0).round() / 10000.0,
            "uncertainty_conf": (cb.uncertainty_conf * 10000.0).round() / 10000.0,
            "regime_clarity": (cb.regime_clarity * 10000.0).round() / 10000.0,
            "regime_penalty": (cb.regime_penalty * 10000.0).round() / 10000.0,
            "reversal_penalty": (cb.reversal_penalty * 10000.0).round() / 10000.0,
            "swap_pressure_mult": (cb.swap_pressure_mult * 10000.0).round() / 10000.0,
            "volume_conf_mult": (cb.volume_conf_mult * 10000.0).round() / 10000.0,
            "filter_confidence": (cb.filter_confidence * 10000.0).round() / 10000.0,
            "full_confidence": (cb.full_confidence * 10000.0).round() / 10000.0,
            "momentum_quality": (cb.momentum_quality * 10000.0).round() / 10000.0,
        });
    }

    if !prediction_diagnostics.is_empty() {
        let diag_json: Vec<serde_json::Value> = prediction_diagnostics
            .iter()
            .map(|d| {
                serde_json::json!({
                    "horizon_secs": d.horizon_secs,
                    "branch": d.branch,
                    "vel_per_sec": (d.vel_per_sec * 100000.0).round() / 100000.0,
                    "rv": (d.rv * 100000.0).round() / 100000.0,
                    "rv_per_sec": (d.rv_per_sec * 100000.0).round() / 100000.0,
                    "hurst_exponent": (d.hurst_exponent * 10000.0).round() / 10000.0,
                    "time_scale": (d.time_scale * 1000.0).round() / 1000.0,
                    "effective_h": d.effective_h,
                    "drift": (d.drift * 100000.0).round() / 100000.0,
                    "reversion_factor": (d.reversion_factor * 10000.0).round() / 10000.0,
                    "damping": (d.damping * 10000.0).round() / 10000.0,
                    "model_low": d.model_low,
                    "model_high": d.model_high,
                    "conformal_low": d.conformal_low,
                    "conformal_high": d.conformal_high,
                    "final_low": d.final_low,
                    "final_high": d.final_high,
                    "predicted_price": d.predicted_price,
                    "filter_predicted_price": d.filter_predicted_price,
                    "filter_uncertainty": d.filter_uncertainty,
                    "filter_velocity_at_horizon": d.filter_velocity_at_horizon,
                    "prediction_source": &d.prediction_source,
                })
            })
            .collect();
        metadata["prediction_diagnostics"] = serde_json::json!(diag_json);
    }

    // Filter state matrix
    if let Some(fd) = gen.last_filter_diagnostics() {
        metadata["filter_state_matrix"] = serde_json::json!({
            "fast": filter_tick_json(&fd.fast),
            "medium": filter_tick_json(&fd.medium),
            "slow": filter_tick_json(&fd.slow),
        });
        metadata["precision_active"] = serde_json::json!(fd.precision_active);
        metadata["precision_ticks_remaining"] = serde_json::json!(fd.precision_ticks_remaining);
        if !fd.precision_trigger.is_empty() {
            metadata["precision_trigger"] = serde_json::json!(&fd.precision_trigger);
        }
    }

    // Empirical accuracy
    let ea = gen.empirical_accuracy();
    metadata["empirical_accuracy"] = serde_json::json!({
        "300s": (ea.get_300s() * 10000.0).round() / 10000.0,
        "1800s": (ea.get_1800s() * 10000.0).round() / 10000.0,
        "3600s": (ea.get_3600s() * 10000.0).round() / 10000.0,
    });

    // Model stress detector state
    if let Some(ms) = &signal.model_stress_state {
        metadata["model_stress"] = serde_json::json!({
            "stress_score": (ms.stress_score * 10000.0).round() / 10000.0,
            "cusum_alarm": ms.cusum_alarm,
            "cusum_score": (ms.cusum_score * 10000.0).round() / 10000.0,
            "changepoint_probability": (ms.changepoint_probability * 10000.0).round() / 10000.0,
        });
    }

    // Spectral event detector state
    if let Some(se) = &signal.spectral_event_state {
        metadata["spectral_event"] = serde_json::json!({
            "event_intensity": (se.event_intensity * 10000.0).round() / 10000.0,
            "event_detected": se.event_detected,
            "phase_coherence": (se.phase_coherence * 1000.0).round() / 1000.0,
            "amplitude_ratio": (se.amplitude_ratio * 10000.0).round() / 10000.0,
            "frequency_ratio": (se.frequency_ratio * 10000.0).round() / 10000.0,
        });
    }

    // Reversal monitor state
    if let Some(rs) = &signal.reversal_state {
        metadata["reversal_monitor"] = serde_json::json!({
            "reversal_probability": (rs.reversal_probability * 10000.0).round() / 10000.0,
            "reversal_detected": rs.reversal_detected,
            "cusum_component": (rs.cusum_component * 10000.0).round() / 10000.0,
            "bayesian_component": (rs.bayesian_component * 10000.0).round() / 10000.0,
            "spectral_component": (rs.spectral_component * 10000.0).round() / 10000.0,
        });
    }
    metadata["reversal_probability"] =
        serde_json::json!((signal.reversal_probability * 10000.0).round() / 10000.0);

    // Momentum consensus from weighted direction model
    {
        let mom = gen.compute_momentum_signal();
        metadata["momentum_consensus"] = serde_json::json!({
            "direction": (mom.direction * 10000.0).round() / 10000.0,
            "magnitude": (mom.magnitude * 10000.0).round() / 10000.0,
            "confidence": (mom.confidence * 10000.0).round() / 10000.0,
            "flow_weight": (mom.sources.flow_contribution * 10000.0).round() / 10000.0,
            "whale_weight": (mom.sources.whale_contribution * 10000.0).round() / 10000.0,
            "cluster_weight": (mom.sources.cluster_contribution * 10000.0).round() / 10000.0,
            "velocity_weight": (mom.sources.velocity_contribution * 10000.0).round() / 10000.0,
        });
    }

    metadata["virtual_timestamp"] = serde_json::json!(timestamp);

    metadata
}
