use serde::{Deserialize, Serialize};

use shared_types::types::TradingSignal;

// ──────────────────────────────────────────────────────────────────
//  Market regime (independent of AI module)
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum MarketRegime {
    Trending,
    Ranging,
    Volatile,
    #[default]
    Unknown,
}

// ──────────────────────────────────────────────────────────────────
//  MarketContext -- runtime context for adaptive risk decisions
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct MarketContext {
    pub regime: MarketRegime,
    pub regime_confidence: f64,
    pub volatility: f64,
    pub trend_score: f64,
    pub price_std: f64,
    pub trending_probability: f64,
    pub portfolio_drawdown: f64,
    pub portfolio_heat: f64,
}

impl Default for MarketContext {
    fn default() -> Self {
        Self {
            regime: MarketRegime::Unknown,
            regime_confidence: 0.0,
            volatility: 0.03,
            trend_score: 0.0,
            price_std: 0.0,
            trending_probability: 0.5,
            portfolio_drawdown: 0.0,
            portfolio_heat: 0.0,
        }
    }
}

// ──────────────────────────────────────────────────────────────────
//  Signal status & checked signal
// ──────────────────────────────────────────────────────────────────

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
    #[serde(default)]
    pub adjusted_stop_loss: f64,
    #[serde(default)]
    pub adjusted_take_profit: f64,
    #[serde(default, alias = "adjusted_amount_sol")]
    pub adjusted_amount: f64,
    #[serde(default)]
    pub regime_at_signal: MarketRegime,
    #[serde(default)]
    pub drawdown_at_signal: f64,
}

#[derive(Debug)]
pub enum RiskVerdict {
    AutoExecute(TradingSignal),
    QueueForApproval(RiskCheckedSignal),
    Rejected(String),
}
