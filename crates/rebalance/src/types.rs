use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct AllocationTarget {
    pub token_mint: String,
    pub symbol: Option<String>,
    pub target_pct: f64, // 0.0 - 1.0
    pub band_pct: f64,   // rebalancing band (default 0.05)
    pub max_pct: f64,    // hard cap
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct DriftEntry {
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub target_pct: f64,
    pub current_pct: f64,
    pub drift_pct: f64,      // current - target (positive = overweight)
    pub sol_over_under: f64, // positive = overweight in SOL terms
    pub exceeds_band: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct DriftAnalysis {
    pub entries: Vec<DriftEntry>,
    pub total_portfolio_sol: f64,
    pub max_drift_pct: f64,
    pub mean_drift_pct: f64,
    pub needs_rebalance: bool,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[typeshare::typeshare]
pub enum TradeAction {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct RebalanceTrade {
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub action: TradeAction,
    pub amount_sol: f64,
    pub estimated_slippage_bps: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct TradePlan {
    pub trades: Vec<RebalanceTrade>,
    pub total_slippage_cost_sol: f64,
    pub drift_before: f64,
    pub drift_after_estimate: f64,
    pub skipped_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[typeshare::typeshare]
pub struct RebalanceConfig {
    pub enabled: bool,
    pub check_interval_secs: u64,
    pub band_pct: f64,
    pub min_trade_sol: f64,
    pub max_slippage_bps: f64,
    pub targets: Vec<AllocationTarget>,
}

impl Default for RebalanceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            check_interval_secs: 300,
            band_pct: 0.05,
            min_trade_sol: 0.1,
            max_slippage_bps: 100.0,
            targets: Vec::new(),
        }
    }
}

/// Represents a current holding for drift calculation
#[derive(Debug, Clone)]
pub struct CurrentHolding {
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub value_sol: f64,
    pub liquidity_depth_sol: Option<f64>, // available liquidity for slippage estimation
}
