use super::HierarchicalSignalGenerator;
use crate::types::{HierarchicalSignal, IntervalStats, ReversalDetail};

// -- Shared JSON serialization helpers --

fn statistical_json(
    hurst: f64,
    fractal_dim: f64,
    sample_entropy: f64,
    reversion_factor: f64,
) -> serde_json::Value {
    serde_json::json!({
        "hurst_exponent": (hurst * 1000.0).round() / 1000.0,
        "fractal_dimension": (fractal_dim * 1000.0).round() / 1000.0,
        "sample_entropy": (sample_entropy * 1000.0).round() / 1000.0,
        "dynamic_reversion_factor": (reversion_factor * 1000.0).round() / 1000.0,
    })
}

fn hilbert_json(hm: &dsp_filters::filters::hilbert::HilbertMetrics) -> serde_json::Value {
    serde_json::json!({
        "inst_frequency": (hm.inst_frequency * 10000.0).round() / 10000.0,
        "mean_frequency": (hm.mean_frequency * 10000.0).round() / 10000.0,
        "frequency_acceleration": (hm.frequency_acceleration * 10000.0).round() / 10000.0,
        "phase_coherence": (hm.phase_coherence * 1000.0).round() / 1000.0,
        "amplitude": (hm.amplitude * 1000.0).round() / 1000.0,
    })
}

fn mellin_json(ms: &dsp_filters::filters::mellin::MellinSpectrum) -> serde_json::Value {
    serde_json::json!({
        "pattern_strength": (ms.pattern_strength * 1000.0).round() / 1000.0,
        "self_similarity": (ms.self_similarity * 1000.0).round() / 1000.0,
        "scale_entropy": (ms.scale_entropy * 1000.0).round() / 1000.0,
        "dominant_scale": ms.dominant_scale,
    })
}

fn swap_pressure_json(
    m: &market_detectors::detectors::swap_tracker::SwapMetrics,
) -> serde_json::Value {
    serde_json::json!({
        "net_pressure": (m.net_pressure * 1000.0).round() / 1000.0,
        "swap_intensity": (m.swap_intensity * 100.0).round() / 100.0,
        "buy_ratio": (m.buy_ratio * 1000.0).round() / 1000.0,
        "swap_count": m.swap_count,
        "burst_ratio": (m.burst_ratio * 1000.0).round() / 1000.0,
        "weighted_net_pressure": (m.weighted_net_pressure * 1000.0).round() / 1000.0,
    })
}

fn hinf_json(
    hr: &dsp_filters::filters::hinf_filter::HInfUpdateResult,
    vel_ema: f64,
) -> serde_json::Value {
    serde_json::json!({
        "innovation": hr.innovation,
        "innovation_variance": hr.innovation_variance,
        "velocity": hr.state.velocity,
        "velocity_ema": vel_ema,
        "price": hr.state.price,
        "uncertainty": hr.state.uncertainty,
        "gated": hr.gated,
        "inflated": hr.inflated,
        "p_matrix": hr.p_matrix.to_vec(),
    })
}

fn model_stress_json(
    ms: &market_detectors::detectors::model_stress::ModelStressState,
) -> serde_json::Value {
    serde_json::json!({
        "stress_score": (ms.stress_score * 10000.0).round() / 10000.0,
        "cusum_alarm": ms.cusum_alarm,
        "cusum_score": (ms.cusum_score * 10000.0).round() / 10000.0,
        "changepoint_probability": (ms.changepoint_probability * 10000.0).round() / 10000.0,
    })
}

fn spectral_event_json(
    se: &market_detectors::detectors::spectral_event::SpectralEventState,
) -> serde_json::Value {
    serde_json::json!({
        "amplitude_ratio": (se.amplitude_ratio * 10000.0).round() / 10000.0,
        "frequency_ratio": (se.frequency_ratio * 10000.0).round() / 10000.0,
        "amplitude_intensity": (se.amplitude_intensity * 10000.0).round() / 10000.0,
        "frequency_intensity": (se.frequency_intensity * 10000.0).round() / 10000.0,
        "event_intensity": (se.event_intensity * 10000.0).round() / 10000.0,
        "event_detected": se.event_detected,
        "phase_coherence": (se.phase_coherence * 1000.0).round() / 1000.0,
        "inst_frequency": (se.inst_frequency * 10000.0).round() / 10000.0,
        "amplitude": (se.amplitude * 1000.0).round() / 1000.0,
        "inst_phase": (se.inst_phase * 10000.0).round() / 10000.0,
        "phase_velocity": (se.phase_velocity * 10000.0).round() / 10000.0,
        "phase_velocity_ema": (se.phase_velocity_ema * 10000.0).round() / 10000.0,
        "phase_decelerating": se.phase_decelerating,
    })
}

fn reversal_monitor_json(
    rs: &market_detectors::detectors::reversal_monitor::ReversalMonitorState,
) -> serde_json::Value {
    serde_json::json!({
        "reversal_probability": (rs.reversal_probability * 10000.0).round() / 10000.0,
        "reversal_detected": rs.reversal_detected,
        "cusum_component": (rs.cusum_component * 10000.0).round() / 10000.0,
        "bayesian_component": (rs.bayesian_component * 10000.0).round() / 10000.0,
        "spectral_component": (rs.spectral_component * 10000.0).round() / 10000.0,
    })
}

impl HierarchicalSignalGenerator {
    pub fn detail_event(
        &mut self,
        signal: &HierarchicalSignal,
        timestamp: i64,
    ) -> serde_json::Value {
        // Compute per-horizon interval stats
        let stats_300 = self.compute_interval_stats(300);
        let stats_1800 = self.compute_interval_stats(1800);
        let stats_3600 = self.compute_interval_stats(3600);

        let interval_stats_json = |s: &IntervalStats| -> serde_json::Value {
            serde_json::json!({
                "reversal_count": s.reversal_count,
                "avg_reversal_strength_pct": (s.avg_reversal_strength_pct * 1000.0).round() / 1000.0,
                "max_reversal_strength_pct": (s.max_reversal_strength_pct * 1000.0).round() / 1000.0,
                "min_price": s.min_price,
                "max_price": s.max_price,
                "range_pct": (s.range_pct * 1000.0).round() / 1000.0,
            })
        };

        let mut detail = serde_json::json!({
            "timestamp": timestamp,
            "price": signal.price,
            "filtered_price": signal.filtered_price,
            "direction": signal.direction,
            "trend_velocity": signal.trend_velocity,
            "trend_acceleration": signal.trend_output.trend_acceleration,
            "conditioned_velocity": signal.conditioned_velocity,
            "raw_velocity": signal.precision_output.velocity,
            "confidence": signal.confidence,
            "filter_confidence": signal.filter_confidence,
            "trend_confidence": signal.trend_output.trend_confidence,
            "trending_probability": signal.trend_output.trending_probability,
            "regime": format!("{:?}", signal.regime),
            "regime_change": signal.regime_change,
            "reversal_flag": signal.reversal_flag,
            "velocity_sign_age": signal.trend_output.velocity_sign_age,
            "precision_uncertainty": signal.precision_output.uncertainty,
            "should_trade": signal.should_trade,
            "convergence_block": self.convergence.last_convergence_block,
            "realized_volatility": self.realized_volatility(),
            "interval_stats": {
                "300s": interval_stats_json(&stats_300),
                "1800s": interval_stats_json(&stats_1800),
                "3600s": interval_stats_json(&stats_3600),
            },
        });

        if let Some(tracker) = &self.swap_tracker {
            if tracker.is_active() {
                detail["swap_pressure"] = swap_pressure_json(tracker.metrics());
            }
        }

        // Volume state (OHLCV-based volume dynamics)
        if let Some(tracker) = &self.volume_tracker {
            let vs = tracker.state();
            if vs.active {
                detail["volume"] = serde_json::json!({
                    "volume_ema": (vs.volume_ema * 100.0).round() / 100.0,
                    "relative_volume": (vs.relative_volume * 1000.0).round() / 1000.0,
                    "volume_trend": (vs.volume_trend * 100.0).round() / 100.0,
                    "buy_pressure_ratio": (vs.buy_pressure_ratio * 1000.0).round() / 1000.0,
                    "gk_volatility": (vs.gk_volatility * 100000.0).round() / 100000.0,
                    "tick_count": vs.tick_count,
                });
            }
        }

        // H-inf filter internals (cached from last update) -- fast filter for backward compat
        if let Some(ref hr) = self.filters.last_fast_result {
            detail["hinf_internals"] = serde_json::json!({
                "innovation": (hr.innovation * 100000.0).round() / 100000.0,
                "innovation_variance": (hr.innovation_variance * 100000.0).round() / 100000.0,
                "gated": hr.gated,
                "inflated": hr.inflated,
                "p_matrix": hr.p_matrix.iter().map(|v| (*v * 10000.0).round() / 10000.0).collect::<Vec<f64>>(),
                "q": self.filters.fast.q(),
                "r": self.filters.fast.r(),
            });
        }

        // Three-filter diagnostics
        if let Some(ref hr) = self.filters.last_fast_result {
            detail["hinf_fast"] = hinf_json(hr, self.velocity.ema_fast.value);
        }
        if let Some(ref hr) = self.filters.last_medium_result {
            detail["hinf_medium"] = hinf_json(hr, self.velocity.ema_medium.value);
        }
        if let Some(ref hr) = self.filters.last_slow_result {
            detail["hinf_slow"] = hinf_json(hr, self.velocity.ema_slow.value);
        }

        detail["statistical"] = statistical_json(
            self.cached_hurst,
            self.cached_fractal_dim,
            self.cached_sample_entropy,
            self.dynamic_reversion_factor(),
        );

        // Hilbert metrics: prefer SpectralEventDetector's cached metrics (avoids double FFT).
        // Fall back to standalone hilbert if spectral detector is disabled.
        let hilbert_metrics = self
            .convergence
            .spectral_event_detector
            .as_ref()
            .and_then(|d| d.last_hilbert_metrics().cloned())
            .or_else(|| self.hilbert.analyze(self.price_history.as_slices().0));
        if let Some(hm) = hilbert_metrics {
            detail["hilbert"] = hilbert_json(&hm);
        }

        if let Some(ms) = self.mellin.analyze(self.price_history.as_slices().0) {
            detail["mellin"] = mellin_json(&ms);
        }

        if self.convergence.model_stress_detector.is_some() {
            detail["model_stress"] = model_stress_json(&self.convergence.last_model_stress);
        }

        if self.convergence.spectral_event_detector.is_some() {
            detail["spectral_event"] = spectral_event_json(&self.convergence.last_spectral_event);
        }

        detail["reversal_monitor"] = reversal_monitor_json(&self.convergence.last_reversal_state);

        detail
    }

    pub fn parameter_snapshot(&self) -> serde_json::Value {
        let mut snap = serde_json::json!({
            "hinf": self.filters.fast.snapshot(),
            "hinf_fast": self.filters.fast.snapshot(),
            "hinf_medium": self.filters.medium.snapshot(),
            "hinf_slow": self.filters.slow.snapshot(),
            "velocity_ema": self.velocity.ema_fast.value,
            "velocity_ema_fast": self.velocity.ema_fast.value,
            "velocity_ema_medium": self.velocity.ema_medium.value,
            "velocity_ema_slow": self.velocity.ema_slow.value,
            "velocity_sign_age": self.velocity.sign_age,
            "regime": format!("{:?}", self.prev_regime),
            "innovation_quality": self.last_innovation_quality,
            "ticks": self.ticks,
        });

        if let Some(tracker) = &self.swap_tracker {
            let m = tracker.metrics();
            snap["swap_tracker"] = serde_json::json!({
                "active": tracker.is_active(),
                "swap_count": m.swap_count,
                "net_pressure": m.net_pressure,
                "swap_intensity": m.swap_intensity,
                "buy_ratio": m.buy_ratio,
                "burst_ratio": m.burst_ratio,
                "weighted_net_pressure": m.weighted_net_pressure,
            });
        }

        if let Some(tracker) = &self.volume_tracker {
            let vs = tracker.state();
            snap["volume_tracker"] = serde_json::json!({
                "active": vs.active,
                "volume_ema": vs.volume_ema,
                "relative_volume": vs.relative_volume,
                "buy_pressure_ratio": vs.buy_pressure_ratio,
                "gk_volatility": vs.gk_volatility,
                "tick_count": vs.tick_count,
            });
        }

        snap["statistical"] = serde_json::json!({
            "hurst_exponent": self.cached_hurst,
            "fractal_dimension": self.cached_fractal_dim,
            "sample_entropy": self.cached_sample_entropy,
        });

        snap
    }

    /// Compute interval statistics for a lookback window of `window` ticks.
    ///
    /// A **reversal** is a local price extremum (peak or trough) detected
    /// via a zigzag algorithm on the raw price series.
    pub fn compute_interval_stats(&self, window: usize) -> IntervalStats {
        let n = self.price_history.len();
        let effective = window.min(n);
        if effective < 2 {
            return IntervalStats {
                reversal_count: 0,
                avg_reversal_strength_pct: 0.0,
                max_reversal_strength_pct: 0.0,
                reversals: vec![],
                min_price: self.price_history.back().copied().unwrap_or(0.0),
                max_price: self.price_history.back().copied().unwrap_or(0.0),
                range_pct: 0.0,
            };
        }

        let start = n - effective;
        let prices = &self.price_history.as_slices().0[start..];
        let current_price = *prices.last().unwrap();

        // Extremes
        let mut min_price = f64::MAX;
        let mut max_price = f64::MIN;
        for &p in prices {
            if p < min_price {
                min_price = p;
            }
            if p > max_price {
                max_price = p;
            }
        }
        let range_pct = if current_price > 1e-12 {
            (max_price - min_price) / current_price * 100.0
        } else {
            0.0
        };

        // Zigzag reversal detection on raw prices.
        let min_swing = current_price * self.config.internal.zigzag_min_swing;
        let reversals = detect_zigzag_reversals(prices, current_price, min_swing);

        let reversal_count = reversals.len();
        let avg_reversal_strength_pct = if reversal_count > 0 {
            reversals.iter().map(|r| r.strength_pct).sum::<f64>() / reversal_count as f64
        } else {
            0.0
        };
        let max_reversal_strength_pct = reversals
            .iter()
            .map(|r| r.strength_pct)
            .fold(0.0_f64, f64::max);

        IntervalStats {
            reversal_count,
            avg_reversal_strength_pct,
            max_reversal_strength_pct,
            reversals,
            min_price,
            max_price,
            range_pct,
        }
    }

    /// Return augmentation metrics (statistical, hilbert, mellin) for signal metadata.
    pub fn augmentation_metrics(&mut self) -> serde_json::Value {
        let mut m = serde_json::json!({
            "statistical": statistical_json(
                self.cached_hurst,
                self.cached_fractal_dim,
                self.cached_sample_entropy,
                self.dynamic_reversion_factor(),
            ),
        });

        let hilbert_metrics = self
            .convergence
            .spectral_event_detector
            .as_ref()
            .and_then(|d| d.last_hilbert_metrics().cloned())
            .or_else(|| self.hilbert.analyze(self.price_history.as_slices().0));
        if let Some(hm) = hilbert_metrics {
            m["hilbert"] = hilbert_json(&hm);
        }

        if let Some(ms) = self.mellin.analyze(self.price_history.as_slices().0) {
            m["mellin"] = mellin_json(&ms);
        }

        m
    }
}

/// Zigzag peak/trough detector. Scans the price slice and identifies
/// alternating local highs and lows where each swing exceeds `min_swing`.
pub(crate) fn detect_zigzag_reversals(
    prices: &[f64],
    current_price: f64,
    min_swing: f64,
) -> Vec<ReversalDetail> {
    if prices.len() < 3 {
        return vec![];
    }

    let mut reversals = Vec::new();
    let mut last_extreme_price = prices[0];
    // true = looking for peak (price rising), false = looking for trough (price falling)
    let mut looking_for_peak = prices[1] > prices[0];
    let mut high = prices[0];
    let mut low = prices[0];

    for &p in &prices[1..] {
        if looking_for_peak {
            if p >= high {
                high = p;
            } else if high - p >= min_swing {
                let swing = (high - last_extreme_price).abs();
                if swing >= min_swing {
                    reversals.push(ReversalDetail {
                        strength_pct: if current_price > 1e-12 {
                            swing / current_price * 100.0
                        } else {
                            0.0
                        },
                        price_at_reversal: high,
                    });
                    last_extreme_price = high;
                }
                looking_for_peak = false;
                low = p;
            }
        } else if p <= low {
            low = p;
        } else if p - low >= min_swing {
            let swing = (last_extreme_price - low).abs();
            if swing >= min_swing {
                reversals.push(ReversalDetail {
                    strength_pct: if current_price > 1e-12 {
                        swing / current_price * 100.0
                    } else {
                        0.0
                    },
                    price_at_reversal: low,
                });
                last_extreme_price = low;
            }
            looking_for_peak = true;
            high = p;
        }
    }

    reversals
}
