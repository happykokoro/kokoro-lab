use serde::{Deserialize, Serialize};

fn default_stress_weight() -> f64 {
    0.35
}
fn default_spectral_weight() -> f64 {
    0.25
}
fn default_bayesian_weight() -> f64 {
    0.40
}
fn default_reversal_threshold() -> f64 {
    0.6
}
fn default_recovery_ticks() -> usize {
    10
}

/// Configuration for the reversal monitor fusion weights and thresholds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReversalMonitorConfig {
    /// Weight for CUSUM stress component.
    #[serde(default = "default_stress_weight")]
    pub stress_weight: f64,
    /// Weight for spectral phase deceleration component.
    #[serde(default = "default_spectral_weight")]
    pub spectral_weight: f64,
    /// Weight for Bayesian changepoint component.
    #[serde(default = "default_bayesian_weight")]
    pub bayesian_weight: f64,
    /// Fused probability threshold for reversal detection.
    #[serde(default = "default_reversal_threshold")]
    pub threshold: f64,
    /// Ticks to hold filter parameter overrides after reversal detection.
    #[serde(default = "default_recovery_ticks")]
    pub recovery_ticks: usize,
}

impl Default for ReversalMonitorConfig {
    fn default() -> Self {
        Self {
            stress_weight: default_stress_weight(),
            spectral_weight: default_spectral_weight(),
            bayesian_weight: default_bayesian_weight(),
            threshold: default_reversal_threshold(),
            recovery_ticks: default_recovery_ticks(),
        }
    }
}

/// Fused reversal detection state from CUSUM, Bayesian changepoint, and spectral components.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReversalMonitorState {
    /// Fused reversal probability [0, 1].
    pub reversal_probability: f64,
    /// Whether a reversal is detected (probability > threshold).
    pub reversal_detected: bool,
    /// CUSUM-based reversal component.
    pub cusum_component: f64,
    /// Bayesian changepoint component.
    pub bayesian_component: f64,
    /// Spectral phase deceleration component.
    pub spectral_component: f64,
}

impl Default for ReversalMonitorState {
    fn default() -> Self {
        Self {
            reversal_probability: 0.0,
            reversal_detected: false,
            cusum_component: 0.0,
            bayesian_component: 0.0,
            spectral_component: 0.0,
        }
    }
}

/// Fuses reversal signals from CUSUM, Bayesian changepoint, and spectral phase deceleration
/// into a single calibrated reversal probability.
pub struct ReversalMonitor {
    config: ReversalMonitorConfig,
}

impl Default for ReversalMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ReversalMonitor {
    pub fn new() -> Self {
        Self::with_config(ReversalMonitorConfig::default())
    }

    pub fn with_config(config: ReversalMonitorConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &ReversalMonitorConfig {
        &self.config
    }

    /// Compute fused reversal probability from component signals.
    ///
    /// - `cusum_score`: from `ModelStressState.cusum_score` [0, 1]
    /// - `bayesian_prob`: from `ModelStressState.changepoint_probability` [0, 1]
    /// - `phase_decelerating`: from `SpectralEventState.phase_decelerating`
    /// - `phase_coherence`: from `SpectralEventState.phase_coherence` [0, 1]
    pub fn update(
        &self,
        cusum_score: f64,
        bayesian_prob: f64,
        phase_decelerating: bool,
        phase_coherence: f64,
    ) -> ReversalMonitorState {
        let spectral_prob = if phase_decelerating {
            phase_coherence.min(1.0)
        } else {
            0.0
        };

        let fused = (self.config.stress_weight * cusum_score
            + self.config.bayesian_weight * bayesian_prob
            + self.config.spectral_weight * spectral_prob)
            .clamp(0.0, 1.0);

        ReversalMonitorState {
            reversal_probability: fused,
            reversal_detected: fused > self.config.threshold,
            cusum_component: cusum_score,
            bayesian_component: bayesian_prob,
            spectral_component: spectral_prob,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_no_reversal_on_quiet_inputs() {
        let monitor = ReversalMonitor::new();
        let state = monitor.update(0.0, 0.0, false, 0.0);
        assert!(!state.reversal_detected);
        assert!(state.reversal_probability < 0.01);
    }

    #[test]
    fn test_reversal_detected_on_high_cusum_and_bayesian() {
        let monitor = ReversalMonitor::new();
        let state = monitor.update(1.0, 1.0, false, 0.0);
        assert!(
            state.reversal_detected,
            "cusum=1 + bayesian=1 should trigger reversal, prob={}",
            state.reversal_probability
        );

        // Probability should be clamped to [0, 1] even with all maximal inputs
        let state = monitor.update(1.0, 1.0, true, 1.0);
        assert!(state.reversal_probability >= 0.0 && state.reversal_probability <= 1.0);
    }

    #[test]
    fn test_spectral_component_contributes() {
        let monitor = ReversalMonitor::new();
        let without = monitor.update(0.5, 0.5, false, 0.9);
        let with = monitor.update(0.5, 0.5, true, 0.9);
        assert!(
            with.reversal_probability > without.reversal_probability,
            "phase deceleration should increase reversal probability"
        );
    }

    #[test]
    fn test_components_stored_correctly() {
        let monitor = ReversalMonitor::new();
        let state = monitor.update(0.4, 0.6, true, 0.8);
        assert!((state.cusum_component - 0.4).abs() < 1e-10);
        assert!((state.bayesian_component - 0.6).abs() < 1e-10);
        assert!((state.spectral_component - 0.8).abs() < 1e-10);

        // When phase_decelerating is false, spectral component should be zero
        let state = monitor.update(0.0, 0.0, false, 1.0);
        assert!(
            state.spectral_component < 1e-10,
            "spectral component should be 0 when not decelerating"
        );
    }

    #[test]
    fn test_threshold_boundary() {
        let monitor = ReversalMonitor::new();
        // Clearly below threshold
        let state = monitor.update(0.5, 0.5, false, 0.0);
        // 0.35*0.5 + 0.40*0.5 = 0.175 + 0.20 = 0.375
        assert!(
            !state.reversal_detected,
            "below threshold should not detect"
        );

        // Clearly above threshold
        let state = monitor.update(0.9, 0.9, false, 0.0);
        // 0.35*0.9 + 0.40*0.9 = 0.315 + 0.36 = 0.675 -> above 0.6
        assert!(state.reversal_detected, "above threshold should detect");
    }

    #[test]
    fn test_sustained_reentry_after_reversal() {
        // After a reversal fires, feed inputs that return to original trend.
        // Verify the monitor correctly reports no reversal once stress subsides.
        let monitor = ReversalMonitor::new();

        // Phase 1: reversal fires
        let state = monitor.update(1.0, 1.0, true, 0.9);
        assert!(
            state.reversal_detected,
            "should detect reversal on high stress"
        );

        // Phase 2: stress subsides, original trend resumes
        let state = monitor.update(0.0, 0.0, false, 0.1);
        assert!(
            !state.reversal_detected,
            "after stress subsides, reversal should clear (re-entry)"
        );
        assert!(
            state.reversal_probability < 0.1,
            "re-entry probability should be low, got {}",
            state.reversal_probability
        );
    }
}
