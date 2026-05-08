use std::sync::Arc;
use std::time::Instant;

use tracing::{info, warn};

use crate::router::OptionsRouter;
use crate::types::{LegResult, MultiLegOrder, MultiLegResult};

/// Trait for backends that can execute a single-leg options order.
/// Implemented by `IbPaperBackend` (via paper simulation) and the IB live stub.
#[async_trait::async_trait]
pub trait LegExecutor: Send + Sync {
    /// Execute a single options leg. Returns fill price or error.
    #[allow(clippy::too_many_arguments)]
    async fn execute_leg(
        &self,
        underlying: &str,
        leg_index: usize,
        side: &str,
        quantity: u32,
        option_type: &str,
        strike: f64,
        expiry: &str,
        exchange: &str,
        limit_price: Option<f64>,
    ) -> LegResult;

    /// Cancel an open leg order.
    async fn cancel_leg(&self, ib_order_id: &str) -> bool;
}

/// Paper options executor: simulates fills using mid-price + configurable slippage.
pub struct PaperLegExecutor {
    slippage_bps: f64,
    fill_rate: f64,
    latency_ms: u64,
}

impl PaperLegExecutor {
    pub fn new(slippage_bps: f64, fill_rate: f64, latency_ms: u64) -> Self {
        Self {
            slippage_bps,
            fill_rate,
            latency_ms,
        }
    }
}

impl Default for PaperLegExecutor {
    fn default() -> Self {
        Self {
            slippage_bps: 10.0,
            fill_rate: 0.97,
            latency_ms: 20,
        }
    }
}

#[async_trait::async_trait]
impl LegExecutor for PaperLegExecutor {
    async fn execute_leg(
        &self,
        underlying: &str,
        leg_index: usize,
        side: &str,
        quantity: u32,
        option_type: &str,
        strike: f64,
        expiry: &str,
        _exchange: &str,
        limit_price: Option<f64>,
    ) -> LegResult {
        tokio::time::sleep(std::time::Duration::from_millis(self.latency_ms)).await;

        let should_fill = rand::random::<f64>() < self.fill_rate;

        if !should_fill {
            return LegResult {
                leg_index,
                success: false,
                fill_price: None,
                filled_quantity: 0,
                ib_order_id: None,
                error: Some("Paper: simulated leg rejection".to_string()),
            };
        }

        // Simulate fill price from limit or synthetic option price
        // Rough synthetic: time value ~ 10% of strike, adjusted by OTM distance
        let base_price = limit_price.unwrap_or(strike * 0.05);

        let slippage = self.slippage_bps / 10_000.0;
        let fill_price = if side == "BUY" {
            base_price * (1.0 + slippage)
        } else {
            base_price * (1.0 - slippage)
        };

        info!(
            underlying = %underlying,
            leg_index = %leg_index,
            option_type = %option_type,
            strike = %strike,
            expiry = %expiry,
            side = %side,
            fill_price = %fill_price,
            "Paper options leg fill"
        );

        LegResult {
            leg_index,
            success: true,
            fill_price: Some(fill_price),
            filled_quantity: quantity,
            ib_order_id: Some(format!(
                "paper-opt-{leg_index}-{}",
                chrono::Utc::now().timestamp_millis()
            )),
            error: None,
        }
    }

    async fn cancel_leg(&self, ib_order_id: &str) -> bool {
        info!(ib_order_id = %ib_order_id, "Paper: cancel leg");
        true
    }
}

/// Multi-leg options executor. Orchestrates leg-by-leg execution with rollback on failure.
pub struct OptionsExecutor {
    leg_executor: Arc<dyn LegExecutor>,
}

impl OptionsExecutor {
    pub fn new(leg_executor: Arc<dyn LegExecutor>) -> Self {
        Self { leg_executor }
    }

    pub fn paper() -> Self {
        Self::new(Arc::new(PaperLegExecutor::default()))
    }

    /// Execute a multi-leg options order.
    ///
    /// Routing: applies SMART/exchange selection before execution.
    /// Rollback: if any leg fails and prior legs filled, cancels them (best-effort).
    ///
    /// Note: in practice, IB handles multi-leg combo orders atomically via BAG orders.
    /// This leg-by-leg approach is for paper/simulation use.
    pub async fn execute(&self, order: &mut MultiLegOrder) -> MultiLegResult {
        OptionsRouter::apply_route(order);

        let start = Instant::now();
        let mut leg_results: Vec<LegResult> = Vec::with_capacity(order.legs.len());
        let mut any_failed = false;

        for (i, leg) in order.legs.iter().enumerate() {
            let expiry_str = leg.expiry.to_string();
            let option_type_str = format!("{:?}", leg.option_type);
            let exchange = leg.exchange.as_deref().unwrap_or(&order.exchange);

            let result = self
                .leg_executor
                .execute_leg(
                    &order.underlying,
                    i,
                    leg.side.as_str(),
                    leg.quantity,
                    &option_type_str,
                    leg.strike,
                    &expiry_str,
                    exchange,
                    leg.limit_price,
                )
                .await;

            if !result.success {
                warn!(
                    order_id = %order.order_id,
                    leg_index = %i,
                    error = ?result.error,
                    "Options leg failed — rolling back filled legs"
                );
                any_failed = true;
                leg_results.push(result);
                break;
            }

            leg_results.push(result);
        }

        // Best-effort rollback of filled legs on failure
        if any_failed {
            for filled in leg_results.iter().filter(|r| r.success) {
                if let Some(id) = &filled.ib_order_id {
                    self.leg_executor.cancel_leg(id).await;
                }
            }
        }

        let elapsed = start.elapsed().as_millis() as u64;
        let all_filled = !any_failed && leg_results.iter().all(|r| r.success);

        // Compute net fill price (sum of signed leg prices, weighted by quantity)
        let net_fill_price = if all_filled {
            let total: f64 = leg_results
                .iter()
                .zip(order.legs.iter())
                .filter_map(|(lr, leg)| {
                    lr.fill_price.map(|p| {
                        let sign = if leg.side == crate::types::LegSide::Buy {
                            1.0
                        } else {
                            -1.0
                        };
                        sign * p * leg.quantity as f64
                    })
                })
                .sum();
            Some(total)
        } else {
            None
        };

        MultiLegResult {
            order_id: order.order_id.clone(),
            success: all_filled,
            leg_results,
            net_fill_price,
            error: if any_failed {
                Some("One or more legs failed; position rolled back".to_string())
            } else {
                None
            },
            execution_time_ms: elapsed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategies::straddle;
    use chrono::NaiveDate;

    fn exp() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()
    }

    #[tokio::test]
    async fn test_paper_straddle_fills() {
        let executor = OptionsExecutor::paper();
        let mut order = straddle("o1", "AAPL", exp(), 155.0, 1, Some(8.0));
        let result = executor.execute(&mut order).await;
        assert!(result.success);
        assert_eq!(result.leg_results.len(), 2);
        assert!(result.net_fill_price.is_some());
    }

    #[tokio::test]
    async fn test_paper_straddle_zero_fill_rate() {
        let executor = OptionsExecutor::new(Arc::new(PaperLegExecutor::new(5.0, 0.0, 5)));
        let mut order = straddle("o2", "AAPL", exp(), 155.0, 1, Some(8.0));
        let result = executor.execute(&mut order).await;
        assert!(!result.success);
        assert!(result.error.is_some());
    }

    #[tokio::test]
    async fn test_paper_always_fills() {
        let executor = OptionsExecutor::new(Arc::new(PaperLegExecutor::new(5.0, 1.0, 5)));
        let mut order = straddle("o3", "AAPL", exp(), 155.0, 2, None);
        let result = executor.execute(&mut order).await;
        assert!(result.success);
        assert_eq!(result.leg_results.len(), 2);
        for lr in &result.leg_results {
            assert!(lr.success);
            assert_eq!(lr.filled_quantity, 2);
        }
    }
}
