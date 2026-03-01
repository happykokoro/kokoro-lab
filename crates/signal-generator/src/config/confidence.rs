use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfidenceConfig {
    #[serde(default = "ConfidenceConfig::default_innovation_quality_weight")]
    pub innovation_quality_weight: f64,
    #[serde(default = "ConfidenceConfig::default_velocity_freshness_weight")]
    pub velocity_freshness_weight: f64,
    #[serde(default = "ConfidenceConfig::default_filter_agreement_weight")]
    pub filter_agreement_weight: f64,
    #[serde(default = "ConfidenceConfig::default_uncertainty_weight")]
    pub uncertainty_weight: f64,

    #[serde(default = "ConfidenceConfig::default_overall_innovation_weight")]
    pub overall_innovation_weight: f64,
    #[serde(default = "ConfidenceConfig::default_overall_freshness_weight")]
    pub overall_freshness_weight: f64,
    #[serde(default = "ConfidenceConfig::default_overall_agreement_weight")]
    pub overall_agreement_weight: f64,
    #[serde(default = "ConfidenceConfig::default_overall_regime_weight")]
    pub overall_regime_weight: f64,
    #[serde(default = "ConfidenceConfig::default_overall_uncertainty_weight")]
    pub overall_uncertainty_weight: f64,
    #[serde(default = "ConfidenceConfig::default_overall_baseline")]
    pub overall_baseline: f64,

    #[serde(default = "ConfidenceConfig::default_regime_change_penalty")]
    pub regime_change_penalty: f64,
    #[serde(default = "ConfidenceConfig::default_reversal_penalty")]
    pub reversal_penalty: f64,

    #[serde(default = "ConfidenceConfig::default_freshness_low_age")]
    pub freshness_low_age: usize,
    #[serde(default = "ConfidenceConfig::default_freshness_low_value")]
    pub freshness_low_value: f64,
    #[serde(default = "ConfidenceConfig::default_freshness_peak_age")]
    pub freshness_peak_age: f64,
    #[serde(default = "ConfidenceConfig::default_freshness_decay_width")]
    pub freshness_decay_width: f64,
    #[serde(default = "ConfidenceConfig::default_freshness_floor")]
    pub freshness_floor: f64,
}

impl ConfidenceConfig {
    fn default_innovation_quality_weight() -> f64 {
        0.30
    }
    fn default_velocity_freshness_weight() -> f64 {
        0.25
    }
    fn default_filter_agreement_weight() -> f64 {
        0.25
    }
    fn default_uncertainty_weight() -> f64 {
        0.20
    }
    fn default_overall_innovation_weight() -> f64 {
        0.25
    }
    fn default_overall_freshness_weight() -> f64 {
        0.20
    }
    fn default_overall_agreement_weight() -> f64 {
        0.20
    }
    fn default_overall_regime_weight() -> f64 {
        0.15
    }
    fn default_overall_uncertainty_weight() -> f64 {
        0.10
    }
    fn default_overall_baseline() -> f64 {
        0.10
    }
    fn default_regime_change_penalty() -> f64 {
        0.7
    }
    fn default_reversal_penalty() -> f64 {
        0.7
    }
    fn default_freshness_low_age() -> usize {
        2
    }
    fn default_freshness_low_value() -> f64 {
        0.3
    }
    fn default_freshness_peak_age() -> f64 {
        4.0
    }
    fn default_freshness_decay_width() -> f64 {
        15.0
    }
    fn default_freshness_floor() -> f64 {
        0.2
    }
}

impl Default for ConfidenceConfig {
    fn default() -> Self {
        Self {
            innovation_quality_weight: 0.30,
            velocity_freshness_weight: 0.25,
            filter_agreement_weight: 0.25,
            uncertainty_weight: 0.20,
            overall_innovation_weight: 0.25,
            overall_freshness_weight: 0.20,
            overall_agreement_weight: 0.20,
            overall_regime_weight: 0.15,
            overall_uncertainty_weight: 0.10,
            overall_baseline: 0.10,
            regime_change_penalty: 0.7,
            reversal_penalty: 0.7,
            freshness_low_age: 2,
            freshness_low_value: 0.3,
            freshness_peak_age: 4.0,
            freshness_decay_width: 15.0,
            freshness_floor: 0.2,
        }
    }
}
