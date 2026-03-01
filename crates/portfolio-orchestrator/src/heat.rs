use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Heat level classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeatLevel {
    Cool,
    Normal,
    Elevated,
    Critical,
}

/// Configuration for portfolio heat management.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatConfig {
    /// Heat threshold for "elevated" level (0.0-1.0).
    pub elevated_threshold: f64,
    /// Heat threshold for "critical" level (0.0-1.0).
    pub critical_threshold: f64,
    /// Maximum total portfolio heat before circuit break.
    pub max_heat: f64,
}

impl Default for HeatConfig {
    fn default() -> Self {
        Self {
            elevated_threshold: 0.50,
            critical_threshold: 0.80,
            max_heat: 1.0,
        }
    }
}

/// Current portfolio heat state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioHeatSnapshot {
    pub heat_pct: f64,
    pub level: HeatLevel,
    pub contributions: Vec<HeatContribution>,
}

/// Per-token heat contribution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatContribution {
    pub token_mint: String,
    pub heat: f64,
    pub position_count: usize,
}

/// Manages portfolio-level heat tracking.
pub struct HeatManager {
    config: HeatConfig,
    contributions: Mutex<Vec<HeatContribution>>,
    total_heat: Mutex<f64>,
}

impl HeatManager {
    pub fn new(config: HeatConfig) -> Self {
        Self {
            config,
            contributions: Mutex::new(Vec::new()),
            total_heat: Mutex::new(0.0),
        }
    }

    /// Update heat contributions from current positions.
    pub fn update(&self, contributions: Vec<HeatContribution>) {
        let total: f64 = contributions.iter().map(|c| c.heat).sum();
        *self.total_heat.lock().unwrap_or_else(|p| p.into_inner()) = total;
        *self.contributions.lock().unwrap_or_else(|p| p.into_inner()) = contributions;
    }

    /// Set total heat directly.
    pub fn set_heat(&self, heat: f64) {
        *self.total_heat.lock().unwrap_or_else(|p| p.into_inner()) = heat;
    }

    /// Get current heat snapshot.
    pub fn current_heat(&self) -> PortfolioHeatSnapshot {
        let heat_pct = *self.total_heat.lock().unwrap_or_else(|p| p.into_inner());
        let level = self.classify(heat_pct);
        let contributions = self
            .contributions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();

        PortfolioHeatSnapshot {
            heat_pct,
            level,
            contributions,
        }
    }

    fn classify(&self, heat: f64) -> HeatLevel {
        if heat >= self.config.critical_threshold {
            HeatLevel::Critical
        } else if heat >= self.config.elevated_threshold {
            HeatLevel::Elevated
        } else if heat > 0.2 {
            HeatLevel::Normal
        } else {
            HeatLevel::Cool
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heat_levels() {
        let manager = HeatManager::new(HeatConfig {
            elevated_threshold: 0.50,
            critical_threshold: 0.80,
            max_heat: 1.0,
        });

        manager.set_heat(0.1);
        assert_eq!(manager.current_heat().level, HeatLevel::Cool);

        manager.set_heat(0.3);
        assert_eq!(manager.current_heat().level, HeatLevel::Normal);

        manager.set_heat(0.6);
        assert_eq!(manager.current_heat().level, HeatLevel::Elevated);

        manager.set_heat(0.9);
        assert_eq!(manager.current_heat().level, HeatLevel::Critical);
    }

    #[test]
    fn test_heat_update_from_contributions() {
        let manager = HeatManager::new(HeatConfig::default());
        manager.update(vec![
            HeatContribution {
                token_mint: "SOL".into(),
                heat: 0.2,
                position_count: 1,
            },
            HeatContribution {
                token_mint: "RAY".into(),
                heat: 0.1,
                position_count: 1,
            },
        ]);
        let snapshot = manager.current_heat();
        assert!((snapshot.heat_pct - 0.3).abs() < 1e-10);
        assert_eq!(snapshot.contributions.len(), 2);
    }
}
