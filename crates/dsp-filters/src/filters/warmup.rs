use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmupConfig {
    #[serde(default = "default_min_observations")]
    pub min_observations: usize,
    #[serde(default = "default_covariance_threshold")]
    pub covariance_threshold: f64,
}

fn default_min_observations() -> usize {
    20
}

fn default_covariance_threshold() -> f64 {
    1.0
}

impl Default for WarmupConfig {
    fn default() -> Self {
        Self {
            min_observations: default_min_observations(),
            covariance_threshold: default_covariance_threshold(),
        }
    }
}

pub fn is_warmed_up(ticks: usize, price_variance: f64, config: &WarmupConfig) -> bool {
    ticks >= config.min_observations && price_variance < config.covariance_threshold
}
