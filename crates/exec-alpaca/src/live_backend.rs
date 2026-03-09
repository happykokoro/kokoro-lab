use async_trait::async_trait;
use execution::traits::ExecutionBackend;
use execution::types::{BackendExecutionResult, ValidatedOrder};

#[derive(Default)]
pub struct AlpacaLiveBackend;

impl AlpacaLiveBackend {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl ExecutionBackend for AlpacaLiveBackend {
    async fn execute(&self, _order: &ValidatedOrder) -> BackendExecutionResult {
        BackendExecutionResult {
            success: false,
            tx_signature: None,
            fill_price: None,
            actual_slippage_bps: None,
            execution_time_ms: 0,
            error: Some("Alpaca live backend not configured".to_string()),
        }
    }

    async fn cancel(&self, _order_id: &str) -> bool {
        false
    }

    fn name(&self) -> &str {
        "alpaca-live"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use execution::types::{Amount, ValidatedOrder};

    fn make_test_order() -> ValidatedOrder {
        ValidatedOrder {
            order_id: "test-live-001".to_string(),
            token_mint: "AAPL".to_string(),
            token_symbol: Some("AAPL".to_string()),
            direction: factor_core::Direction::Buy,
            amount: Amount::shares(10.0),
            price_at_signal: 150.0,
            confidence: 0.85,
            estimated_slippage_bps: 5.0,
            estimated_total_cost_bps: 10.0,
            profitability_margin_bps: 50.0,
            max_slippage_bps: 50,
            urgency: 0.5,
            execution_backend: "alpaca-live".to_string(),
            signal_id: "sig-eq-001".to_string(),
            contributing_factors: vec!["equity-momentum".to_string()],
            chain: Some("alpaca".to_string()),
        }
    }

    #[tokio::test]
    async fn test_live_backend_stubs() {
        let backend = AlpacaLiveBackend::new();

        // execute returns error (not configured)
        let order = make_test_order();
        let result = backend.execute(&order).await;
        assert!(!result.success);
        assert!(result.error.is_some());
        assert!(result.error.unwrap().contains("not configured"));

        // cancel always returns false
        assert!(!backend.cancel("any-order").await);

        // name is correct
        assert_eq!(backend.name(), "alpaca-live");
    }
}
