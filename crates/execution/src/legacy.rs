use factor_core::Direction;
use serde::{Deserialize, Serialize};

/// A trade decision ready for execution (legacy interface).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeDecision {
    pub token_mint: String,
    pub direction: Direction,
    pub amount_sol: f64,
    pub max_slippage_bps: u32,
    pub urgency: f64,
}

/// Result of a trade execution (legacy interface).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub success: bool,
    pub tx_signature: Option<String>,
    pub actual_price: f64,
    pub slippage_bps: u32,
    pub execution_time_ms: u64,
    pub error: Option<String>,
}

/// Legacy trait for execution adapters (paper vs live).
pub trait ExecutionAdapter: Send + Sync {
    fn execute_sync(&self, decision: &TradeDecision) -> anyhow::Result<ExecutionResult>;
}

/// Legacy paper trading adapter (for lab).
pub struct LegacyPaperExecutor;

impl LegacyPaperExecutor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LegacyPaperExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutionAdapter for LegacyPaperExecutor {
    fn execute_sync(&self, decision: &TradeDecision) -> anyhow::Result<ExecutionResult> {
        let slippage_bps = 10 + (decision.amount_sol * 10.0).min(40.0) as u32;

        Ok(ExecutionResult {
            success: true,
            tx_signature: Some(format!("paper-{}", chrono::Utc::now().timestamp_millis())),
            actual_price: 0.0,
            slippage_bps,
            execution_time_ms: 50,
            error: None,
        })
    }
}

// Keep the old name as a type alias for backward compatibility
pub type PaperExecutor = LegacyPaperExecutor;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_legacy_paper_executor() {
        let executor = PaperExecutor::new();
        let decision = TradeDecision {
            token_mint: "SOL".into(),
            direction: Direction::Buy,
            amount_sol: 1.0,
            max_slippage_bps: 100,
            urgency: 0.5,
        };

        let result = executor.execute_sync(&decision).unwrap();
        assert!(result.success);
        assert!(result.tx_signature.is_some());
        assert!(result.slippage_bps >= 10);
    }
}
