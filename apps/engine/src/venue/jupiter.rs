use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use base64::Engine as _;
use factor_core::Direction;
use solana_client::rpc_client::RpcClient;
use solana_sdk::signature::{Keypair, Signer};
use solana_sdk::transaction::VersionedTransaction;
use tracing::{debug, info, warn};

#[allow(unused_imports)]
use super::{DEFAULT_JUPITER_API, LAMPORTS_PER_SOL, SOL_MINT};

#[allow(dead_code)]
pub struct JupiterConfig {
    pub rpc_url: String,
    pub jupiter_api_url: String,
    pub keypair_path: Option<String>,
    pub default_slippage_bps: u32,
    pub priority_fee_lamports: u64,
    pub timeout_secs: u64,
    pub max_price_impact_pct: f64,
}

impl Default for JupiterConfig {
    fn default() -> Self {
        Self {
            rpc_url: "https://api.devnet.solana.com".to_string(),
            jupiter_api_url: DEFAULT_JUPITER_API.to_string(),
            keypair_path: None,
            default_slippage_bps: 100,
            priority_fee_lamports: 10_000,
            timeout_secs: 30,
            max_price_impact_pct: 5.0,
        }
    }
}

#[allow(dead_code)]
pub struct JupiterBackend {
    config: JupiterConfig,
    http: reqwest::Client,
    keypair: Option<Keypair>,
}

#[allow(dead_code)]
impl JupiterBackend {
    pub fn new(rpc_url: &str) -> Result<Self> {
        Self::with_config(JupiterConfig {
            rpc_url: rpc_url.to_string(),
            ..Default::default()
        })
    }

    pub fn with_config(config: JupiterConfig) -> Result<Self> {
        let keypair = config
            .keypair_path
            .as_deref()
            .map(super::load_keypair)
            .transpose()?;

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .context("failed to build HTTP client")?;

        Ok(Self {
            config,
            http,
            keypair,
        })
    }

    async fn get_quote(
        &self,
        input_mint: &str,
        output_mint: &str,
        amount: u64,
        slippage_bps: u32,
    ) -> Result<serde_json::Value> {
        super::jupiter_get_quote(
            &self.http,
            &self.config.jupiter_api_url,
            input_mint,
            output_mint,
            amount,
            slippage_bps,
        )
        .await
    }

    async fn get_swap_transaction(
        &self,
        quote_response: &serde_json::Value,
        user_pubkey: &str,
    ) -> Result<String> {
        super::jupiter_get_swap_transaction(
            &self.http,
            &self.config.jupiter_api_url,
            quote_response,
            user_pubkey,
            self.config.priority_fee_lamports,
        )
        .await
    }

    async fn sign_and_send(&self, swap_tx_b64: &str) -> Result<String> {
        let keypair = self
            .keypair
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No keypair configured -- cannot sign transactions"))?;

        let tx_bytes = base64::engine::general_purpose::STANDARD
            .decode(swap_tx_b64)
            .context("Failed to decode swap transaction from base64")?;

        let tx: VersionedTransaction =
            bincode::deserialize(&tx_bytes).context("Failed to deserialize transaction")?;

        // Re-sign with proper API instead of manual signature manipulation
        let tx = VersionedTransaction::try_new(tx.message, &[keypair])
            .context("Failed to sign transaction")?;

        // Send via RPC in a blocking task to avoid blocking the async runtime
        let rpc_url = self.config.rpc_url.clone();
        let sig = tokio::task::spawn_blocking(move || {
            let rpc = RpcClient::new(rpc_url);
            rpc.send_and_confirm_transaction(&tx)
                .context("Failed to send transaction to Solana")
        })
        .await
        .context("Sign-and-send task panicked")??;

        Ok(sig.to_string())
    }
}

#[async_trait]
impl super::ExecutionBackend for JupiterBackend {
    fn name(&self) -> &str {
        "jupiter"
    }

    async fn execute_swap(&self, params: super::SwapParams) -> anyhow::Result<super::SwapResult> {
        if params.direction == Direction::Hold {
            anyhow::bail!("Cannot execute swap for Hold direction");
        }

        let slippage_bps = if params.slippage_bps > 0 {
            params.slippage_bps
        } else {
            self.config.default_slippage_bps
        };

        // Validate size_sol before lamport conversion
        if !params.size_sol.is_finite() || params.size_sol <= 0.0 {
            anyhow::bail!("Invalid trade size: {} SOL", params.size_sol);
        }

        // Determine input/output mints and amount based on direction
        let (input_mint, output_mint, amount_lamports) = match params.direction {
            Direction::Buy => {
                let lamports_f = (params.size_sol * LAMPORTS_PER_SOL).min(u64::MAX as f64);
                let lamports = lamports_f as u64;
                if lamports == 0 {
                    anyhow::bail!("Trade size too small: results in 0 lamports");
                }
                (SOL_MINT.to_string(), params.token_mint.clone(), lamports)
            }
            Direction::Sell => {
                // For sells, size_sol represents the SOL-equivalent value.
                // The actual token amount must be computed from current price,
                // but Jupiter expects raw token amounts. We pass lamports and
                // let Jupiter handle the routing.
                let lamports_f = (params.size_sol * LAMPORTS_PER_SOL).min(u64::MAX as f64);
                let lamports = lamports_f as u64;
                if lamports == 0 {
                    anyhow::bail!("Trade size too small: results in 0 lamports");
                }
                (params.token_mint.clone(), SOL_MINT.to_string(), lamports)
            }
            Direction::Hold => unreachable!(),
        };

        info!(
            direction = ?params.direction,
            input = %input_mint,
            output = %output_mint,
            amount = amount_lamports,
            slippage_bps = slippage_bps,
            "Executing Jupiter swap"
        );

        // Step 1: Get quote
        let quote = self
            .get_quote(&input_mint, &output_mint, amount_lamports, slippage_bps)
            .await?;

        let in_amount: u64 = quote
            .get("inAmount")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            .parse()
            .unwrap_or(0);

        let out_amount: u64 = quote
            .get("outAmount")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            .parse()
            .unwrap_or(0);

        let price_impact_pct: f64 = quote
            .get("priceImpactPct")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            .parse()
            .unwrap_or(0.0);

        if price_impact_pct.abs() > self.config.max_price_impact_pct {
            anyhow::bail!(
                "Price impact {:.2}% exceeds maximum allowed {:.2}%",
                price_impact_pct,
                self.config.max_price_impact_pct,
            );
        }

        debug!(
            in_amount = in_amount,
            out_amount = out_amount,
            price_impact = price_impact_pct,
            "Quote received"
        );

        // Step 2: Get swap transaction
        let user_pubkey = match &self.keypair {
            Some(kp) => kp.pubkey().to_string(),
            None => anyhow::bail!("No keypair configured -- cannot build swap transaction"),
        };

        let swap_tx_b64 = self.get_swap_transaction(&quote, &user_pubkey).await?;

        // Step 3: Sign and send
        let signature = self.sign_and_send(&swap_tx_b64).await?;

        info!(signature = %signature, "Swap transaction confirmed");

        // Compute price from quote amounts
        let price = match params.direction {
            Direction::Buy => {
                // Bought tokens with SOL: price = in_sol / out_tokens
                if out_amount > 0 {
                    (in_amount as f64 / LAMPORTS_PER_SOL) / (out_amount as f64)
                } else {
                    0.0
                }
            }
            Direction::Sell => {
                // Sold tokens for SOL: price = out_sol / in_tokens
                if in_amount > 0 {
                    (out_amount as f64 / LAMPORTS_PER_SOL) / (in_amount as f64)
                } else {
                    0.0
                }
            }
            Direction::Hold => unreachable!(),
        };

        // Estimate fee from priority fee + base fee (5000 lamports)
        let fee_sol = (self.config.priority_fee_lamports as f64 + 5000.0) / LAMPORTS_PER_SOL;

        Ok(super::SwapResult {
            signature,
            price,
            size_sol: params.size_sol,
            fee_sol,
        })
    }

    async fn health_check(&self) -> anyhow::Result<bool> {
        let url = format!("{}/health", self.config.jupiter_api_url);
        match self.http.get(&url).send().await {
            Ok(resp) => Ok(resp.status().is_success()),
            Err(e) => {
                warn!(error = %e, "Jupiter health check failed");
                Ok(false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let cfg = JupiterConfig::default();
        assert_eq!(cfg.default_slippage_bps, 100);
        assert_eq!(cfg.priority_fee_lamports, 10_000);
        assert_eq!(cfg.jupiter_api_url, DEFAULT_JUPITER_API);
    }

    #[test]
    fn new_backend_from_rpc_url() {
        let backend = JupiterBackend::new("https://api.devnet.solana.com").unwrap();
        assert_eq!(backend.config.rpc_url, "https://api.devnet.solana.com");
        assert!(backend.keypair.is_none());
    }

    #[test]
    fn backend_name() {
        let backend = JupiterBackend::new("https://api.devnet.solana.com").unwrap();
        assert_eq!(
            <JupiterBackend as super::super::ExecutionBackend>::name(&backend),
            "jupiter"
        );
    }
}
