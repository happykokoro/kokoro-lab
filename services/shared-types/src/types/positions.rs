use serde::{Deserialize, Serialize};

use super::signals::TradingSignal;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub id: String,
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub entry_price: f64,
    pub current_price: f64,
    pub amount_sol: f64,
    pub token_amount: f64,
    pub entry_timestamp: i64,
    pub source_signal_id: String,
    pub source_wallet: String,
    pub status: PositionStatus,
    pub pnl_sol: f64,
    pub pnl_pct: f64,
    pub stop_loss_pct: f64,
    pub take_profit_pct: f64,
    pub close_reason: Option<String>,
    pub closed_at: Option<i64>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub stop_loss_breach_start: Option<i64>,
    #[serde(default)]
    pub take_profit_breach_start: Option<i64>,
    #[serde(default)]
    pub contributing_factors: Option<Vec<String>>,
    // Execution tracking fields
    #[serde(default)]
    pub intended_price: Option<f64>,
    #[serde(default)]
    pub fill_price: Option<f64>,
    #[serde(default)]
    pub execution_slippage_bps: Option<f64>,
    #[serde(default)]
    pub execution_cost_bps: Option<f64>,
    #[serde(default)]
    pub execution_latency_ms: Option<u64>,
    #[serde(default)]
    pub tx_signature: Option<String>,
    #[serde(default)]
    pub execution_backend: Option<String>,
    #[serde(default)]
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum PositionStatus {
    Open,
    Closed,
    StoppedOut,
    TookProfit,
}

impl std::fmt::Display for PositionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PositionStatus::Open => write!(f, "Open"),
            PositionStatus::Closed => write!(f, "Closed"),
            PositionStatus::StoppedOut => write!(f, "StoppedOut"),
            PositionStatus::TookProfit => write!(f, "TookProfit"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioSummary {
    pub open_positions: usize,
    pub closed_positions: usize,
    pub total_deployed_sol: f64,
    pub total_realized_pnl: f64,
    pub total_unrealized_pnl: f64,
    pub best_trade_pnl_pct: f64,
    pub worst_trade_pnl_pct: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SignalStatus {
    Approved,
    PendingApproval,
    Rejected,
    ManuallyRejected,
    Executed,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskCheckedSignal {
    pub signal: TradingSignal,
    pub status: SignalStatus,
    pub reject_reason: Option<String>,
    pub checked_at: i64,
    pub expires_at: i64,
}
