use super::HierarchicalSignalGenerator;
use crate::types::{ActiveCluster, HierarchicalSignal, Prediction, PredictionDiagnostics};

impl HierarchicalSignalGenerator {
    pub fn generate_predictions(
        &mut self,
        signal: &HierarchicalSignal,
    ) -> (Vec<Prediction>, Vec<PredictionDiagnostics>) {
        let pred_cfg = &self.config.prediction;
        let mut predictions = Vec::with_capacity(pred_cfg.horizons.len());
        let mut diagnostics = Vec::with_capacity(pred_cfg.horizons.len());

        // Gather microstructure state once
        let flow_state = self.order_flow.state();
        let whale_state = self.whale_detector.state();
        let clusters = self.cluster_detector.active_clusters();
        let flow_active = self.order_flow.is_active();

        // Compute momentum signal once for short-horizon predictions
        let momentum = self.compute_momentum_signal();

        for &h in &pred_cfg.horizons {
            let min_dt = self.config.internal.min_dt;

            // Velocity from matched filter (kept for diagnostics)
            let vel_per_sec = match h {
                0..=300 => self.velocity.ema_medium.value,
                _ => self.velocity.ema_slow.value,
            };

            // Volatility estimate
            let rv = match &self.volume_tracker {
                Some(t) if t.state().active => match h {
                    0..=300 => t.garman_klass_volatility(100),
                    _ => t.garman_klass_volatility(200),
                },
                _ => match h {
                    0..=300 => self.realized_volatility_window(100),
                    _ => self.realized_volatility_window(200),
                },
            };
            let rv_per_sec = rv / self.avg_tick_secs.max(min_dt).sqrt();

            // Hurst-adaptive time scaling
            let hurst_exp = self
                .cached_hurst
                .clamp(pred_cfg.hurst_clamp_low, pred_cfg.hurst_clamp_high);
            let time_scale = (h as f64).powf(hurst_exp);

            // ── 1. DIRECTION (flow + whale + cluster consensus) ──
            let flow_dir = if flow_active {
                flow_state.flow_momentum_ema.signum()
            } else {
                0.0
            };
            let whale_dir = whale_state.net_whale_pressure.signum();
            let cluster_dir = cluster_net_direction(clusters);

            // Weights: flow is primary, whale/cluster are confirmation
            let flow_weight = if flow_active { 0.5 } else { 0.0 };
            let whale_weight = if whale_state.whale_count_recent > 0 {
                0.3
            } else {
                0.0
            };
            let cluster_weight = if !clusters.is_empty() { 0.2 } else { 0.0 };
            let total_weight = flow_weight + whale_weight + cluster_weight;

            let dir_score = if total_weight > 0.0 {
                (flow_dir * flow_weight + whale_dir * whale_weight + cluster_dir * cluster_weight)
                    / total_weight
            } else {
                0.0 // no microstructure data — fall back to price-based
            };

            // ── 2. Filter state prediction ──
            let (filter_pred, source_filter) = if h <= 600 {
                let rev_rate = self.dynamic_reversion_factor() * 0.01;
                (
                    self.filters
                        .medium
                        .predict_ahead_with_reversion(h as f64, rev_rate),
                    "medium",
                )
            } else {
                let rev_rate =
                    (self.dynamic_reversion_factor() * self.long_horizon_reversion_scale * 0.001)
                        .min(0.01);
                (
                    self.filters
                        .slow
                        .predict_ahead_with_reversion(h as f64, rev_rate),
                    "slow",
                )
            };

            // ── 3. DUAL-REGIME PREDICTION ──
            let (predicted_price, drift, rev_factor, damping, branch) = if h <= 600 {
                // SHORT HORIZON: Momentum-driven prediction
                let horizon_scale = (h as f64 / 600.0).min(1.0) * 0.02;
                let mom_pred = signal.filtered_price
                    * (1.0 + momentum.direction * momentum.magnitude * horizon_scale);

                // Also compute mean-reversion drift for diagnostics
                let lookback_secs = pred_cfg.medium_lookback_secs;
                let lookback = (lookback_secs / self.avg_tick_secs.max(min_dt))
                    .round()
                    .max(pred_cfg.medium_min_lookback_ticks)
                    as usize;
                let drift = self.mean_reversion_drift(lookback);
                let base_rev = self.dynamic_reversion_factor();
                let coherence = self.convergence.last_spectral_event.phase_coherence;
                let coherence_scale = 0.5 + coherence * 0.5;
                let rev_factor = base_rev * coherence_scale;

                // Blend: if momentum confidence is high, favor momentum; otherwise mix with reversion
                let reversion_pred = signal.filtered_price * (1.0 - drift * rev_factor);
                let mom_weight = momentum.confidence.clamp(0.0, 1.0);
                let blended = mom_pred * mom_weight + reversion_pred * (1.0 - mom_weight);

                (blended, drift, rev_factor, 1.0, "momentum_300")
            } else {
                // LONG HORIZON (>600s): Mean-reversion exactly as-is (validated at 53.3%)
                let lookback_secs = match h {
                    601..=2400 => 3600.0,
                    _ => pred_cfg.long_lookback_secs,
                };
                let lookback = (lookback_secs / self.avg_tick_secs.max(min_dt))
                    .round()
                    .max(pred_cfg.medium_min_lookback_ticks)
                    as usize;
                let drift = self.mean_reversion_drift(lookback);
                let base_rev = self.dynamic_reversion_factor();
                let coherence = self.convergence.last_spectral_event.phase_coherence;
                let coherence_scale = 0.5 + coherence * 0.5;
                let rev_factor = (base_rev * self.long_horizon_reversion_scale * coherence_scale)
                    .min(pred_cfg.long_max_reversion);

                let predicted_price = signal.filtered_price * (1.0 - drift * rev_factor);

                let flow_strength = if flow_active {
                    (flow_state.buy_volume_ratio - 0.5).abs()
                } else {
                    0.0
                };
                let reversion_dir = (-drift).signum();
                let flow_agreement = if flow_strength > 1e-6 {
                    dir_score.signum() * reversion_dir
                } else {
                    0.0
                };

                let damping = if flow_agreement > 0.0 {
                    1.0 + flow_strength * 0.05
                } else if flow_agreement < 0.0 {
                    1.0 - flow_strength * 0.05
                } else {
                    1.0
                };

                let branch = match h {
                    601..=2400 => "flow_reversion_1800",
                    _ => "flow_reversion_3600",
                };

                (predicted_price, drift, rev_factor, damping, branch)
            };

            let predicted_price = if predicted_price <= 0.0 {
                signal.filtered_price * 0.01
            } else {
                predicted_price
            };

            if predicted_price <= 0.0 {
                continue;
            }

            // ── 4. UNCERTAINTY (filter P-matrix + microstructure agreement) ──
            let reversion_dir = (-drift).signum();
            let flow_strength = if flow_active {
                (flow_state.buy_volume_ratio - 0.5).abs()
            } else {
                0.0
            };
            let flow_agreement = if flow_strength > 1e-6 {
                dir_score.signum() * reversion_dir
            } else {
                0.0
            };
            let filter_unc = filter_pred.uncertainty;
            let micro_scale = if flow_agreement > 0.0 {
                (1.0 - flow_strength * 0.3).max(0.85)
            } else if flow_agreement < 0.0 {
                (1.0 + flow_strength * 0.3).min(1.15)
            } else {
                1.0
            };
            let whale_scale = if let Some(whale) = &whale_state.largest_recent {
                if whale.strength > 0.7 && h <= 1800 {
                    let whale_confirms_reversion = (whale.is_buy && reversion_dir > 0.0)
                        || (!whale.is_buy && reversion_dir < 0.0);
                    if whale_confirms_reversion {
                        0.8
                    } else {
                        1.2
                    }
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let stress_scale = if self.convergence.last_model_stress.stress_score > 0.3 {
                1.0 + self.convergence.last_model_stress.stress_score
            } else {
                1.0
            };
            // Reversal uncertainty scaling: widen bounds when reversal probability is elevated
            let reversal_scale = if signal.reversal_probability > 0.5 {
                1.0 + signal.reversal_probability
            } else {
                1.0
            };
            let model_unc = filter_unc * micro_scale * whale_scale * stress_scale * reversal_scale;
            let model_bounds = (predicted_price - model_unc, predicted_price + model_unc);

            // Conformal calibration
            let conformal = match h {
                0..=600 => &self.conformal_300s,
                601..=2400 => &self.conformal_1800s,
                _ => &self.conformal_3600s,
            };
            let bounds = conformal
                .calibrated_bounds(predicted_price)
                .unwrap_or(model_bounds);

            let clamped_price = predicted_price.clamp(
                signal.price * pred_cfg.price_clamp_low,
                signal.price * pred_cfg.price_clamp_high,
            );
            let clamped_low = bounds.0.max(signal.price * pred_cfg.bounds_clamp_low);
            let clamped_high = bounds.1.min(signal.price * pred_cfg.bounds_clamp_high);

            diagnostics.push(PredictionDiagnostics {
                horizon_secs: h,
                branch: branch.to_string(),
                vel_per_sec,
                rv,
                rv_per_sec,
                hurst_exponent: hurst_exp,
                time_scale,
                effective_h: h as f64,
                drift,
                reversion_factor: rev_factor,
                damping,
                model_low: model_bounds.0,
                model_high: model_bounds.1,
                conformal_low: bounds.0,
                conformal_high: bounds.1,
                final_low: clamped_low,
                final_high: clamped_high,
                predicted_price: clamped_price,
                filter_predicted_price: filter_pred.predicted_price,
                filter_uncertainty: filter_pred.uncertainty,
                filter_velocity_at_horizon: filter_pred.predicted_velocity,
                prediction_source: source_filter.to_string(),
                flow_momentum_ema: flow_state.flow_momentum_ema,
                net_whale_pressure: whale_state.net_whale_pressure,
                active_cluster_count: clusters.len(),
            });

            predictions.push(Prediction {
                horizon_secs: h,
                predicted_price: clamped_price,
                prediction_bounds: (clamped_low, clamped_high),
            });
        }

        (predictions, diagnostics)
    }

    pub fn record_prediction_error(&mut self, horizon_secs: u64, predicted: f64, actual: f64) {
        let conformal = match horizon_secs {
            0..=600 => &mut self.conformal_300s,
            601..=2400 => &mut self.conformal_1800s,
            _ => &mut self.conformal_3600s,
        };
        conformal.record_error(predicted, actual);

        let current = self.price_history.back().copied().unwrap_or(0.0);
        if current > 0.0 {
            let direction_correct = (predicted > current) == (actual > current);
            self.empirical_accuracy
                .record(horizon_secs, direction_correct);
        }
    }

    pub(crate) fn mean_reversion_drift(&self, lookback: usize) -> f64 {
        let effective = lookback.min(self.price_history.len().saturating_sub(1));
        if effective < 10 {
            return 0.0;
        }
        let current = *self.price_history.back().unwrap();
        let old = self.price_history[self.price_history.len() - 1 - effective];
        (current - old) / current.max(1e-6)
    }
}

/// Net direction from active clusters: positive = buy clusters dominate.
fn cluster_net_direction(clusters: &[ActiveCluster]) -> f64 {
    if clusters.is_empty() {
        return 0.0;
    }
    let mut net = 0.0;
    for c in clusters {
        net += if c.direction { c.strength } else { -c.strength };
    }
    net.signum()
}
