use serde::{Deserialize, Serialize};

/// A single on-chain transaction for analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub signature: String,
    pub from: String,
    pub to: String,
    pub token_mint: String,
    pub amount: f64,
    pub value_usd: f64,
    pub tx_type: TxType,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TxType {
    Transfer,
    Swap,
    AddLiquidity,
    RemoveLiquidity,
    Stake,
    Unstake,
}

/// Profile of a tracked wallet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletProfile {
    pub address: String,
    pub label: Option<String>,
    pub tags: Vec<String>,
    pub total_volume_usd: f64,
    pub trade_count: u32,
    pub win_rate: f64,
    pub avg_trade_size_usd: f64,
    pub first_seen: i64,
    pub last_active: i64,
    pub net_pnl_usd: f64,
    pub top_tokens: Vec<String>,
}

/// A whale alert event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhaleAlert {
    pub id: String,
    pub wallet: String,
    pub token_mint: String,
    pub token_symbol: String,
    pub amount: f64,
    pub value_usd: f64,
    pub direction: FlowDirection,
    pub tx_signature: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlowDirection {
    Inflow,
    Outflow,
}

/// Net token flow data for a specific token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenFlow {
    pub token_mint: String,
    pub token_symbol: String,
    pub inflow_usd: f64,
    pub outflow_usd: f64,
    pub net_flow_usd: f64,
    pub exchange_inflow_usd: f64,
    pub exchange_outflow_usd: f64,
    pub dex_volume_usd: f64,
    pub unique_wallets: u32,
    pub period_start: i64,
    pub period_end: i64,
}

/// A detected wallet cluster (coordinated wallets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletCluster {
    pub cluster_id: String,
    pub wallets: Vec<String>,
    pub coordination_score: f64,
    pub total_volume_usd: f64,
    pub shared_tokens: Vec<String>,
    pub detected_at: i64,
}

/// Smart money signal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmartMoneySignal {
    pub wallet: String,
    pub token_mint: String,
    pub token_symbol: String,
    pub action: SmartMoneyAction,
    pub amount_usd: f64,
    pub wallet_win_rate: f64,
    pub confidence: f64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmartMoneyAction {
    Accumulating,
    Distributing,
    NewPosition,
    ExitPosition,
}
