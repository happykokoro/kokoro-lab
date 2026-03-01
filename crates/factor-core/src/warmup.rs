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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_warmup_default() {
        let cfg = WarmupConfig::default();
        assert_eq!(cfg.min_observations, 20);
        assert!((cfg.covariance_threshold - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_not_warmed_up_too_few_ticks() {
        let cfg = WarmupConfig::default();
        assert!(!is_warmed_up(3, 0.5, &cfg));
    }

    #[test]
    fn test_not_warmed_up_high_variance() {
        let cfg = WarmupConfig::default();
        assert!(!is_warmed_up(10, 2.0, &cfg));
    }

    #[test]
    fn test_warmed_up() {
        let cfg = WarmupConfig::default();
        assert!(is_warmed_up(25, 0.5, &cfg));
    }

    #[test]
    fn test_warmup_exact_threshold() {
        let cfg = WarmupConfig {
            min_observations: 5,
            covariance_threshold: 0.5,
        };
        // At exactly min_observations and below threshold
        assert!(is_warmed_up(5, 0.49, &cfg));
        // At threshold (not strictly less)
        assert!(!is_warmed_up(5, 0.5, &cfg));
    }

    #[test]
    fn test_warmup_serde_roundtrip() {
        let cfg = WarmupConfig {
            min_observations: 10,
            covariance_threshold: 0.5,
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: WarmupConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.min_observations, 10);
        assert!((back.covariance_threshold - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_warmup_serde_defaults() {
        let json = "{}";
        let cfg: WarmupConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.min_observations, 20);
        assert!((cfg.covariance_threshold - 1.0).abs() < f64::EPSILON);
    }
}
