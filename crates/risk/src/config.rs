use serde::Deserialize;

/// Risk manager config (self-contained version of signal-engine's RiskConfig + AdaptiveRiskConfig).
#[derive(Debug, Clone, Deserialize)]
pub struct RiskManagerConfig {
    #[serde(default = "default_max_open_positions")]
    pub max_open_positions: usize,
    #[serde(default = "default_max_position_size", alias = "max_position_size_sol")]
    pub max_position_size: f64,
    #[serde(default = "default_denomination")]
    pub denomination: String,
    #[serde(default = "default_max_exposure")]
    pub max_exposure_per_token_pct: f64,
    #[serde(default = "default_max_trades_per_hour")]
    pub max_trades_per_hour: u32,
    #[serde(default = "default_risk_min_confidence")]
    pub min_confidence_override: f64,
    #[serde(default)]
    pub auto_execute: bool,
    #[serde(default = "default_approval_ttl")]
    pub approval_ttl_secs: i64,
    #[serde(default = "default_stop_loss")]
    pub stop_loss_pct: f64,
    #[serde(default = "default_take_profit")]
    pub take_profit_pct: f64,
    #[serde(default = "default_slippage")]
    pub slippage_tolerance_pct: f64,
    #[serde(default)]
    pub adaptive: AdaptiveRiskConfig,
    /// Per-asset-class (chain) risk limits. Key = chain identifier (e.g., "polygon").
    #[serde(default)]
    pub asset_class_limits: std::collections::HashMap<String, AssetClassLimit>,
}

impl Default for RiskManagerConfig {
    fn default() -> Self {
        Self {
            max_open_positions: default_max_open_positions(),
            max_position_size: default_max_position_size(),
            denomination: default_denomination(),
            max_exposure_per_token_pct: default_max_exposure(),
            max_trades_per_hour: default_max_trades_per_hour(),
            min_confidence_override: default_risk_min_confidence(),
            auto_execute: false,
            approval_ttl_secs: default_approval_ttl(),
            stop_loss_pct: default_stop_loss(),
            take_profit_pct: default_take_profit(),
            slippage_tolerance_pct: default_slippage(),
            adaptive: AdaptiveRiskConfig::default(),
            asset_class_limits: std::collections::HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AdaptiveRiskConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_min_stop_loss")]
    pub min_stop_loss_pct: f64,
    #[serde(default = "default_max_stop_loss")]
    pub max_stop_loss_pct: f64,
    #[serde(default = "default_min_take_profit")]
    pub min_take_profit_pct: f64,
    #[serde(default = "default_max_take_profit")]
    pub max_take_profit_pct: f64,
    #[serde(default = "default_drawdown_warning")]
    pub drawdown_warning_pct: f64,
    #[serde(default = "default_drawdown_critical")]
    pub drawdown_critical_pct: f64,
    #[serde(default = "default_drawdown_halt")]
    pub drawdown_halt_pct: f64,
    #[serde(default = "default_drawdown_restart")]
    pub drawdown_restart_pct: f64,
    #[serde(default = "default_baseline_vol")]
    pub baseline_volatility: f64,
}

impl Default for AdaptiveRiskConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_stop_loss_pct: -0.50,
            max_stop_loss_pct: -0.05,
            min_take_profit_pct: 0.10,
            max_take_profit_pct: 2.00,
            drawdown_warning_pct: -0.15,
            drawdown_critical_pct: -0.25,
            drawdown_halt_pct: -0.35,
            drawdown_restart_pct: -0.25,
            baseline_volatility: 0.03,
        }
    }
}

/// Per-asset-class risk limits. Keyed by chain identifier (e.g., "polygon", "solana").
#[derive(Debug, Clone, Deserialize)]
pub struct AssetClassLimit {
    /// Maximum notional size per position in the asset class denomination.
    #[serde(default = "default_asset_max_position")]
    pub max_position_size: f64,
    /// Maximum number of open positions for this asset class.
    #[serde(default = "default_asset_max_positions")]
    pub max_open_positions: usize,
    /// Maximum portfolio exposure percentage for this asset class (0.0 to 100.0).
    #[serde(default = "default_asset_max_exposure")]
    pub max_exposure_pct: f64,
}

fn default_asset_max_position() -> f64 {
    100.0
}
fn default_asset_max_positions() -> usize {
    5
}
fn default_asset_max_exposure() -> f64 {
    20.0
}

impl RiskManagerConfig {
    /// Validate that risk parameters are within safe bounds.
    /// Call this after deserialization to reject dangerous configs.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_position_size <= 0.0 || !self.max_position_size.is_finite() {
            return Err(format!(
                "max_position_size must be positive and finite, got {}",
                self.max_position_size
            ));
        }
        if self.max_position_size > 1_000_000.0 {
            return Err(format!(
                "max_position_size {} exceeds safety limit of 1,000,000",
                self.max_position_size
            ));
        }
        if self.max_open_positions == 0 || self.max_open_positions > 1000 {
            return Err(format!(
                "max_open_positions must be 1..=1000, got {}",
                self.max_open_positions
            ));
        }
        if self.stop_loss_pct >= 0.0 {
            return Err(format!(
                "stop_loss_pct must be negative, got {}",
                self.stop_loss_pct
            ));
        }
        if self.take_profit_pct <= 0.0 {
            return Err(format!(
                "take_profit_pct must be positive, got {}",
                self.take_profit_pct
            ));
        }
        if self.min_confidence_override < 0.0 || self.min_confidence_override > 1.0 {
            return Err(format!(
                "min_confidence_override must be 0.0..=1.0, got {}",
                self.min_confidence_override
            ));
        }
        if self.slippage_tolerance_pct <= 0.0 || !self.slippage_tolerance_pct.is_finite() {
            return Err(format!(
                "slippage_tolerance_pct must be positive and finite, got {}",
                self.slippage_tolerance_pct
            ));
        }
        if self.max_exposure_per_token_pct <= 0.0 || self.max_exposure_per_token_pct > 1.0 {
            return Err(format!(
                "max_exposure_per_token_pct must be 0.0..=1.0, got {}",
                self.max_exposure_per_token_pct
            ));
        }
        // Validate adaptive config if enabled
        if self.adaptive.enabled
            && self.adaptive.drawdown_halt_pct >= self.adaptive.drawdown_warning_pct
        {
            return Err(format!(
                "drawdown_halt_pct ({}) must be more negative than drawdown_warning_pct ({})",
                self.adaptive.drawdown_halt_pct, self.adaptive.drawdown_warning_pct
            ));
        }
        Ok(())
    }
}

fn default_denomination() -> String {
    "SOL".to_string()
}
fn default_true() -> bool {
    true
}
fn default_max_open_positions() -> usize {
    10
}
fn default_max_position_size() -> f64 {
    5.0
}
fn default_max_exposure() -> f64 {
    0.15
}
fn default_max_trades_per_hour() -> u32 {
    20
}
fn default_risk_min_confidence() -> f64 {
    0.5
}
fn default_approval_ttl() -> i64 {
    300
}
fn default_stop_loss() -> f64 {
    -0.15
}
fn default_take_profit() -> f64 {
    0.50
}
fn default_slippage() -> f64 {
    1.0
}
fn default_min_stop_loss() -> f64 {
    -0.50
}
fn default_max_stop_loss() -> f64 {
    -0.05
}
fn default_min_take_profit() -> f64 {
    0.10
}
fn default_max_take_profit() -> f64 {
    2.00
}
fn default_drawdown_warning() -> f64 {
    -0.15
}
fn default_drawdown_critical() -> f64 {
    -0.25
}
fn default_drawdown_halt() -> f64 {
    -0.35
}
fn default_drawdown_restart() -> f64 {
    -0.25
}
fn default_baseline_vol() -> f64 {
    0.03
}
