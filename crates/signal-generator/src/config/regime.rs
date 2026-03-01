use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegimeConfig {
    #[serde(default = "RegimeConfig::default_trending_probability")]
    pub trending_probability: f64,
    #[serde(default = "RegimeConfig::default_ranging_probability")]
    pub ranging_probability: f64,
    #[serde(default = "RegimeConfig::default_volatile_probability")]
    pub volatile_probability: f64,
    #[serde(default = "RegimeConfig::default_regime_clarity_known")]
    pub regime_clarity_known: f64,
    #[serde(default = "RegimeConfig::default_swap_intensity_threshold")]
    pub swap_intensity_threshold: f64,
    #[serde(default = "RegimeConfig::default_swap_vol_reduction")]
    pub swap_vol_reduction: f64,
    #[serde(default = "RegimeConfig::default_rv_elevation_multiplier")]
    pub rv_elevation_multiplier: f64,
}

impl RegimeConfig {
    fn default_trending_probability() -> f64 {
        0.8
    }
    fn default_ranging_probability() -> f64 {
        0.3
    }
    fn default_volatile_probability() -> f64 {
        0.5
    }
    fn default_regime_clarity_known() -> f64 {
        0.8
    }
    fn default_swap_intensity_threshold() -> f64 {
        5.0
    }
    fn default_swap_vol_reduction() -> f64 {
        0.7
    }
    fn default_rv_elevation_multiplier() -> f64 {
        1.5
    }
}

impl Default for RegimeConfig {
    fn default() -> Self {
        Self {
            trending_probability: 0.8,
            ranging_probability: 0.3,
            volatile_probability: 0.5,
            regime_clarity_known: 0.8,
            swap_intensity_threshold: 5.0,
            swap_vol_reduction: 0.7,
            rv_elevation_multiplier: 1.5,
        }
    }
}
