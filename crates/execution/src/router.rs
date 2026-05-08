use crate::traits::ExecutionBackend;
use crate::types::{BackendExecutionResult, ValidatedOrder};
use async_trait::async_trait;
use std::collections::HashMap;
use tracing::{info, warn};

pub struct ExecutionRouter {
    backends: HashMap<String, Box<dyn ExecutionBackend>>,
    default_chain: String,
}

impl ExecutionRouter {
    pub fn new(default_chain: impl Into<String>) -> Self {
        Self {
            backends: HashMap::new(),
            default_chain: default_chain.into(),
        }
    }

    pub fn register(&mut self, chain: impl Into<String>, backend: Box<dyn ExecutionBackend>) {
        let chain = chain.into();
        info!(
            "Registered execution backend '{}' for chain '{}'",
            backend.name(),
            chain
        );
        self.backends.insert(chain, backend);
    }

    pub fn supported_chains(&self) -> Vec<String> {
        self.backends.keys().cloned().collect()
    }

    fn resolve_chain(&self, order: &ValidatedOrder) -> String {
        order
            .chain
            .clone()
            .unwrap_or_else(|| self.default_chain.clone())
    }
}

#[async_trait]
impl ExecutionBackend for ExecutionRouter {
    async fn execute(&self, order: &ValidatedOrder) -> BackendExecutionResult {
        let chain = self.resolve_chain(order);
        match self.backends.get(&chain) {
            Some(backend) => {
                info!(
                    "Routing order {} to chain '{}' via '{}'",
                    order.order_id,
                    chain,
                    backend.name()
                );
                backend.execute(order).await
            }
            None => {
                warn!("No backend registered for chain '{}'", chain);
                BackendExecutionResult {
                    success: false,
                    tx_signature: None,
                    fill_price: None,
                    actual_slippage_bps: None,
                    execution_time_ms: 0,
                    error: Some(format!(
                        "No execution backend registered for chain '{}'",
                        chain
                    )),
                }
            }
        }
    }

    async fn cancel(&self, order_id: &str) -> bool {
        for (chain, backend) in &self.backends {
            if backend.cancel(order_id).await {
                info!("Cancelled order {} on chain '{}'", order_id, chain);
                return true;
            }
        }
        false
    }

    fn name(&self) -> &str {
        "execution-router"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Amount;
    use factor_core::Direction;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct MockBackend {
        chain_name: String,
        executed: Arc<AtomicBool>,
    }

    #[async_trait]
    impl ExecutionBackend for MockBackend {
        async fn execute(&self, _order: &ValidatedOrder) -> BackendExecutionResult {
            self.executed.store(true, Ordering::SeqCst);
            BackendExecutionResult {
                success: true,
                tx_signature: Some(format!("tx_{}", self.chain_name)),
                fill_price: Some(1.0),
                actual_slippage_bps: Some(5.0),
                execution_time_ms: 10,
                error: None,
            }
        }

        async fn cancel(&self, _order_id: &str) -> bool {
            true
        }
        fn name(&self) -> &str {
            &self.chain_name
        }
    }

    fn mock_order(chain: Option<&str>) -> ValidatedOrder {
        ValidatedOrder {
            order_id: "test-1".into(),
            token_mint: "token123".into(),
            token_symbol: None,
            direction: Direction::Buy,
            amount: Amount::sol(1.0),
            price_at_signal: 100.0,
            confidence: 0.8,
            estimated_slippage_bps: 10.0,
            estimated_total_cost_bps: 50.0,
            profitability_margin_bps: 100.0,
            max_slippage_bps: 100,
            urgency: 0.5,
            execution_backend: "test".into(),
            signal_id: "sig-1".into(),
            contributing_factors: vec![],
            chain: chain.map(|s| s.to_string()),
        }
    }

    #[tokio::test]
    async fn test_route_by_chain() {
        let sol_executed = Arc::new(AtomicBool::new(false));
        let poly_executed = Arc::new(AtomicBool::new(false));

        let mut router = ExecutionRouter::new("solana");
        router.register(
            "solana",
            Box::new(MockBackend {
                chain_name: "solana-paper".into(),
                executed: sol_executed.clone(),
            }),
        );
        router.register(
            "polygon",
            Box::new(MockBackend {
                chain_name: "polygon-paper".into(),
                executed: poly_executed.clone(),
            }),
        );

        // Route to polygon
        let result = router.execute(&mock_order(Some("polygon"))).await;
        assert!(result.success);
        assert!(poly_executed.load(Ordering::SeqCst));
        assert!(!sol_executed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn test_default_chain() {
        let sol_executed = Arc::new(AtomicBool::new(false));
        let mut router = ExecutionRouter::new("solana");
        router.register(
            "solana",
            Box::new(MockBackend {
                chain_name: "solana-paper".into(),
                executed: sol_executed.clone(),
            }),
        );

        // No chain specified -> use default
        let result = router.execute(&mock_order(None)).await;
        assert!(result.success);
        assert!(sol_executed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn test_unknown_chain() {
        let router = ExecutionRouter::new("solana");
        let result = router.execute(&mock_order(Some("ethereum"))).await;
        assert!(!result.success);
        assert!(result.error.unwrap().contains("No execution backend"));
    }
}
