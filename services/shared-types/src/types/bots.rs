use serde::{Deserialize, Serialize};

use super::signals::SignalAction;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum BotType {
    Signal,
    Arbitrage,
    Liquidation,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ClusterBotStatus {
    Idle,
    Executing,
    Cooldown,
    Error,
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Opportunity {
    pub id: String,
    #[serde(rename = "type")]
    pub opportunity_type: BotType,
    pub token_mint: String,
    pub action: SignalAction,
    pub estimated_profit_sol: f64,
    pub estimated_impact_bps: u32,
    pub confidence: f64,
    pub urgency: f64,
    pub source: OpportunitySource,
    pub created_at: i64,
    pub expires_at: i64,
    pub status: OpportunityStatus,
    pub assigned_bot_id: Option<String>,
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum OpportunitySource {
    Signal {
        signal_id: String,
    },
    Arbitrage {
        buy_dex: String,
        sell_dex: String,
        spread_bps: u32,
        #[serde(default)]
        optimal_trade_size_sol: Option<f64>,
    },
    Liquidation {
        protocol: String,
        position_id: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OpportunityStatus {
    Detected,
    Assigned,
    Executing,
    Completed,
    Failed,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub opportunity_id: String,
    pub bot_id: String,
    pub user_id: String,
    pub success: bool,
    pub tx_signature: Option<String>,
    pub actual_profit_sol: f64,
    pub slippage_bps: u32,
    pub execution_time_ms: u64,
    pub error: Option<String>,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotInstance {
    pub bot_id: String,
    pub user_id: String,
    pub bot_type: BotType,
    pub status: ClusterBotStatus,
    pub keypair_index: u32,
    pub capital_sol: f64,
    pub active_opportunity: Option<String>,
    pub total_executions: u64,
    pub total_profit_sol: f64,
    pub last_heartbeat: i64,
    pub started_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotHeartbeat {
    pub bot_id: String,
    pub user_id: String,
    pub status: ClusterBotStatus,
    pub capital_sol: f64,
    pub active_opportunity: Option<String>,
    pub timestamp: i64,
}
