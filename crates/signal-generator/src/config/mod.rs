mod common;
mod confidence;
mod prediction;
mod regime;

pub use common::{EmaConfig, InternalConfig, TradeGateConfig};
pub use confidence::ConfidenceConfig;
pub use prediction::PredictionConfig;
pub use regime::RegimeConfig;

// Re-export detector/tracker configs from market-detectors
pub use market_detectors::config::{
    ClusterConfig, ModelStressConfig, OrderFlowConfig, SpectralEventConfig, SwapPressureConfig,
    VolumeConfig, WhaleConfig,
};
pub use market_detectors::ReversalMonitorConfig;

use dsp_filters::filters::hinf_filter::HInfConfig;
use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  Default helpers for serde
// ══════════════════════════════════════════════════════════════════

fn default_warmup_ticks() -> usize {
    50
}
fn default_velocity_ema_window() -> usize {
    5
}
fn default_reversal_threshold() -> f64 {
    -0.5
}
fn default_max_extrapolation_secs() -> f64 {
    120.0
}
fn default_vol_high_threshold() -> f64 {
    0.02
}
fn default_trending_sign_age() -> usize {
    10
}
fn default_swap_window_secs() -> f64 {
    120.0
}
fn default_long_horizon_reversion_scale() -> f64 {
    1.4
}
fn default_volume_ema_window() -> usize {
    20
}
fn default_base_filter_reset_interval() -> usize {
    86400
}
fn default_precision_activation_window() -> usize {
    30
}
fn default_empirical_accuracy_window() -> usize {
    100
}

fn default_medium_hinf() -> HInfConfig {
    HInfConfig {
        gamma: 1.3,
        process_noise: [1e-8, 0.0, 0.0, 1e-10],
        measurement_noise: 1e-7,
        ..HInfConfig::default()
    }
}

fn default_slow_hinf() -> HInfConfig {
    HInfConfig {
        gamma: 1.5,
        process_noise: [1e-9, 0.0, 0.0, 1e-11],
        measurement_noise: 1e-6,
        ..HInfConfig::default()
    }
}

// ══════════════════════════════════════════════════════════════════
//  Main HierarchicalConfig
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HierarchicalConfig {
    #[serde(default)]
    pub hinf: HInfConfig,
    /// Medium-bandwidth H-inf filter config (15-60 min timescale). Drives 300s predictions.
    #[serde(default = "default_medium_hinf")]
    pub hinf_medium: HInfConfig,
    /// Slow-bandwidth H-inf filter config (2-8 hr timescale). Drives 3600s predictions.
    #[serde(default = "default_slow_hinf")]
    pub hinf_slow: HInfConfig,
    #[serde(default = "default_warmup_ticks")]
    pub warmup_ticks: usize,
    #[serde(default = "default_velocity_ema_window")]
    pub velocity_ema_window: usize,
    #[serde(default = "default_reversal_threshold")]
    pub reversal_threshold: f64,
    #[serde(default = "default_max_extrapolation_secs")]
    pub max_extrapolation_secs: f64,
    #[serde(default = "default_vol_high_threshold")]
    pub vol_high_threshold: f64,
    #[serde(default = "default_trending_sign_age")]
    pub trending_sign_age: usize,

    #[serde(default)]
    pub enable_swap_pressure: bool,
    #[serde(default = "default_swap_window_secs")]
    pub swap_window_secs: f64,
    /// Scaling factor for mean-reversion strength at the longest horizon (3600s).
    #[serde(default = "default_long_horizon_reversion_scale")]
    pub long_horizon_reversion_scale: f64,

    #[serde(default)]
    pub enable_volume_tracking: bool,
    #[serde(default = "default_volume_ema_window")]
    pub volume_ema_window: usize,

    /// Reset base (slow) filter every N ticks (default 86400 = 24h at 1s ticks).
    #[serde(default = "default_base_filter_reset_interval")]
    pub base_filter_reset_interval: usize,
    /// Ticks to keep precision (fast) filter active after trigger (default 30).
    #[serde(default = "default_precision_activation_window")]
    pub precision_activation_window: usize,
    /// Enable conditional activation of precision filter (default true).
    #[serde(default = "HierarchicalConfig::default_enable_conditional_activation")]
    pub enable_conditional_activation: bool,
    /// Window size for empirical accuracy tracking (default 100).
    #[serde(default = "default_empirical_accuracy_window")]
    pub empirical_accuracy_window: usize,

    #[serde(default)]
    pub confidence: ConfidenceConfig,
    #[serde(default)]
    pub regime: RegimeConfig,
    #[serde(default)]
    pub prediction: PredictionConfig,
    #[serde(default)]
    pub swap: SwapPressureConfig,
    #[serde(default)]
    pub volume: VolumeConfig,
    #[serde(default)]
    pub trade_gate: TradeGateConfig,
    #[serde(default)]
    pub ema: EmaConfig,
    #[serde(default)]
    pub internal: InternalConfig,
    #[serde(default)]
    pub order_flow: OrderFlowConfig,
    #[serde(default)]
    pub whale: WhaleConfig,
    #[serde(default)]
    pub cluster: ClusterConfig,

    /// Tick interval in seconds (default 1.0). Used to auto-scale time-dependent
    /// parameters like spectral EMA windows when processing data at different rates.
    #[serde(default = "HierarchicalConfig::default_tick_interval_secs")]
    pub tick_interval_secs: f64,

    /// Enable model stress detector (CUSUM + Bayesian on innovations).
    #[serde(default = "HierarchicalConfig::default_enable_model_stress")]
    pub enable_model_stress: bool,
    /// Enable spectral event detector (Hilbert dual-baseline anomaly).
    #[serde(default = "HierarchicalConfig::default_enable_spectral_events")]
    pub enable_spectral_events: bool,
    #[serde(default)]
    pub model_stress: ModelStressConfig,
    #[serde(default)]
    pub spectral_event: SpectralEventConfig,
    #[serde(default)]
    pub reversal_monitor: ReversalMonitorConfig,
}

impl HierarchicalConfig {
    fn default_enable_conditional_activation() -> bool {
        true
    }
    fn default_tick_interval_secs() -> f64 {
        1.0
    }
    fn default_enable_model_stress() -> bool {
        true
    }
    fn default_enable_spectral_events() -> bool {
        true
    }
}

/// Alias for backward compatibility. Prefer `SignalConfig` in new code.
pub type SignalConfig = HierarchicalConfig;

impl Default for HierarchicalConfig {
    fn default() -> Self {
        Self {
            hinf: HInfConfig::default(),
            hinf_medium: default_medium_hinf(),
            hinf_slow: default_slow_hinf(),
            warmup_ticks: default_warmup_ticks(),
            velocity_ema_window: default_velocity_ema_window(),
            reversal_threshold: default_reversal_threshold(),
            max_extrapolation_secs: default_max_extrapolation_secs(),
            vol_high_threshold: default_vol_high_threshold(),
            trending_sign_age: default_trending_sign_age(),
            enable_swap_pressure: false,
            swap_window_secs: default_swap_window_secs(),
            long_horizon_reversion_scale: default_long_horizon_reversion_scale(),
            enable_volume_tracking: false,
            volume_ema_window: default_volume_ema_window(),
            base_filter_reset_interval: default_base_filter_reset_interval(),
            precision_activation_window: default_precision_activation_window(),
            enable_conditional_activation: true,
            empirical_accuracy_window: default_empirical_accuracy_window(),
            confidence: ConfidenceConfig::default(),
            regime: RegimeConfig::default(),
            prediction: PredictionConfig::default(),
            swap: SwapPressureConfig::default(),
            volume: VolumeConfig::default(),
            trade_gate: TradeGateConfig::default(),
            ema: EmaConfig::default(),
            internal: InternalConfig::default(),
            order_flow: OrderFlowConfig::default(),
            whale: WhaleConfig::default(),
            cluster: ClusterConfig::default(),
            tick_interval_secs: 1.0,
            enable_model_stress: true,
            enable_spectral_events: true,
            model_stress: ModelStressConfig::default(),
            spectral_event: SpectralEventConfig::default(),
            reversal_monitor: ReversalMonitorConfig::default(),
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
