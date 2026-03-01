use anyhow::Result;
use async_trait::async_trait;
use tracing::info;

use super::{ExecutionBackend, SwapParams, SwapResult};

/// Venue adapter wrapping exec-ib backends for the engine's ExecutionBackend trait.
pub struct IbVenueAdapter {
    inner: IbInner,
}

enum IbInner {
    Paper(exec_ib::IbPaperBackend),
    Live(exec_ib::IbLiveBackend),
}

impl IbVenueAdapter {
    pub fn paper() -> Self {
        Self {
            inner: IbInner::Paper(exec_ib::IbPaperBackend::default()),
        }
    }

    pub async fn live(config: exec_ib::IbConfig) -> Result<Self, String> {
        let backend = exec_ib::IbLiveBackend::new(config).await?;
        Ok(Self {
            inner: IbInner::Live(backend),
        })
    }
}

#[async_trait]
impl ExecutionBackend for IbVenueAdapter {
    fn name(&self) -> &str {
        match &self.inner {
            IbInner::Paper(_) => "ib-paper",
            IbInner::Live(_) => "ib-live",
        }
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
            execution_backend: self.name().to_string(),
            signal_id: String::new(),
            contributing_factors: vec![],
            chain: Some("ib".to_string()),
        };

        let result = match &self.inner {
            IbInner::Paper(b) => {
                use execution::traits::ExecutionBackend as ExecBackend;
                b.execute(&order).await
            }
            IbInner::Live(b) => {
                use execution::traits::ExecutionBackend as ExecBackend;
                b.execute(&order).await
            }
        };

        if result.success {
            info!(venue = %self.name(), sig = ?result.tx_signature, "IB swap executed");
            Ok(SwapResult {
                signature: result.tx_signature.unwrap_or_default(),
                price: result.fill_price.unwrap_or(0.0),
                size_sol: params.size_sol,
                fee_sol: 0.0,
            })
        } else {
            anyhow::bail!("IB execution failed: {}", result.error.unwrap_or_default())
        }
    }

    async fn health_check(&self) -> Result<bool> {
        Ok(true)
    }
}
