use factor_core::Direction;
use serde::{Deserialize, Serialize};

// === Denomination Types ===

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DenominationUnit {
    #[default]
    Sol,
    Usd,
    Eth,
    Shares,
    Custom(String),
}

impl DenominationUnit {
    pub fn symbol(&self) -> &str {
        match self {
            DenominationUnit::Sol => "SOL",
            DenominationUnit::Usd => "USD",
            DenominationUnit::Eth => "ETH",
            DenominationUnit::Shares => "SHARES",
            DenominationUnit::Custom(s) => s.as_str(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Amount {
    pub value: f64,
    #[serde(default)]
    pub denomination: DenominationUnit,
}

impl Amount {
    pub fn sol(value: f64) -> Self {
        Self {
            value,
            denomination: DenominationUnit::Sol,
        }
    }
    pub fn usd(value: f64) -> Self {
        Self {
            value,
            denomination: DenominationUnit::Usd,
        }
    }
    pub fn eth(value: f64) -> Self {
        Self {
            value,
            denomination: DenominationUnit::Eth,
        }
    }
    pub fn shares(value: f64) -> Self {
        Self {
            value,
            denomination: DenominationUnit::Shares,
        }
    }
}

impl Default for Amount {
    fn default() -> Self {
        Self::sol(0.0)
    }
}

// === Cost Estimation ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CostUnit {
    Bps,
    NativeUnits,
    Usd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostComponent {
    pub name: String,
    pub value: f64,
    pub unit: CostUnit,
}

pub trait CostEstimate: Send + Sync {
    fn total_bps(&self) -> f64;
    fn fixed_cost_native(&self) -> f64 {
        0.0
    }
    fn denomination(&self) -> DenominationUnit {
        DenominationUnit::Sol
    }
    fn components(&self) -> Vec<CostComponent> {
        vec![]
    }
}

/// Context available during execution pipeline evaluation.
#[derive(Debug, Clone)]
pub struct ExecutionContext {
    pub market_regime: String,
    pub volatility: f64,
    pub portfolio_heat: f64,
    pub open_positions: usize,
    pub max_open_positions: usize,
    pub cost_model: CostModel,
}

/// Per-token fee structure for cost estimation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostModel {
    /// DEX pool fee in basis points (e.g., 30 for Raydium).
    pub dex_fee_bps: f64,
    /// Jito tip in lamports for MEV protection.
    pub jito_tip_lamports: u64,
    /// Solana priority fee in lamports.
    pub priority_fee_lamports: u64,
    /// Estimated slippage in basis points.
    pub estimated_slippage_bps: f64,
}

impl Default for CostModel {
    fn default() -> Self {
        Self {
            dex_fee_bps: 30.0,
            jito_tip_lamports: 10_000,
            priority_fee_lamports: 5_000,
            estimated_slippage_bps: 30.0,
        }
    }
}

impl CostModel {
    /// Total estimated cost in basis points (fee + slippage, excluding tip).
    pub fn total_bps(&self) -> f64 {
        self.dex_fee_bps + self.estimated_slippage_bps
    }
}

impl CostEstimate for CostModel {
    fn total_bps(&self) -> f64 {
        self.total_bps()
    }
    fn fixed_cost_native(&self) -> f64 {
        (self.jito_tip_lamports + self.priority_fee_lamports) as f64 / 1_000_000_000.0
    }
    fn components(&self) -> Vec<CostComponent> {
        vec![
            CostComponent {
                name: "dex_fee".into(),
                value: self.dex_fee_bps,
                unit: CostUnit::Bps,
            },
            CostComponent {
                name: "slippage".into(),
                value: self.estimated_slippage_bps,
                unit: CostUnit::Bps,
            },
            CostComponent {
                name: "jito_tip".into(),
                value: self.jito_tip_lamports as f64,
                unit: CostUnit::NativeUnits,
            },
            CostComponent {
                name: "priority_fee".into(),
                value: self.priority_fee_lamports as f64,
                unit: CostUnit::NativeUnits,
            },
        ]
    }
}

/// Output of OrderSizer.
#[derive(Debug, Clone)]
pub struct SizeResult {
    pub amount: Amount,
    pub reasoning: String,
}

impl SizeResult {
    pub fn amount_sol(&self) -> f64 {
        self.amount.value
    }
}

/// Output of SlippageEstimator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlippageEstimate {
    pub estimated_bps: f64,
    pub confidence: f64,
    pub model: String,
}

/// Output of ProfitabilityFilter.
#[derive(Debug, Clone)]
pub struct ProfitabilityResult {
    pub is_profitable: bool,
    pub expected_profit_bps: f64,
    pub total_cost_bps: f64,
    pub reasoning: String,
}

/// A fully validated order ready for submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedOrder {
    pub order_id: String,
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub direction: Direction,
    #[serde(alias = "sized_amount_sol")]
    pub amount: Amount,
    pub price_at_signal: f64,
    pub confidence: f64,
    pub estimated_slippage_bps: f64,
    pub estimated_total_cost_bps: f64,
    pub profitability_margin_bps: f64,
    pub max_slippage_bps: u32,
    pub urgency: f64,
    pub execution_backend: String,
    pub signal_id: String,
    pub contributing_factors: Vec<String>,
    /// Chain identifier (e.g., "solana", "ethereum"). None = default chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<String>,
}

impl ValidatedOrder {
    pub fn sized_amount_sol(&self) -> f64 {
        self.amount.value
    }
}

/// Result from an execution backend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendExecutionResult {
    pub success: bool,
    pub tx_signature: Option<String>,
    pub fill_price: Option<f64>,
    pub actual_slippage_bps: Option<f64>,
    pub execution_time_ms: u64,
    pub error: Option<String>,
}

/// Post-trade validation report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostTradeReport {
    pub intended_price: f64,
    pub actual_price: Option<f64>,
    pub slippage_bps: f64,
    pub total_cost_bps: f64,
    pub fill_quality: f64,
    pub latency_ms: u64,
}

/// Execution attribution for tracking execution quality over time.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecutionAttribution {
    pub total_executions: u64,
    pub avg_slippage_bps: f64,
    pub avg_fill_quality: f64,
    pub avg_latency_ms: f64,
    pub total_cost_bps: f64,
    pub cost_adjusted_pnl: f64,
    // Running sums for incremental averaging
    #[serde(skip)]
    sum_slippage_bps: f64,
    #[serde(skip)]
    sum_fill_quality: f64,
    #[serde(skip)]
    sum_latency_ms: f64,
}

impl ExecutionAttribution {
    pub fn record(&mut self, report: &PostTradeReport) {
        self.total_executions += 1;
        self.sum_slippage_bps += report.slippage_bps;
        self.sum_fill_quality += report.fill_quality;
        self.sum_latency_ms += report.latency_ms as f64;
        self.total_cost_bps += report.total_cost_bps;

        self.avg_slippage_bps = self.sum_slippage_bps / self.total_executions as f64;
        self.avg_fill_quality = self.sum_fill_quality / self.total_executions as f64;
        self.avg_latency_ms = self.sum_latency_ms / self.total_executions as f64;
    }
}

/// Full execution pipeline event for observability.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionPipelineEvent {
    pub signal_id: String,
    pub stage: String,
    pub status: StageStatus,
    pub timestamp: i64,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StageStatus {
    Passed,
    Blocked,
    Pending,
    Failed,
}

/// Execution history entry for the order history table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionHistoryEntry {
    pub order_id: String,
    pub timestamp: i64,
    pub token_mint: String,
    pub direction: Direction,
    pub intended_price: f64,
    pub fill_price: Option<f64>,
    pub slippage_bps: f64,
    pub total_cost_bps: f64,
    pub fill_quality: f64,
    pub latency_ms: u64,
    pub tx_signature: Option<String>,
    pub status: ExecutionStatus,
    #[serde(alias = "sized_amount_sol")]
    pub amount: Amount,
    pub backend: String,
}

impl ExecutionHistoryEntry {
    pub fn sized_amount_sol(&self) -> f64 {
        self.amount.value
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionStatus {
    Filled,
    Failed,
    Cancelled,
    Rejected,
}
