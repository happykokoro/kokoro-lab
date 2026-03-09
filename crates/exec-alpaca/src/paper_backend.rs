use async_trait::async_trait;
use execution::traits::ExecutionBackend;
use execution::types::{BackendExecutionResult, ValidatedOrder};
use tracing::info;

pub struct AlpacaPaperBackend {
    fill_rate: f64,
    slippage_bps: f64,
    latency_ms: u64,
}

impl AlpacaPaperBackend {
    pub fn new(fill_rate: f64, slippage_bps: f64, latency_ms: u64) -> Self {
        Self {
            fill_rate,
            slippage_bps,
            latency_ms,
        }
    }
}

impl Default for AlpacaPaperBackend {
    fn default() -> Self {
        Self {
            fill_rate: 0.98,
            slippage_bps: 5.0,
            latency_ms: 50,
        }
    }
}

#[async_trait]
impl ExecutionBackend for AlpacaPaperBackend {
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
                "Alpaca paper fill: {} {} @ {:.4} (signal: {:.4})",
                order.order_id,
                format!("{:?}", order.direction),
                fill_price,
                order.price_at_signal
            );

            BackendExecutionResult {
                success: true,
                tx_signature: Some(format!(
                    "alpaca-paper-{}",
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
                error: Some("Simulated fill failure".to_string()),
            }
        }
    }

    async fn cancel(&self, order_id: &str) -> bool {
        info!("Alpaca paper cancel: {}", order_id);
        true
    }

    fn name(&self) -> &str {
        "alpaca-paper"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use execution::types::{Amount, ValidatedOrder};

    fn make_test_order() -> ValidatedOrder {
        ValidatedOrder {
            order_id: "test-alpaca-001".to_string(),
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
            execution_backend: "alpaca-paper".to_string(),
            signal_id: "sig-eq-001".to_string(),
            contributing_factors: vec!["equity-momentum".to_string()],
            chain: Some("alpaca".to_string()),
        }
    }

    #[tokio::test]
    async fn test_paper_fill() {
        let backend = AlpacaPaperBackend::new(1.0, 5.0, 10);
        let order = make_test_order();
        let result = backend.execute(&order).await;
        assert!(result.success);
        assert!(result.fill_price.is_some());
        assert!(result.tx_signature.is_some());
        assert!(result.tx_signature.unwrap().starts_with("alpaca-paper-"));
    }

    #[tokio::test]
    async fn test_paper_always_fails() {
        let backend = AlpacaPaperBackend::new(0.0, 5.0, 10);
        let order = make_test_order();
        let result = backend.execute(&order).await;
        assert!(!result.success);
        assert!(result.error.is_some());
        assert_eq!(result.error.unwrap(), "Simulated fill failure");
    }

    #[tokio::test]
    async fn test_paper_cancel() {
        let backend = AlpacaPaperBackend::default();
        assert!(backend.cancel("test-order").await);
    }

    #[tokio::test]
    async fn test_sell_slippage_direction() {
        let backend = AlpacaPaperBackend::new(1.0, 10.0, 10);
        let mut order = make_test_order();
        order.direction = factor_core::Direction::Sell;
        let result = backend.execute(&order).await;
        assert!(result.success);
        // Sell slippage should reduce fill price
        let fill = result.fill_price.unwrap();
        assert!(fill < order.price_at_signal);
    }
}
