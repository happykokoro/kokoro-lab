use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  Model stress detector config (CUSUM + Bayesian changepoint)
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelStressConfig {
    /// CUSUM drift parameter k (half-sigma shift detection).
    #[serde(default = "ModelStressConfig::default_cusum_drift")]
    pub cusum_drift: f64,
    /// CUSUM alarm threshold h.
    #[serde(default = "ModelStressConfig::default_cusum_threshold")]
    pub cusum_threshold: f64,
    /// Bayesian changepoint: expected run length (lambda).
    #[serde(default = "ModelStressConfig::default_hazard_lambda")]
    pub hazard_lambda: f64,
    /// Fusion weight for CUSUM score.
    #[serde(default = "ModelStressConfig::default_fusion_cusum_weight")]
    pub fusion_cusum_weight: f64,
    /// Fusion weight for Bayesian changepoint probability.
    #[serde(default = "ModelStressConfig::default_fusion_bayesian_weight")]
    pub fusion_bayesian_weight: f64,
    /// Stress threshold for the convergence gate.
    #[serde(default = "ModelStressConfig::default_stress_threshold")]
    pub stress_threshold: f64,
}

impl ModelStressConfig {
    fn default_cusum_drift() -> f64 {
        0.1
    }
    fn default_cusum_threshold() -> f64 {
        4.0
    }
    fn default_hazard_lambda() -> f64 {
        50.0
    }
    fn default_fusion_cusum_weight() -> f64 {
        0.6
    }
    fn default_fusion_bayesian_weight() -> f64 {
        0.4
    }
    fn default_stress_threshold() -> f64 {
        0.3
    }
}

impl Default for ModelStressConfig {
    fn default() -> Self {
        Self {
            cusum_drift: 0.1,
            cusum_threshold: 4.0,
            hazard_lambda: 50.0,
            fusion_cusum_weight: 0.6,
            fusion_bayesian_weight: 0.4,
            stress_threshold: 0.3,
        }
    }
}

// ══════════════════════════════════════════════════════════════════
//  Spectral event detector config (Hilbert dual-baseline anomaly)
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectralEventConfig {
    /// Fast EMA window (ticks) for recent baseline (~1 min at 1s ticks).
    #[serde(default = "SpectralEventConfig::default_fast_ema_window")]
    pub fast_ema_window: usize,
    /// Slow EMA window (ticks) for structural baseline (~30 min at 1s ticks).
    #[serde(default = "SpectralEventConfig::default_slow_ema_window")]
    pub slow_ema_window: usize,
    /// Ratio-of-ratios intensity threshold for event detection.
    #[serde(default = "SpectralEventConfig::default_event_threshold")]
    pub event_threshold: f64,
    /// Minimum ticks before firing events (warmup suppression).
    #[serde(default = "SpectralEventConfig::default_min_warmup_ticks")]
    pub min_warmup_ticks: usize,
    /// Floor for baseline EMAs to prevent division by near-zero.
    #[serde(default = "SpectralEventConfig::default_baseline_floor")]
    pub baseline_floor: f64,
    /// Update spectral detector every N ticks (latency vs compute tradeoff).
    #[serde(default = "SpectralEventConfig::default_update_interval")]
    pub update_interval: usize,
    /// EMA window for phase velocity smoothing (independent of fast_ema_window).
    #[serde(default = "SpectralEventConfig::default_phase_velocity_ema_window")]
    pub phase_velocity_ema_window: usize,
}

impl SpectralEventConfig {
    fn default_fast_ema_window() -> usize {
        50
    }
    fn default_slow_ema_window() -> usize {
        2000
    }
    fn default_event_threshold() -> f64 {
        6.0
    }
    fn default_min_warmup_ticks() -> usize {
        50
    }
    fn default_baseline_floor() -> f64 {
        1e-6
    }
    fn default_update_interval() -> usize {
        20
    }
    fn default_phase_velocity_ema_window() -> usize {
        50
    }
}

impl Default for SpectralEventConfig {
    fn default() -> Self {
        Self {
            fast_ema_window: 50,
            slow_ema_window: 2000,
            event_threshold: 6.0,
            min_warmup_ticks: 50,
            baseline_floor: 1e-6,
            update_interval: 20,
            phase_velocity_ema_window: 50,
        }
    }
}
