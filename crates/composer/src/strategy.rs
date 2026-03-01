use anyhow::Result;
use factor_core::{CompositionConfig, FactorConfig, FactorRole};
use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  Strategy — parsed from strategy.toml
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Strategy {
    pub metadata: StrategyMetadata,
    pub factors: Vec<FactorConfig>,
    #[serde(default)]
    pub composition: CompositionConfig,
    #[serde(default)]
    pub risk: RiskConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyMetadata {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskConfig {
    #[serde(default = "default_max_position", alias = "max_position_sol")]
    pub max_position: f64,
    #[serde(default = "default_max_positions")]
    pub max_open_positions: u32,
    #[serde(default = "default_stop_loss")]
    pub stop_loss_pct: f64,
    #[serde(default = "default_take_profit")]
    pub take_profit_pct: f64,
}

fn default_max_position() -> f64 {
    1.0
}
fn default_max_positions() -> u32 {
    3
}
fn default_stop_loss() -> f64 {
    -15.0
}
fn default_take_profit() -> f64 {
    50.0
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            max_position: default_max_position(),
            max_open_positions: default_max_positions(),
            stop_loss_pct: default_stop_loss(),
            take_profit_pct: default_take_profit(),
        }
    }
}

impl Strategy {
    /// Parse a strategy from a TOML string.
    pub fn from_toml(toml_str: &str) -> Result<Self> {
        let strategy: Strategy = toml::from_str(toml_str)?;
        strategy.validate()?;
        Ok(strategy)
    }

    fn validate(&self) -> Result<()> {
        let enabled: Vec<_> = self.factors.iter().filter(|f| f.enabled).collect();
        if enabled.is_empty() {
            anyhow::bail!("strategy has no enabled factors");
        }
        if self.composition.require_primary {
            let has_primary = enabled.iter().any(|f| f.role == FactorRole::Primary);
            if !has_primary {
                anyhow::bail!("strategy requires at least one primary factor");
            }
        }
        Ok(())
    }

    /// Get enabled factor configs sorted by role processing order:
    /// Primary → Confirmation → Filter → Observer
    pub fn enabled_factors_ordered(&self) -> Vec<&FactorConfig> {
        let mut factors: Vec<&FactorConfig> = self.factors.iter().filter(|f| f.enabled).collect();
        factors.sort_by_key(|f| match f.role {
            FactorRole::Primary => 0,
            FactorRole::Confirmation => 1,
            FactorRole::Filter => 2,
            FactorRole::Observer => 3,
        });
        factors
    }
}
