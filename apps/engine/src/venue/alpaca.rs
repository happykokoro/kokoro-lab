use anyhow::Result;
use async_trait::async_trait;
use tracing::info;

use super::{ExecutionBackend, SwapParams, SwapResult};

/// Venue adapter wrapping exec-alpaca for the engine's ExecutionBackend trait.
pub struct AlpacaVenueAdapter {
    inner: exec_alpaca::AlpacaPaperBackend,
}

impl AlpacaVenueAdapter {
    pub fn paper() -> Self {
        Self {
            inner: exec_alpaca::AlpacaPaperBackend::default(),
        }
    }
}

#[async_trait]
impl ExecutionBackend for AlpacaVenueAdapter {
    fn name(&self) -> &str {
        "alpaca-paper"
    }

    async fn execute_swap(&self, params: SwapParams) -> Result<SwapResult> {
        use execution::types::{Amount, ValidatedOrder};

        let order = ValidatedOrder {
            order_id: uuid::Uuid::new_v4().to_string(),
            token_mint: params.token_mint.clone(),
            token_symbol: Some(params.token_mint.clone()),
            direction: params.direction,
            amount: Amount::sol(params.size_sol),
            price_at_signal: params.price_at_signal,
            confidence: 0.8,
            estimated_slippage_bps: params.slippage_bps as f64,
            estimated_total_cost_bps: params.slippage_bps as f64,
            profitability_margin_bps: 0.0,
            max_slippage_bps: params.slippage_bps,
            urgency: 0.5,
            execution_backend: "alpaca-paper".to_string(),
            signal_id: String::new(),
            contributing_factors: vec![],
            chain: Some("alpaca".to_string()),
        };

        use execution::traits::ExecutionBackend as ExecBackend;
        let result = self.inner.execute(&order).await;

        if result.success {
            info!(venue = "alpaca-paper", sig = ?result.tx_signature, "Alpaca swap executed");
            Ok(SwapResult {
                signature: result.tx_signature.unwrap_or_default(),
                price: result.fill_price.unwrap_or(0.0),
                size_sol: params.size_sol,
                fee_sol: 0.0,
            })
        } else {
            anyhow::bail!(
                "Alpaca execution failed: {}",
                result.error.unwrap_or_default()
            )
        }
    }

    async fn health_check(&self) -> Result<bool> {
        Ok(true)
    }
}
