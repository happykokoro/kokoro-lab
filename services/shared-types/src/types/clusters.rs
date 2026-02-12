use serde::{Deserialize, Serialize};

use super::swaps::SwapAction;
use super::tokens::{SOL_MINT, USDC_MINT, USDT_MINT};

/// A wallet cluster detected by graph-based Louvain community detection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletCluster {
    pub cluster_id: String,
    pub wallets: Vec<String>,
    pub hub_wallet: Option<String>,
    pub total_members: usize,
    pub total_volume_sol: f64,
    pub formation_timestamp: i64,
    pub last_activity: i64,
    pub coordination_score: f64,
    pub active_tokens: Vec<String>,
}

/// Signal generated from coordinated cluster activity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterSignal {
    pub cluster_id: String,
    pub action: SwapAction,
    pub token_mint: String,
    pub total_volume_sol: f64,
    pub participating_wallets: usize,
    pub coordination_score: f64,
    pub timestamp: i64,
}

/// Edge in the fund-flow graph: SOL transfer between two wallets
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundTransfer {
    pub from_wallet: String,
    pub to_wallet: String,
    pub amount_sol: f64,
    pub timestamp: i64,
    pub signature: String,
}

pub fn resolve_token_symbol(mint: &str) -> Option<String> {
    let symbol = match mint {
        SOL_MINT => "SOL",
        USDC_MINT => "USDC",
        USDT_MINT => "USDT",
        "mSoLzYCxHdYgdzU16g5QSh3i5K3z3KZK7ytfqcJm7So" => "mSOL",
        "J1toso1uCk3RLmjorhTtrVwY9HJ7X8V9yYac6Y7kGCPn" => "jitoSOL",
        "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263" => "BONK",
        "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN" => "JUP",
        "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm" => "WIF",
        "7GCihgDB8fe6KNjn2MYtkzZcRjQy3t9GHdC8uHYmW2hr" => "POPCAT",
        "7vfCXTUXx5WJV5JADk17DUJ4ksgau7utNKj4b963voxs" => "WETH",
        "HZ1JovNiVvGrGNiiYvEozEVgZ58xaU3RKwX8eACQBCt3" => "PYTH",
        "hntyVP6YFm1Hg25TN9WGLqM12b8TQmcknKrdu1oxWux" => "HNT",
        "rndrizKT3MK1iimdxRdWabcF7Zg7AR5T4nud4EkHBof" => "RNDR",
        "85VBFQZC9TZkfaptBWjvUw7YbZjy52A6mjtPGjstQAmQ" => "W",
        _ => return None,
    };
    Some(symbol.to_string())
}
