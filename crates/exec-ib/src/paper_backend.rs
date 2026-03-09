use async_trait::async_trait;
use execution::traits::ExecutionBackend;
use execution::types::{BackendExecutionResult, ValidatedOrder};
use tracing::info;

use crate::types::IbConfig;

/// IB paper trading backend — simulates fills using mid-price + configurable slippage.
/// Does not connect to IB Gateway; use for research and testing.
pub struct IbPaperBackend {
    slippage_bps: f64,
    fill_rate: f64,
    latency_ms: u64,
}

impl IbPaperBackend {
    pub fn new(config: &IbConfig) -> Self {
        Self {
            slippage_bps: config.paper_slippage_bps,
            fill_rate: config.paper_fill_rate,
            latency_ms: 30,
        }
    }

    pub fn with_params(slippage_bps: f64, fill_rate: f64, latency_ms: u64) -> Self {
        Self {
            slippage_bps,
            fill_rate,
            latency_ms,
        }
    }
}

impl Default for IbPaperBackend {
    fn default() -> Self {
        Self {
            slippage_bps: 5.0,
            fill_rate: 0.98,
            latency_ms: 30,
        }
    }
}

#[async_trait]
impl ExecutionBackend for IbPaperBackend {
    async fn execute(&self, order: &ValidatedOrder) -> BackendExecutionResult {
        tokio::time::sleep(std::time::Duration::from_millis(self.latency_ms)).await;

        let should_fill = rand::random::<f64>() < self.fill_rate;

        if should_fill {
            let slippage_mult = 1.0 + (self.slippage_bps / 10_000.0);
            let fill_price = match order.direction {
                factor_core::Direction::Buy => order.price_at_signal * slippage_mult,
                factor_core::Direction::Sell => order.price_at_signal / slippage_mult,
                factor_core::Direction::Hold => order.price_at_signal,
            };

            info!(
                order_id = %order.order_id,
                symbol = %order.token_mint,
                direction = ?order.direction,
                fill_price = %fill_price,
                signal_price = %order.price_at_signal,
                "IB paper fill"
            );

            BackendExecutionResult {
                success: true,
                tx_signature: Some(format!(
                    "ib-paper-{}-{}",
                    order.order_id,
                    chrono::Utc::now().timestamp_millis()
                )),
                fill_price: Some(fill_price),
                actual_slippage_bps: Some(self.slippage_bps),
                execution_time_ms: self.latency_ms,
                error: None,
            }
        } else {
            BackendExecutionResult {
                success: false,
                tx_signature: None,
                fill_price: None,
                actual_slippage_bps: None,
                execution_time_ms: self.latency_ms,
                error: Some("IB paper: simulated fill rejection".to_string()),
            }
        }
    }

    async fn cancel(&self, order_id: &str) -> bool {
        info!(order_id = %order_id, "IB paper cancel");
        true
    }

    fn name(&self) -> &str {
        "ib-paper"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use execution::types::{Amount, ValidatedOrder};

    fn make_test_order() -> ValidatedOrder {
        ValidatedOrder {
            order_id: "test-ib-paper-001".to_string(),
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
            execution_backend: "ib-paper".to_string(),
            signal_id: "sig-eq-002".to_string(),
            contributing_factors: vec!["equity-momentum".to_string()],
            chain: Some("ib".to_string()),
        }
    }

    #[tokio::test]
    async fn test_paper_always_fills() {
        let backend = IbPaperBackend::with_params(5.0, 1.0, 10);
        let order = make_test_order();
        let result = backend.execute(&order).await;
        assert!(result.success);
        assert!(result.fill_price.is_some());
        assert!(result.tx_signature.unwrap().starts_with("ib-paper-"));
    }

    #[tokio::test]
    async fn test_paper_never_fills() {
        let backend = IbPaperBackend::with_params(5.0, 0.0, 10);
        let order = make_test_order();
        let result = backend.execute(&order).await;
        assert!(!result.success);
        assert!(result.error.is_some());
    }

    #[tokio::test]
    async fn test_sell_slippage_direction() {
        let backend = IbPaperBackend::with_params(10.0, 1.0, 10);
        let mut order = make_test_order();
        order.direction = factor_core::Direction::Sell;
        let result = backend.execute(&order).await;
        assert!(result.success);
        assert!(result.fill_price.unwrap() < order.price_at_signal);
    }

    #[tokio::test]
    async fn test_cancel() {
        let backend = IbPaperBackend::default();
        assert!(backend.cancel("test-order").await);
    }

    #[tokio::test]
    async fn test_name() {
        assert_eq!(IbPaperBackend::default().name(), "ib-paper");
    }
}
