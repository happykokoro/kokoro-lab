use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredictionConfig {
    #[serde(default = "PredictionConfig::default_horizons")]
    pub horizons: Vec<u64>,
    #[serde(default = "PredictionConfig::default_hurst_clamp_low")]
    pub hurst_clamp_low: f64,
    #[serde(default = "PredictionConfig::default_hurst_clamp_high")]
    pub hurst_clamp_high: f64,
    #[serde(default = "PredictionConfig::default_price_clamp_low")]
    pub price_clamp_low: f64,
    #[serde(default = "PredictionConfig::default_price_clamp_high")]
    pub price_clamp_high: f64,
    #[serde(default = "PredictionConfig::default_bounds_clamp_low")]
    pub bounds_clamp_low: f64,
    #[serde(default = "PredictionConfig::default_bounds_clamp_high")]
    pub bounds_clamp_high: f64,
    #[serde(default = "PredictionConfig::default_uncertainty_scale")]
    pub uncertainty_scale: f64,

    #[serde(default = "PredictionConfig::default_medium_max_extrap_secs")]
    pub medium_max_extrap_secs: f64,
    #[serde(default = "PredictionConfig::default_medium_lookback_secs")]
    pub medium_lookback_secs: f64,
    #[serde(default = "PredictionConfig::default_medium_min_lookback_ticks")]
    pub medium_min_lookback_ticks: f64,
    #[serde(default = "PredictionConfig::default_medium_damping_magnitude")]
    pub medium_damping_magnitude: f64,
    #[serde(default = "PredictionConfig::default_medium_max_damping")]
    pub medium_max_damping: f64,

    #[serde(default = "PredictionConfig::default_long_lookback_secs")]
    pub long_lookback_secs: f64,
    #[serde(default = "PredictionConfig::default_long_max_reversion")]
    pub long_max_reversion: f64,
}

impl PredictionConfig {
    fn default_horizons() -> Vec<u64> {
        vec![300, 1800, 3600]
    }
    fn default_hurst_clamp_low() -> f64 {
        0.3
    }
    fn default_hurst_clamp_high() -> f64 {
        0.7
    }
    fn default_price_clamp_low() -> f64 {
        0.5
    }
    fn default_price_clamp_high() -> f64 {
        2.0
    }
    fn default_bounds_clamp_low() -> f64 {
        0.3
    }
    fn default_bounds_clamp_high() -> f64 {
        3.0
    }
    fn default_uncertainty_scale() -> f64 {
        0.01
    }
    fn default_medium_max_extrap_secs() -> f64 {
        300.0
    }
    fn default_medium_lookback_secs() -> f64 {
        1800.0
    }
    fn default_medium_min_lookback_ticks() -> f64 {
        10.0
    }
    fn default_medium_damping_magnitude() -> f64 {
        5.0
    }
    fn default_medium_max_damping() -> f64 {
        0.5
    }
    fn default_long_lookback_secs() -> f64 {
        7200.0
    }
    fn default_long_max_reversion() -> f64 {
        0.9
    }
}

impl Default for PredictionConfig {
    fn default() -> Self {
        Self {
            horizons: vec![300, 1800, 3600],
            hurst_clamp_low: 0.3,
            hurst_clamp_high: 0.7,
            price_clamp_low: 0.5,
            price_clamp_high: 2.0,
            bounds_clamp_low: 0.3,
            bounds_clamp_high: 3.0,
            uncertainty_scale: 0.01,
            medium_max_extrap_secs: 300.0,
            medium_lookback_secs: 1800.0,
            medium_min_lookback_ticks: 10.0,
            medium_damping_magnitude: 5.0,
            medium_max_damping: 0.5,
            long_lookback_secs: 7200.0,
            long_max_reversion: 0.9,
        }
    }
}
