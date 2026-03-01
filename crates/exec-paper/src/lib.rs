use execution::traits::*;
use execution::types::*;
use factor_core::Direction;
use serde::{Deserialize, Serialize};
use tracing::info;

/// Paper trading execution backend with configurable slippage simulation.
pub struct PaperBackend {
    slippage_model: SlippageModel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlippageModel {
    /// Fixed bps regardless of size.
    Fixed { bps: f64 },
    /// Linear: base + size_factor * amount_sol.
    Linear {
        base_bps: f64,
        size_factor: f64,
        max_bps: f64,
    },
    /// Depth-aware: simulate order book impact.
    DepthAware {
        base_bps: f64,
        impact_coefficient: f64,
        max_bps: f64,
    },
}

impl Default for SlippageModel {
    fn default() -> Self {
        SlippageModel::Linear {
            base_bps: 10.0,
            size_factor: 10.0,
            max_bps: 50.0,
        }
    }
}

impl PaperBackend {
    pub fn new(slippage_model: SlippageModel) -> Self {
        Self { slippage_model }
    }

    fn simulate_slippage(&self, amount_sol: f64) -> f64 {
        match &self.slippage_model {
            SlippageModel::Fixed { bps } => *bps,
            SlippageModel::Linear {
                base_bps,
                size_factor,
                max_bps,
            } => (base_bps + size_factor * amount_sol).min(*max_bps),
            SlippageModel::DepthAware {
                base_bps,
                impact_coefficient,
                max_bps,
            } => {
                // Square-root impact model: slippage ~ sqrt(size)
                (base_bps + impact_coefficient * amount_sol.sqrt()).min(*max_bps)
            }
        }
    }

    fn simulate_fill_price(
        &self,
        intended_price: f64,
        direction: Direction,
        slippage_bps: f64,
    ) -> f64 {
        let slippage_pct = slippage_bps / 10_000.0;
        match direction {
            Direction::Buy => intended_price * (1.0 + slippage_pct),
            Direction::Sell => intended_price * (1.0 - slippage_pct),
            Direction::Hold => intended_price,
        }
    }
}

#[async_trait::async_trait]
impl ExecutionBackend for PaperBackend {
    async fn execute(&self, order: &ValidatedOrder) -> BackendExecutionResult {
        let slippage_bps = self.simulate_slippage(order.amount.value);

        // Enforce slippage tolerance — reject if simulated slippage exceeds max
        if slippage_bps > order.max_slippage_bps as f64 {
            info!(
                order_id = %order.order_id,
                slippage_bps = slippage_bps,
                max_slippage_bps = order.max_slippage_bps,
                "paper trade rejected: slippage exceeds tolerance"
            );
            return BackendExecutionResult {
                success: false,
                tx_signature: None,
                fill_price: None,
                actual_slippage_bps: Some(slippage_bps),
                execution_time_ms: 1,
                error: Some(format!(
                    "Slippage {:.0} bps exceeds max {} bps",
                    slippage_bps, order.max_slippage_bps
                )),
            };
        }

        let fill_price =
            self.simulate_fill_price(order.price_at_signal, order.direction, slippage_bps);

        info!(
            order_id = %order.order_id,
            token = %order.token_mint,
            direction = ?order.direction,
            amount = order.amount.value,
            fill_price = fill_price,
            slippage_bps = slippage_bps,
            "paper trade executed"
        );

        BackendExecutionResult {
            success: true,
            tx_signature: Some(format!("paper-{}", chrono::Utc::now().timestamp_millis())),
            fill_price: Some(fill_price),
            actual_slippage_bps: Some(slippage_bps),
            execution_time_ms: 50,
            error: None,
        }
    }

    async fn cancel(&self, order_id: &str) -> bool {
        info!(order_id = %order_id, "paper order cancelled");
        true
    }

    fn name(&self) -> &str {
        "paper"
    }
}

/// Paper slippage estimator matching the backend's slippage model.
pub struct PaperSlippageEstimator {
    model: SlippageModel,
}

impl PaperSlippageEstimator {
    pub fn new(model: SlippageModel) -> Self {
        Self { model }
    }
}

impl SlippageEstimator for PaperSlippageEstimator {
    fn estimate(&self, _token: &str, amount: &Amount, _direction: Direction) -> SlippageEstimate {
        let bps = match &self.model {
            SlippageModel::Fixed { bps } => *bps,
            SlippageModel::Linear {
                base_bps,
                size_factor,
                max_bps,
            } => (base_bps + size_factor * amount.value).min(*max_bps),
            SlippageModel::DepthAware {
                base_bps,
                impact_coefficient,
                max_bps,
            } => (base_bps + impact_coefficient * amount.value.sqrt()).min(*max_bps),
        };

        let model_name = match &self.model {
            SlippageModel::Fixed { .. } => "fixed",
            SlippageModel::Linear { .. } => "linear",
            SlippageModel::DepthAware { .. } => "depth-aware",
        };

        SlippageEstimate {
            estimated_bps: bps,
            confidence: 0.9, // paper model is deterministic
            model: model_name.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fixed_slippage() {
        let backend = PaperBackend::new(SlippageModel::Fixed { bps: 25.0 });
        assert!((backend.simulate_slippage(0.1) - 25.0).abs() < 1e-10);
        assert!((backend.simulate_slippage(10.0) - 25.0).abs() < 1e-10);
    }

    #[test]
    fn test_linear_slippage() {
        let backend = PaperBackend::new(SlippageModel::Linear {
            base_bps: 10.0,
            size_factor: 10.0,
            max_bps: 50.0,
        });
        // 1.0 SOL: 10 + 10*1 = 20 bps
        assert!((backend.simulate_slippage(1.0) - 20.0).abs() < 1e-10);
        // 5.0 SOL: 10 + 10*5 = 60, capped at 50
        assert!((backend.simulate_slippage(5.0) - 50.0).abs() < 1e-10);
    }

    #[test]
    fn test_depth_aware_slippage() {
        let backend = PaperBackend::new(SlippageModel::DepthAware {
            base_bps: 10.0,
            impact_coefficient: 15.0,
            max_bps: 100.0,
        });
        // 1.0 SOL: 10 + 15*sqrt(1) = 25 bps
        assert!((backend.simulate_slippage(1.0) - 25.0).abs() < 1e-10);
        // 4.0 SOL: 10 + 15*sqrt(4) = 10 + 30 = 40 bps
        assert!((backend.simulate_slippage(4.0) - 40.0).abs() < 1e-10);
    }

    #[test]
    fn test_fill_price_buy() {
        let backend = PaperBackend::new(SlippageModel::default());
        let fill = backend.simulate_fill_price(100.0, Direction::Buy, 30.0);
        // 30 bps = 0.3%, fill = 100 * 1.003 = 100.3
        assert!((fill - 100.3).abs() < 1e-10);
    }

    #[test]
    fn test_fill_price_sell() {
        let backend = PaperBackend::new(SlippageModel::default());
        let fill = backend.simulate_fill_price(100.0, Direction::Sell, 30.0);
        // 30 bps = 0.3%, fill = 100 * 0.997 = 99.7
        assert!((fill - 99.7).abs() < 1e-10);
    }

    #[tokio::test]
    async fn test_paper_backend_execute() {
        let backend = PaperBackend::new(SlippageModel::Linear {
            base_bps: 10.0,
            size_factor: 10.0,
            max_bps: 50.0,
        });
        let order = ValidatedOrder {
            order_id: "test-order".into(),
            token_mint: "SOL".into(),
            token_symbol: None,
            direction: Direction::Buy,
            amount: Amount::sol(1.0),
            price_at_signal: 100.0,
            confidence: 0.8,
            estimated_slippage_bps: 20.0,
            estimated_total_cost_bps: 50.0,
            profitability_margin_bps: 30.0,
            max_slippage_bps: 200,
            urgency: 0.5,
            execution_backend: "paper".into(),
            signal_id: "sig-1".into(),
            contributing_factors: vec![],
            chain: None,
        };

        let result = backend.execute(&order).await;
        assert!(result.success);
        assert!(result.tx_signature.is_some());
        assert!(result.fill_price.is_some());
        let fill = result.fill_price.unwrap();
        assert!(fill > 100.0); // Buy slippage is adverse
        assert!(result.actual_slippage_bps.is_some());
    }

    #[tokio::test]
    async fn test_paper_backend_cancel() {
        let backend = PaperBackend::new(SlippageModel::default());
        assert!(backend.cancel("some-order").await);
    }

    #[test]
    fn test_paper_slippage_estimator() {
        let estimator = PaperSlippageEstimator::new(SlippageModel::Linear {
            base_bps: 10.0,
            size_factor: 10.0,
            max_bps: 50.0,
        });
        let estimate = estimator.estimate("SOL", &Amount::sol(2.0), Direction::Buy);
        assert!((estimate.estimated_bps - 30.0).abs() < 1e-10);
        assert_eq!(estimate.model, "linear");
    }
}
