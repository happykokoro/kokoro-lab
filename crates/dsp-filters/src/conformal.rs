// NOTE: This module is intentionally duplicated from the prediction crate to
// avoid a circular dependency (signal-core must not depend on factor-core).
// If ConformalWrapper logic changes, update both copies.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConformalConfig {
    #[serde(default = "default_window")]
    pub window: usize,
    #[serde(default = "default_coverage")]
    pub coverage: f64,
}

fn default_window() -> usize {
    100
}
fn default_coverage() -> f64 {
    0.95
}

impl Default for ConformalConfig {
    fn default() -> Self {
        Self {
            window: default_window(),
            coverage: default_coverage(),
        }
    }
}

pub struct ConformalWrapper {
    recent_errors: VecDeque<f64>,
    config: ConformalConfig,
}

impl ConformalWrapper {
    pub fn new(config: ConformalConfig) -> Self {
        Self {
            recent_errors: VecDeque::with_capacity(config.window),
            config,
        }
    }

    pub fn calibrated_bounds(&self, predicted: f64) -> Option<(f64, f64)> {
        if self.recent_errors.is_empty() {
            return None;
        }
        let mut sorted: Vec<f64> = self.recent_errors.iter().copied().collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let idx = ((self.config.coverage * (sorted.len() - 1) as f64).round() as usize)
            .min(sorted.len() - 1);
        let radius = sorted[idx];
        Some((predicted - radius, predicted + radius))
    }

    pub fn record_error(&mut self, predicted: f64, actual: f64) {
        self.recent_errors.push_back((predicted - actual).abs());
        if self.recent_errors.len() > self.config.window {
            self.recent_errors.pop_front();
        }
    }

    pub fn error_count(&self) -> usize {
        self.recent_errors.len()
    }
}

impl Default for ConformalWrapper {
    fn default() -> Self {
        Self::new(ConformalConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_no_errors_returns_none() {
        let wrapper = ConformalWrapper::default();
        assert!(wrapper.calibrated_bounds(100.0).is_none());
    }

    #[test]
    fn test_single_error() {
        let mut wrapper = ConformalWrapper::new(ConformalConfig {
            window: 100,
            coverage: 0.95,
        });
        wrapper.record_error(100.0, 98.0);
        let bounds = wrapper.calibrated_bounds(105.0).unwrap();
        assert!((bounds.0 - 103.0).abs() < f64::EPSILON);
        assert!((bounds.1 - 107.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_window_eviction() {
        let mut wrapper = ConformalWrapper::new(ConformalConfig {
            window: 3,
            coverage: 0.95,
        });
        for i in 0..5 {
            wrapper.record_error(100.0, 100.0 - i as f64);
        }
        assert_eq!(wrapper.error_count(), 3);
    }
}
