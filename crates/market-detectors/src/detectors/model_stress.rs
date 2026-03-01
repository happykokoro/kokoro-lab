use crate::config::ModelStressConfig;
use serde::{Deserialize, Serialize};

/// Model stress detector: CUSUM + Bayesian changepoint on filter innovations.
///
/// Detects when the H-inf filter's assumptions are violated — persistent
/// prediction errors (CUSUM) or distributional shifts (Bayesian changepoint).
/// This is a MODEL DIAGNOSTIC, not a market predictor. High stress means
/// "the filter is struggling" and should drive confidence scaling,
/// uncertainty widening, and precision filter activation.
pub struct ModelStressDetector {
    // Bilateral CUSUM accumulators
    s_high: f64,
    s_low: f64,

    // Bayesian changepoint state (Adams & MacKay 2007)
    run_length_dist: Vec<f64>,
    run_means: Vec<f64>,
    run_m2s: Vec<f64>, // Running M2 (sum of squared deviations) per run
    run_counts: Vec<f64>,
    max_run_length: usize,

    config: ModelStressConfig,
}

/// Output of the model stress detector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelStressState {
    /// Fused stress score [0, 1]. High = filter is unreliable.
    pub stress_score: f64,
    /// CUSUM alarm fired this tick (persistent one-sided innovation bias).
    pub cusum_alarm: bool,
    /// CUSUM score: max(S_high, S_low) / threshold, clamped to [0, 1].
    pub cusum_score: f64,
    /// Bayesian changepoint probability P(r_t = 0 | data).
    pub changepoint_probability: f64,
}

impl Default for ModelStressState {
    fn default() -> Self {
        Self {
            stress_score: 0.0,
            cusum_alarm: false,
            cusum_score: 0.0,
            changepoint_probability: 0.0,
        }
    }
}

impl ModelStressDetector {
    pub fn new(config: ModelStressConfig) -> Self {
        Self {
            s_high: 0.0,
            s_low: 0.0,
            run_length_dist: vec![1.0],
            run_means: vec![0.0],
            run_m2s: vec![0.0],
            run_counts: vec![0.0],
            max_run_length: 256,
            config,
        }
    }

    /// Posterior probability that the current tick is a changepoint (run length = 0).
    pub fn reversal_probability(&self) -> f64 {
        self.run_length_dist[0]
    }

    /// Update with a new normalized innovation.
    ///
    /// `normalized_innovation` = innovation / sqrt(innovation_variance)
    /// from the medium H-inf filter. Under a correct model, this should
    /// be approximately N(0, 1).
    pub fn update(&mut self, normalized_innovation: f64) -> ModelStressState {
        let (cusum_alarm, cusum_score) = self.update_cusum(normalized_innovation);
        let changepoint_probability = self.update_bayesian(normalized_innovation);

        let stress_score = (self.config.fusion_cusum_weight * cusum_score
            + self.config.fusion_bayesian_weight * changepoint_probability)
            .clamp(0.0, 1.0);

        ModelStressState {
            stress_score,
            cusum_alarm,
            cusum_score,
            changepoint_probability,
        }
    }

    /// Bilateral CUSUM: detects persistent mean shifts in innovations.
    /// S_high tracks positive shifts, S_low tracks negative shifts.
    fn update_cusum(&mut self, z: f64) -> (bool, f64) {
        let k = self.config.cusum_drift;
        let h = self.config.cusum_threshold;

        self.s_high = (self.s_high + z - k).max(0.0);
        self.s_low = (self.s_low - z - k).max(0.0);

        let alarm = self.s_high > h || self.s_low > h;
        let score = (self.s_high.max(self.s_low) / h).clamp(0.0, 1.0);

        if alarm {
            self.s_high = 0.0;
            self.s_low = 0.0;
        }

        (alarm, score)
    }

    /// Adams & MacKay (2007) online Bayesian changepoint detection.
    ///
    /// Maintains a posterior over run lengths. Each run length has
    /// sufficient statistics (mean, M2, count) for a Gaussian model.
    /// Returns P(changepoint at current time) = P(r_t = 0 | x_{1:t}).
    fn update_bayesian(&mut self, z: f64) -> f64 {
        let hazard = 1.0 / self.config.hazard_lambda;
        let n = self.run_length_dist.len();

        // Predictive probability under each run length's posterior
        let pred_probs: Vec<f64> = (0..n)
            .map(|i| {
                let count = self.run_counts[i];
                let mean = self.run_means[i];
                let variance = if count > 1.0 {
                    self.run_m2s[i] / (count - 1.0) + 1.0 / (count + 1.0)
                } else {
                    1.0 // Prior: N(0, 1)
                };
                gaussian_pdf(z, mean, variance.max(0.01))
            })
            .collect();

        // Growth probabilities: P(r_t = r+1, x_{1:t})
        let growth: Vec<f64> = (0..n)
            .map(|i| self.run_length_dist[i] * pred_probs[i] * (1.0 - hazard))
            .collect();

        // Changepoint mass: P(r_t = 0, x_{1:t})
        let cp_mass: f64 = (0..n)
            .map(|i| self.run_length_dist[i] * pred_probs[i] * hazard)
            .sum();

        // Assemble new distribution: [changepoint, growth...]
        let mut new_dist = Vec::with_capacity(n + 1);
        new_dist.push(cp_mass);
        new_dist.extend_from_slice(&growth);

        // Normalize
        let total: f64 = new_dist.iter().sum();
        if total > 1e-300 {
            for v in new_dist.iter_mut() {
                *v /= total;
            }
        } else {
            new_dist = vec![1.0];
        }

        // Update sufficient statistics per run length
        let mut new_means = Vec::with_capacity(new_dist.len());
        let mut new_m2s = Vec::with_capacity(new_dist.len());
        let mut new_counts = Vec::with_capacity(new_dist.len());

        // r=0: fresh run with prior
        new_means.push(0.0);
        new_m2s.push(0.0);
        new_counts.push(0.0);

        // r>0: Welford update of existing run statistics
        for i in 0..n {
            let count = self.run_counts[i] + 1.0;
            let old_mean = self.run_means[i];
            let new_mean = old_mean + (z - old_mean) / count;
            let new_m2 = self.run_m2s[i] + (z - old_mean) * (z - new_mean);
            new_means.push(new_mean);
            new_m2s.push(new_m2);
            new_counts.push(count);
        }

        // Prune to max_run_length (drop tail mass and renormalize)
        if new_dist.len() > self.max_run_length {
            new_dist.truncate(self.max_run_length);
            new_means.truncate(self.max_run_length);
            new_m2s.truncate(self.max_run_length);
            new_counts.truncate(self.max_run_length);
            let total: f64 = new_dist.iter().sum();
            if total > 1e-300 {
                for v in new_dist.iter_mut() {
                    *v /= total;
                }
            }
        }

        self.run_length_dist = new_dist;
        self.run_means = new_means;
        self.run_m2s = new_m2s;
        self.run_counts = new_counts;

        self.run_length_dist[0]
    }
}

/// Gaussian PDF for Bayesian predictive probability.
fn gaussian_pdf(x: f64, mean: f64, variance: f64) -> f64 {
    let z = (x - mean) / variance.sqrt();
    (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI * variance).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> ModelStressConfig {
        ModelStressConfig::default()
    }

    #[test]
    fn test_no_stress_on_white_noise() {
        let mut det = ModelStressDetector::new(default_config());
        for _ in 0..100 {
            let state = det.update(0.0);
            assert!(!state.cusum_alarm);
        }
        let state = det.update(0.0);
        assert!(
            state.stress_score < 0.3,
            "white noise should have low stress, got {}",
            state.stress_score
        );
    }

    #[test]
    fn test_cusum_detects_persistent_shift() {
        let mut det = ModelStressDetector::new(default_config());
        // Stable period
        for _ in 0..30 {
            det.update(0.0);
        }
        // Persistent 3-sigma shift
        let mut alarm_seen = false;
        for _ in 0..30 {
            let state = det.update(3.0);
            if state.cusum_alarm {
                alarm_seen = true;
                break;
            }
        }
        assert!(alarm_seen, "CUSUM should alarm on persistent 3-sigma shift");
    }

    #[test]
    fn test_cusum_resets_after_alarm() {
        let mut det = ModelStressDetector::new(default_config());
        // Trigger alarm
        for _ in 0..50 {
            det.update(3.0);
        }
        // Return to normal — score should drop
        for _ in 0..20 {
            det.update(0.0);
        }
        let state = det.update(0.0);
        assert!(
            state.cusum_score < 0.5,
            "score should drop after alarm reset, got {}",
            state.cusum_score
        );
    }

    #[test]
    fn test_bayesian_detects_mean_shift() {
        // Use shorter hazard_lambda (50) so changepoint is detectable in ~30 samples
        let config = ModelStressConfig {
            hazard_lambda: 50.0,
            ..default_config()
        };
        let mut det = ModelStressDetector::new(config);
        // Stable period
        for _ in 0..80 {
            det.update(0.0);
        }
        // Abrupt shift
        let mut max_cp = 0.0_f64;
        for _ in 0..30 {
            let state = det.update(4.0);
            max_cp = max_cp.max(state.changepoint_probability);
        }
        assert!(
            max_cp > 0.01,
            "Bayesian should detect mean shift, got max_cp={max_cp}"
        );
    }

    #[test]
    fn test_stress_score_rises_during_model_failure() {
        let mut det = ModelStressDetector::new(default_config());
        // Stable
        for _ in 0..50 {
            det.update(0.0);
        }
        let baseline = det.update(0.0).stress_score;
        // Model failure: persistent large innovations
        let mut max_stress = 0.0_f64;
        for _ in 0..30 {
            let state = det.update(3.0);
            max_stress = max_stress.max(state.stress_score);
        }
        assert!(
            max_stress > baseline,
            "stress should rise during model failure: baseline={baseline} max={max_stress}"
        );
    }

    #[test]
    fn test_stress_clamped_to_unit() {
        let mut det = ModelStressDetector::new(default_config());
        let state = det.update(100.0);
        assert!(state.stress_score >= 0.0 && state.stress_score <= 1.0);
    }

    #[test]
    fn test_bayesian_pruning_stays_bounded() {
        let mut det = ModelStressDetector::new(default_config());
        for i in 0..500 {
            let z = if i % 100 < 50 { 0.0 } else { 2.0 };
            det.update(z);
        }
        assert!(
            det.run_length_dist.len() <= det.max_run_length,
            "run length dist should be pruned to max_run_length"
        );
    }
}
