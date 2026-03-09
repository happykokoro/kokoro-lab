use serde::{Deserialize, Serialize};

/// Pre-fetched market context passed to MEV strategies.
/// All data is gathered externally (no I/O in strategies).
#[derive(Debug, Clone)]
pub struct MevContext {
    /// Current prices per token per DEX: (token_mint, dex_name, price)
    pub prices: Vec<PriceQuote>,
    /// AMM pool states (liquidity, tick data, fee tiers)
    pub pools: Vec<PoolState>,
    /// Lending protocol positions that may be liquidatable
    pub lending_positions: Vec<LendingPosition>,
    /// Pending/mempool transactions (for sandwich detection)
    pub pending_txs: Vec<PendingTransaction>,
    /// Current timestamp (unix seconds)
    pub timestamp: i64,
    /// Current slot (Solana) or block number (EVM)
    pub slot: u64,
    /// Current SOL price in USD (used for USD→SOL conversions in strategies)
    pub sol_price_usd: f64,
}

impl Default for MevContext {
    fn default() -> Self {
        Self {
            prices: Vec::new(),
            pools: Vec::new(),
            lending_positions: Vec::new(),
            pending_txs: Vec::new(),
            timestamp: 0,
            slot: 0,
            sol_price_usd: 100.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceQuote {
    pub token_mint: String,
    pub token_symbol: String,
    pub dex: String,
    pub price: f64,
    pub liquidity_sol: f64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolState {
    pub pool_address: String,
    pub dex: String,
    pub token_a_mint: String,
    pub token_b_mint: String,
    pub token_a_reserve: f64,
    pub token_b_reserve: f64,
    pub fee_rate_bps: u32,
    /// For concentrated liquidity: tick data as (tick_index, liquidity)
    pub tick_data: Vec<(i32, f64)>,
    pub current_tick: i32,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LendingPosition {
    pub protocol: String,
    pub borrower: String,
    pub collateral_mint: String,
    pub collateral_amount: f64,
    pub collateral_value_usd: f64,
    pub debt_mint: String,
    pub debt_amount: f64,
    pub debt_value_usd: f64,
    /// Current health factor (< 1.0 = liquidatable)
    pub health_factor: f64,
    /// Liquidation bonus in bps (e.g., 500 = 5%)
    pub liquidation_bonus_bps: u32,
    /// Max fraction of debt that can be liquidated (e.g., 0.5)
    pub close_factor: f64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingTransaction {
    pub signature: String,
    pub from: String,
    pub program_id: String,
    /// Decoded swap instruction data (if applicable)
    pub swap_data: Option<SwapInstruction>,
    pub priority_fee_lamports: u64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapInstruction {
    pub input_mint: String,
    pub output_mint: String,
    pub amount_in: u64,
    pub min_amount_out: u64,
    pub dex: String,
    pub pool_address: String,
}

/// A detected MEV opportunity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MevOpportunity {
    pub id: String,
    pub strategy: String,
    pub opportunity_type: MevOpportunityType,
    /// Expected gross profit in SOL
    pub expected_profit_sol: f64,
    /// Estimated costs (gas, priority fees, Jito tip) in SOL
    pub estimated_cost_sol: f64,
    /// Net profit = expected_profit - estimated_cost
    pub net_profit_sol: f64,
    /// Required capital in SOL
    pub required_capital_sol: f64,
    /// Urgency: 0.0 (low) to 1.0 (must act immediately)
    pub urgency: f64,
    /// Confidence: 0.0 to 1.0
    pub confidence: f64,
    /// Strategy-specific metadata
    pub metadata: serde_json::Value,
    pub detected_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MevOpportunityType {
    CrossDexArbitrage,
    Liquidation,
    JitLiquidity,
    SandwichDetection,
}

impl std::fmt::Display for MevOpportunityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CrossDexArbitrage => write!(f, "cross-dex-arb"),
            Self::Liquidation => write!(f, "liquidation"),
            Self::JitLiquidity => write!(f, "jit-liquidity"),
            Self::SandwichDetection => write!(f, "sandwich-detection"),
        }
    }
}
