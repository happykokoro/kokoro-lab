use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedWallet {
    pub address: String,
    pub nickname: String,
    pub enabled: bool,
    #[serde(default)]
    pub total_swaps_detected: u64,
    #[serde(default)]
    pub last_activity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletMetricsData {
    pub address: String,
    pub nickname: String,
    pub total_signals: u64,
    pub buy_signals: u64,
    pub sell_signals: u64,
    pub signals_approved: u64,
    pub signals_rejected: u64,
    pub trades_executed: u64,
    pub profitable_trades: u64,
    pub total_pnl_sol: f64,
    pub win_rate: f64,
    pub avg_confidence: f64,
    pub last_signal_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMetricsSnapshot {
    pub total_events_received: u64,
    pub total_swaps_detected: u64,
    pub total_signals_generated: u64,
    pub total_signals_approved: u64,
    pub total_signals_rejected: u64,
    pub total_signals_expired: u64,
    pub total_trades_executed: u64,
    pub total_parse_errors: u64,
}
