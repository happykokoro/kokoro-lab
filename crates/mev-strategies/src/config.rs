use serde::{Deserialize, Serialize};

/// Top-level MEV strategy configuration (TOML-serializable).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MevStrategyConfig {
    #[serde(default)]
    pub arb: ArbConfig,
    #[serde(default)]
    pub liquidation: LiquidationConfig,
    #[serde(default)]
    pub jit_liquidity: JitLiquidityConfig,
    #[serde(default)]
    pub sandwich: SandwichConfig,
    #[serde(default)]
    pub risk: MevRiskConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArbConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Minimum spread in bps to consider an arb opportunity
    #[serde(default = "default_min_spread_bps")]
    pub min_spread_bps: u32,
    /// Maximum trade size in SOL
    #[serde(default = "default_max_trade_size")]
    pub max_trade_size_sol: f64,
    /// Trade sizes to evaluate for optimal sizing
    #[serde(default = "default_trade_sizes")]
    pub trade_sizes_sol: Vec<f64>,
    /// Estimated gas cost per leg in SOL
    #[serde(default = "default_gas_cost")]
    pub gas_cost_per_leg_sol: f64,
    /// Jito tip as percentage of expected profit
    #[serde(default = "default_jito_tip_pct")]
    pub jito_tip_pct: f64,
    /// Slippage buffer in bps added on top of estimated slippage
    #[serde(default = "default_slippage_buffer")]
    pub slippage_buffer_bps: u32,
    /// Pool allowlist (empty = all pools)
    #[serde(default)]
    pub pool_allowlist: Vec<String>,
    /// DEX allowlist (empty = all DEXes)
    #[serde(default)]
    pub dex_allowlist: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_min_spread_bps() -> u32 {
    50
}
fn default_max_trade_size() -> f64 {
    10.0
}
fn default_trade_sizes() -> Vec<f64> {
    vec![0.5, 1.0, 2.0, 5.0]
}
fn default_gas_cost() -> f64 {
    0.000005
}
fn default_jito_tip_pct() -> f64 {
    0.50
}
fn default_slippage_buffer() -> u32 {
    10
}

impl Default for ArbConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_spread_bps: 50,
            max_trade_size_sol: 10.0,
            trade_sizes_sol: vec![0.5, 1.0, 2.0, 5.0],
            gas_cost_per_leg_sol: 0.000005,
            jito_tip_pct: 0.50,
            slippage_buffer_bps: 10,
            pool_allowlist: vec![],
            dex_allowlist: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiquidationConfig {
    pub enabled: bool,
    /// Health factor threshold below which to attempt liquidation
    pub health_factor_threshold: f64,
    /// Minimum profit in SOL to bother with liquidation
    pub min_profit_sol: f64,
    /// Protocols to monitor (empty = all)
    pub protocols: Vec<String>,
    /// Gas cost estimate for liquidation tx in SOL
    pub gas_cost_sol: f64,
}

impl Default for LiquidationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            health_factor_threshold: 1.0,
            min_profit_sol: 0.01,
            protocols: vec![],
            gas_cost_sol: 0.00001,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JitLiquidityConfig {
    pub enabled: bool,
    /// Minimum swap size (SOL) to consider providing JIT liquidity for
    pub min_swap_size_sol: f64,
    /// Tick range width for concentrated liquidity provision
    pub tick_range: u32,
    /// Minimum expected fee capture in SOL
    pub min_fee_capture_sol: f64,
    /// Maximum capital to deploy for JIT in SOL
    pub max_capital_sol: f64,
}

impl Default for JitLiquidityConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            min_swap_size_sol: 10.0,
            tick_range: 100,
            min_fee_capture_sol: 0.001,
            max_capital_sol: 50.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandwichConfig {
    pub enabled: bool,
    /// Minimum sandwich profit threshold to flag (in SOL)
    pub min_profit_threshold_sol: f64,
    /// Maximum slippage tolerance of the victim tx to consider it vulnerable
    pub max_victim_slippage_bps: u32,
}

impl Default for SandwichConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_profit_threshold_sol: 0.01,
            max_victim_slippage_bps: 300,
        }
    }
}

/// Risk limits applied across all MEV strategies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MevRiskConfig {
    /// Maximum total capital deployed across all MEV strategies (SOL)
    pub max_total_capital_sol: f64,
    /// Maximum daily loss before circuit breaker triggers (SOL)
    pub daily_loss_limit_sol: f64,
    /// Maximum number of concurrent opportunities to execute
    pub max_concurrent_executions: u32,
    /// Circuit breaker: pause after N consecutive failures
    pub circuit_breaker_failures: u32,
}

impl Default for MevRiskConfig {
    fn default() -> Self {
        Self {
            max_total_capital_sol: 100.0,
            daily_loss_limit_sol: 5.0,
            max_concurrent_executions: 3,
            circuit_breaker_failures: 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_serializes_to_toml() {
        let config = MevStrategyConfig::default();
        let toml_str = toml::to_string_pretty(&config).unwrap();
        assert!(toml_str.contains("min_spread_bps"));
        assert!(toml_str.contains("health_factor_threshold"));
        assert!(toml_str.contains("daily_loss_limit_sol"));
    }

    #[test]
    fn config_roundtrip() {
        let config = MevStrategyConfig::default();
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: MevStrategyConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.arb.min_spread_bps, config.arb.min_spread_bps);
        assert_eq!(
            parsed.liquidation.health_factor_threshold,
            config.liquidation.health_factor_threshold
        );
        assert_eq!(
            parsed.risk.daily_loss_limit_sol,
            config.risk.daily_loss_limit_sol
        );
    }

    #[test]
    fn config_deserializes_partial() {
        let toml_str = r#"
[arb]
enabled = true
min_spread_bps = 100
"#;
        let config: MevStrategyConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.arb.min_spread_bps, 100);
        // Other fields should have defaults
        assert_eq!(config.arb.max_trade_size_sol, 10.0);
        assert!(config.liquidation.enabled);
    }
}
