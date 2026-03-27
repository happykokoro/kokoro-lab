use serde::{Deserialize, Serialize};

/// Aggregated context for copilot analysis.
///
/// Built by the app layer from various data sources before
/// passing to copilot analysis functions. No real data or secrets —
/// only anonymized/aggregated metrics.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CopilotContext {
    /// Active factor names and their recent performance
    pub factor_summary: Vec<FactorSummary>,
    /// Recent trade statistics
    pub trade_stats: TradeStats,
    /// Current risk state
    pub risk_state: RiskState,
    /// Current market regime
    pub market_regime: String,
    /// Active strategy name
    pub strategy_name: String,
    /// Recent signal count by direction
    pub signal_counts: SignalCounts,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FactorSummary {
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub win_rate: f64,
    pub signal_count: u32,
    pub avg_confidence: f64,
    pub pnl_contribution: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TradeStats {
    pub total_trades: u32,
    pub winning_trades: u32,
    pub losing_trades: u32,
    pub win_rate: f64,
    pub avg_profit: f64,
    pub avg_loss: f64,
    pub sharpe_ratio: f64,
    pub max_drawdown: f64,
    pub total_pnl: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RiskState {
    pub portfolio_heat: f64,
    pub current_drawdown: f64,
    pub open_positions: u32,
    pub circuit_breaker_active: bool,
    pub regime: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SignalCounts {
    pub buy: u32,
    pub sell: u32,
    pub hold: u32,
    pub vetoed: u32,
    pub risk_rejected: u32,
}
