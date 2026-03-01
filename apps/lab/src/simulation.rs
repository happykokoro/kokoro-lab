use factor_core::Direction;
use serde::{Deserialize, Serialize};
use tracing::info;

/// Paper trading mode: full pipeline but execution writes to event-store only.
/// Same code path as live trading — only the execution adapter differs.

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperTrade {
    pub trade_id: String,
    pub token_mint: String,
    pub direction: Direction,
    pub amount_sol: f64,
    pub price_at_execution: f64,
    pub simulated_slippage_bps: u32,
    pub timestamp: i64,
}

pub struct PaperExecutor;

impl PaperExecutor {
    pub fn new() -> Self {
        Self
    }

    /// Simulate trade execution. Applies synthetic slippage.
    pub fn execute(
        &self,
        token_mint: &str,
        direction: Direction,
        amount_sol: f64,
        current_price: f64,
    ) -> PaperTrade {
        // Simulate 10-50 bps slippage
        let slippage_bps = 10 + (amount_sol * 10.0).min(40.0) as u32;
        let slippage_pct = slippage_bps as f64 / 10_000.0;

        let executed_price = match direction {
            Direction::Buy => current_price * (1.0 + slippage_pct),
            Direction::Sell => current_price * (1.0 - slippage_pct),
            Direction::Hold => current_price,
        };

        let trade = PaperTrade {
            trade_id: uuid::Uuid::new_v4().to_string(),
            token_mint: token_mint.to_string(),
            direction,
            amount_sol,
            price_at_execution: executed_price,
            simulated_slippage_bps: slippage_bps,
            timestamp: chrono::Utc::now().timestamp(),
        };

        info!(
            token = token_mint,
            direction = ?direction,
            amount = amount_sol,
            price = executed_price,
            slippage = slippage_bps,
            "paper trade executed"
        );

        trade
    }
}

impl Default for PaperExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paper_executor_buy_slippage() {
        let executor = PaperExecutor::new();
        let trade = executor.execute("SOL", Direction::Buy, 1.0, 100.0);
        assert!(trade.price_at_execution > 100.0); // Buy slippage is adverse
        assert!(trade.simulated_slippage_bps >= 10);
    }

    #[test]
    fn test_paper_executor_sell_slippage() {
        let executor = PaperExecutor::new();
        let trade = executor.execute("SOL", Direction::Sell, 1.0, 100.0);
        assert!(trade.price_at_execution < 100.0); // Sell slippage is adverse
    }

    #[test]
    fn test_paper_executor_larger_trade_more_slippage() {
        let executor = PaperExecutor::new();
        let small = executor.execute("SOL", Direction::Buy, 0.1, 100.0);
        let large = executor.execute("SOL", Direction::Buy, 5.0, 100.0);
        assert!(large.simulated_slippage_bps >= small.simulated_slippage_bps);
    }
}
