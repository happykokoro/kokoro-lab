use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapPressureConfig {
    #[serde(default = "SwapPressureConfig::default_burst_window_secs")]
    pub burst_window_secs: f64,
    #[serde(default = "SwapPressureConfig::default_min_burst_neighbors")]
    pub min_burst_neighbors: usize,
    #[serde(default = "SwapPressureConfig::default_decay_divisor")]
    pub decay_divisor: f64,
    #[serde(default = "SwapPressureConfig::default_agreement_threshold")]
    pub agreement_threshold: f64,
    #[serde(default = "SwapPressureConfig::default_agree_boost")]
    pub agree_boost: f64,
    #[serde(default = "SwapPressureConfig::default_disagree_penalty")]
    pub disagree_penalty: f64,
}

impl SwapPressureConfig {
    fn default_burst_window_secs() -> f64 {
        2.0
    }
    fn default_min_burst_neighbors() -> usize {
        2
    }
    fn default_decay_divisor() -> f64 {
        4.0
    }
    fn default_agreement_threshold() -> f64 {
        0.3
    }
    fn default_agree_boost() -> f64 {
        1.1
    }
    fn default_disagree_penalty() -> f64 {
        0.8
    }
}

impl Default for SwapPressureConfig {
    fn default() -> Self {
        Self {
            burst_window_secs: 2.0,
            min_burst_neighbors: 2,
            decay_divisor: 4.0,
            agreement_threshold: 0.3,
            agree_boost: 1.1,
            disagree_penalty: 0.8,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeConfig {
    #[serde(default = "VolumeConfig::default_max_ohlc_window")]
    pub max_ohlc_window: usize,
    #[serde(default = "VolumeConfig::default_fallback_volatility")]
    pub fallback_volatility: f64,
    #[serde(default = "VolumeConfig::default_min_volatility")]
    pub min_volatility: f64,
    #[serde(default = "VolumeConfig::default_high_volume_threshold")]
    pub high_volume_threshold: f64,
    #[serde(default = "VolumeConfig::default_low_volume_threshold")]
    pub low_volume_threshold: f64,
    #[serde(default = "VolumeConfig::default_high_volume_boost")]
    pub high_volume_boost: f64,
    #[serde(default = "VolumeConfig::default_low_volume_penalty")]
    pub low_volume_penalty: f64,
    #[serde(default = "VolumeConfig::default_gk_window")]
    pub gk_window: usize,
}

impl VolumeConfig {
    fn default_max_ohlc_window() -> usize {
        200
    }
    fn default_fallback_volatility() -> f64 {
        0.01
    }
    fn default_min_volatility() -> f64 {
        1e-8
    }
    fn default_high_volume_threshold() -> f64 {
        1.5
    }
    fn default_low_volume_threshold() -> f64 {
        0.5
    }
    fn default_high_volume_boost() -> f64 {
        1.15
    }
    fn default_low_volume_penalty() -> f64 {
        0.75
    }
    fn default_gk_window() -> usize {
        20
    }
}

impl Default for VolumeConfig {
    fn default() -> Self {
        Self {
            max_ohlc_window: 200,
            fallback_volatility: 0.01,
            min_volatility: 1e-8,
            high_volume_threshold: 1.5,
            low_volume_threshold: 0.5,
            high_volume_boost: 1.15,
            low_volume_penalty: 0.75,
            gk_window: 20,
        }
    }
}
