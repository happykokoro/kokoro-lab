use super::HierarchicalSignalGenerator;
use crate::types::ConfidenceBreakdown;
use dsp_filters::filters::hinf_filter::HInfUpdateResult;
use dsp_filters::filters::wavelet::MarketRegime;
use std::collections::VecDeque;

/// Rolling window of recent prediction outcomes per horizon.
pub struct EmpiricalAccuracyTracker {
    window_300s: VecDeque<bool>,
    window_1800s: VecDeque<bool>,
    window_3600s: VecDeque<bool>,
    max_window: usize,
}

impl EmpiricalAccuracyTracker {
    pub fn new(max_window: usize) -> Self {
        Self {
            window_300s: VecDeque::new(),
            window_1800s: VecDeque::new(),
            window_3600s: VecDeque::new(),
            max_window,
        }
    }

    pub fn record(&mut self, horizon_secs: u64, direction_correct: bool) {
        let window = match horizon_secs {
            0..=600 => &mut self.window_300s,
            601..=2400 => &mut self.window_1800s,
            _ => &mut self.window_3600s,
        };
        window.push_back(direction_correct);
        while window.len() > self.max_window {
            window.pop_front();
        }
    }

    pub fn get(&self, horizon_secs: u64) -> f64 {
        let window = match horizon_secs {
            0..=600 => &self.window_300s,
            601..=2400 => &self.window_1800s,
            _ => &self.window_3600s,
        };
        if window.is_empty() {
            return 0.5;
        }
        let correct = window.iter().filter(|&&v| v).count();
        correct as f64 / window.len() as f64
    }

    pub fn get_300s(&self) -> f64 {
        self.get(300)
    }
    pub fn get_1800s(&self) -> f64 {
        self.get(1800)
    }
    pub fn get_3600s(&self) -> f64 {
        self.get(3600)
    }
}

impl HierarchicalSignalGenerator {
    /// Compute confidence scores and breakdown from the current filter state.
    ///
    /// Returns `(full_confidence, filter_confidence, breakdown)`.
    pub(crate) fn compute_confidence(
        &self,
        regime_change: bool,
        reversal_flag: bool,
        direction: f64,
        fast_result: &HInfUpdateResult,
        regime: &MarketRegime,
    ) -> (f64, f64, ConfidenceBreakdown) {
        let conf = &self.config.confidence;

        // Velocity freshness: peaks at age 3-5, decays after
        let velocity_freshness = if self.velocity.sign_age <= conf.freshness_low_age {
            conf.freshness_low_value
        } else {
            let age = self.velocity.sign_age as f64;
            (1.0 - ((age - conf.freshness_peak_age) / conf.freshness_decay_width).max(0.0))
                .max(conf.freshness_floor)
        };

        // Multi-filter agreement
        let filter_agreement = {
            let fast_dir = self.velocity.ema_fast.value.signum();
            let med_dir = self.velocity.ema_medium.value.signum();
            let slow_dir = self.velocity.ema_slow.value.signum();
            let agree_count = [
                fast_dir == med_dir,
                med_dir == slow_dir,
                fast_dir == slow_dir,
            ]
            .iter()
            .filter(|&&x| x)
            .count();
            agree_count as f64 / 3.0
        };

        // Confidence components
        let innovation_quality = self.last_innovation_quality;
        let empirical_avg = (self.empirical_accuracy.get_300s()
            + self.empirical_accuracy.get_1800s()
            + self.empirical_accuracy.get_3600s())
            / 3.0;
        let innovation_consistency = self.compute_innovation_consistency();
        let regime_clarity = match regime {
            MarketRegime::Unknown => empirical_avg * 0.5,
            _ => empirical_avg * innovation_consistency,
        };
        let uncertainty_conf = 1.0 / (1.0 + fast_result.state.uncertainty);
        let regime_penalty = if regime_change {
            conf.regime_change_penalty
        } else {
            1.0
        };
        let reversal_penalty = if self.convergence.model_stress_detector.is_some() {
            // Blend model stress and reversal monitor into the penalty
            let stress_part = self.convergence.last_model_stress.stress_score * 0.4;
            let reversal_part = self.convergence.last_reversal_state.reversal_probability * 0.3;
            (1.0 - stress_part - reversal_part).max(0.3)
        } else if reversal_flag {
            conf.reversal_penalty
        } else {
            1.0
        };
        let swap_cfg = &self.config.swap;
        let swap_pressure_mult = if let Some(tracker) = &self.swap_tracker {
            if tracker.is_active() {
                let agreement = direction * tracker.metrics().net_pressure;
                if agreement > swap_cfg.agreement_threshold {
                    swap_cfg.agree_boost
                } else if agreement < -swap_cfg.agreement_threshold {
                    swap_cfg.disagree_penalty
                } else {
                    1.0
                }
            } else {
                1.0
            }
        } else {
            1.0
        };

        let volume_conf_mult = self
            .volume_tracker
            .as_ref()
            .filter(|t| t.state().active)
            .map(|t| t.velocity_confidence_modifier(self.velocity.ema_fast.value))
            .unwrap_or(1.0);

        // Pure filter-quality confidence (no regime/swap/reversal influence)
        let filter_confidence = (conf.innovation_quality_weight * innovation_quality
            + conf.velocity_freshness_weight * velocity_freshness
            + conf.filter_agreement_weight * filter_agreement
            + conf.uncertainty_weight * uncertainty_conf)
            .clamp(0.0, 1.0);

        let confidence = (conf.overall_innovation_weight * innovation_quality
            + conf.overall_freshness_weight * velocity_freshness
            + conf.overall_agreement_weight * filter_agreement
            + conf.overall_regime_weight * regime_clarity
            + conf.overall_uncertainty_weight * uncertainty_conf
            + conf.overall_baseline)
            * regime_penalty
            * reversal_penalty
            * swap_pressure_mult
            * volume_conf_mult;
        let confidence = confidence.clamp(0.0, 1.0);

        let momentum = self.compute_momentum_signal();
        let momentum_quality = momentum.confidence * momentum.direction.abs().min(1.0);

        let breakdown = ConfidenceBreakdown {
            innovation_quality,
            velocity_freshness,
            filter_agreement,
            uncertainty_conf,
            regime_clarity,
            regime_penalty,
            reversal_penalty,
            swap_pressure_mult,
            volume_conf_mult,
            filter_confidence,
            full_confidence: confidence,
            empirical_accuracy_30s: self.empirical_accuracy.get_300s(),
            empirical_accuracy_60s: self.empirical_accuracy.get_1800s(),
            empirical_accuracy_300s: self.empirical_accuracy.get_300s(),
            empirical_accuracy_3600s: self.empirical_accuracy.get_3600s(),
            innovation_consistency,
            momentum_quality,
        };

        (confidence, filter_confidence, breakdown)
    }

    /// Innovation consistency: 1.0 - |lag-1 autocorrelation of innovations|.
    /// Values near 1.0 mean innovations are white noise (good model).
    pub(crate) fn compute_innovation_consistency(&self) -> f64 {
        let inn = &self.innovation_history;
        if inn.len() < 10 {
            return 0.5;
        }
        let n = inn.len();
        let mean = inn.iter().sum::<f64>() / n as f64;
        let mut var = 0.0;
        let mut cov = 0.0;
        for i in 0..n {
            let d = inn[i] - mean;
            var += d * d;
            if i > 0 {
                cov += d * (inn[i - 1] - mean);
            }
        }
        if var < 1e-20 {
            return 1.0;
        }
        let autocorr = cov / var;
        (1.0 - autocorr.abs()).clamp(0.0, 1.0)
    }
}
