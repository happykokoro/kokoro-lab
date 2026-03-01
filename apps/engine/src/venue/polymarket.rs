use anyhow::Result;
use async_trait::async_trait;
use tracing::info;

use super::{ExecutionBackend, SwapParams, SwapResult};
#[cfg(feature = "live-signing")]
use polymarket_execution::OrderSigner;

enum PolyInner {
    Paper(polymarket_execution::PolymarketPaperBackend),
    #[cfg(feature = "live-signing")]
    Live(polymarket_execution::ClobExecutor),
}

pub struct PolymarketVenueAdapter {
    inner: PolyInner,
}

impl PolymarketVenueAdapter {
    #[allow(dead_code)]
    pub fn paper() -> Self {
        Self {
            inner: PolyInner::Paper(polymarket_execution::PolymarketPaperBackend::default()),
        }
    }

    pub fn from_env() -> Result<Self> {
        let live_mode = std::env::var("POLYMARKET_LIVE_MODE")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        #[cfg(feature = "live-signing")]
        if live_mode {
            use std::sync::Arc;
            let clob_url = std::env::var("POLYMARKET_CLOB_URL")
                .unwrap_or_else(|_| "https://clob.polymarket.com".to_string());
            let api_key = std::env::var("POLYMARKET_API_KEY")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_KEY required for live mode"))?;
            let api_secret = std::env::var("POLYMARKET_API_SECRET")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_SECRET required for live mode"))?;
            let passphrase = std::env::var("POLYMARKET_API_PASSPHRASE")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_PASSPHRASE required for live mode"))?;

            let signer = polymarket_execution::LiveSigner::from_env()
                .map_err(|e| anyhow::anyhow!("Failed to create live signer: {}", e))?;
            let wallet_address = signer.address().to_string();

            let executor = polymarket_execution::ClobExecutor::new(
                clob_url,
                api_key,
                api_secret,
                passphrase,
                wallet_address,
                Box::new(signer),
                polymarket_execution::PolymarketCostModel::default(),
                Arc::new(polymarket_execution::OrderManager::new(50)),
            );

            info!("Polymarket venue adapter: LIVE mode (CLOB)");
            return Ok(Self {
                inner: PolyInner::Live(executor),
            });
        }

        #[cfg(not(feature = "live-signing"))]
        if live_mode {
            tracing::warn!(
                "POLYMARKET_LIVE_MODE=true but live-signing feature not compiled, using paper mode"
            );
        }

        info!("Polymarket venue adapter: paper mode");
        Ok(Self {
            inner: PolyInner::Paper(polymarket_execution::PolymarketPaperBackend::default()),
        })
    }
}

#[async_trait]
impl ExecutionBackend for PolymarketVenueAdapter {
    fn name(&self) -> &str {
        match &self.inner {
            PolyInner::Paper(_) => "polymarket-paper",
            #[cfg(feature = "live-signing")]
            PolyInner::Live(_) => "polymarket-live",
        }
    }

    async fn execute_swap(&self, params: SwapParams) -> Result<SwapResult> {
        use execution::types::{Amount, ValidatedOrder};

        let order = ValidatedOrder {
            order_id: uuid::Uuid::new_v4().to_string(),
            token_mint: params.token_mint.clone(),
            token_symbol: None,
            direction: params.direction,
            amount: Amount::usd(params.size_sol),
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
            chain: Some("polygon".to_string()),
        };

        use execution::traits::ExecutionBackend as ExecBackend;
        let result = match &self.inner {
            PolyInner::Paper(backend) => backend.execute(&order).await,
            #[cfg(feature = "live-signing")]
            PolyInner::Live(executor) => executor.execute(&order).await,
        };

        if result.success {
            info!(venue = self.name(), sig = ?result.tx_signature, "Polymarket swap executed");
            Ok(SwapResult {
                signature: result.tx_signature.unwrap_or_default(),
                price: result.fill_price.unwrap_or(0.0),
                size_sol: params.size_sol,
                fee_sol: 0.0,
            })
        } else {
            anyhow::bail!(
                "Polymarket execution failed: {}",
                result.error.unwrap_or_default()
            )
        }
    }

    async fn health_check(&self) -> Result<bool> {
        match &self.inner {
            PolyInner::Paper(_) => Ok(true),
            #[cfg(feature = "live-signing")]
            PolyInner::Live(executor) => {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(5))
                    .build()?;
                let clob_url = std::env::var("POLYMARKET_CLOB_URL")
                    .unwrap_or_else(|_| "https://clob.polymarket.com".to_string());
                match client.get(&clob_url).send().await {
                    Ok(resp) => Ok(resp.status().is_success()),
                    Err(e) => {
                        tracing::warn!("Polymarket CLOB health check failed: {}", e);
                        Ok(false)
                    }
                }
            }
        }
    }
}
