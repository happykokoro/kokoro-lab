pub mod alpaca;
pub mod ib;
pub mod jito;
pub mod jupiter;
#[cfg(feature = "polymarket")]
pub mod polymarket;

use std::path::Path;

use anyhow::{Context, Result};
use async_trait::async_trait;
use factor_core::Direction;
use serde::{Deserialize, Serialize};
use solana_sdk::signature::Keypair;
use tracing::debug;

#[allow(dead_code)]
pub(crate) const SOL_MINT: &str = "So11111111111111111111111111111111111111112";
#[allow(dead_code)]
pub(crate) const LAMPORTS_PER_SOL: f64 = 1_000_000_000.0;
#[allow(dead_code)]
pub(crate) const DEFAULT_JUPITER_API: &str = "https://quote-api.jup.ag/v6";

#[async_trait]
#[allow(dead_code)]
pub trait ExecutionBackend: Send + Sync {
    fn name(&self) -> &str;
    async fn execute_swap(&self, params: SwapParams) -> Result<SwapResult>;
    async fn health_check(&self) -> Result<bool>;
}

#[allow(dead_code)]
pub struct SwapParams {
    pub token_mint: String,
    pub direction: Direction,
    pub size_sol: f64,
    pub slippage_bps: u32,
    pub price_at_signal: f64,
}

pub struct SwapResult {
    pub signature: String,
    pub price: f64,
    pub size_sol: f64,
    pub fee_sol: f64,
}

// --- Shared Jupiter V6 HTTP helpers ---

#[allow(dead_code)]
#[derive(Serialize)]
pub(crate) struct JupiterSwapRequest {
    #[serde(rename = "quoteResponse")]
    pub quote_response: serde_json::Value,
    #[serde(rename = "userPublicKey")]
    pub user_public_key: String,
    #[serde(rename = "prioritizationFeeLamports")]
    pub prioritization_fee_lamports: u64,
    #[serde(rename = "dynamicComputeUnitLimit")]
    pub dynamic_compute_unit_limit: bool,
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub(crate) struct JupiterSwapResponse {
    #[serde(rename = "swapTransaction")]
    pub swap_transaction: String,
}

/// Fetch a swap quote from Jupiter V6.
#[allow(dead_code)]
pub(crate) async fn jupiter_get_quote(
    http: &reqwest::Client,
    api_url: &str,
    input_mint: &str,
    output_mint: &str,
    amount: u64,
    slippage_bps: u32,
) -> Result<serde_json::Value> {
    let url = format!(
        "{}/quote?inputMint={}&outputMint={}&amount={}&slippageBps={}",
        api_url, input_mint, output_mint, amount, slippage_bps,
    );

    debug!(url = %url, "Fetching Jupiter quote");

    let resp = http
        .get(&url)
        .send()
        .await
        .context("Jupiter quote request failed")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("Jupiter quote failed (HTTP {}): {}", status, body);
    }

    let quote: serde_json::Value = resp.json().await.context("Failed to parse quote JSON")?;

    if quote.get("routePlan").is_none() && quote.get("outAmount").is_none() {
        anyhow::bail!(
            "Jupiter returned no route: {}",
            serde_json::to_string_pretty(&quote).unwrap_or_default()
        );
    }

    Ok(quote)
}

/// Request a serialized swap transaction from Jupiter V6.
#[allow(dead_code)]
pub(crate) async fn jupiter_get_swap_transaction(
    http: &reqwest::Client,
    api_url: &str,
    quote_response: &serde_json::Value,
    user_pubkey: &str,
    priority_fee_lamports: u64,
) -> Result<String> {
    let swap_request = JupiterSwapRequest {
        quote_response: quote_response.clone(),
        user_public_key: user_pubkey.to_string(),
        prioritization_fee_lamports: priority_fee_lamports,
        dynamic_compute_unit_limit: true,
    };

    let url = format!("{}/swap", api_url);

    debug!(url = %url, "Requesting swap transaction");

    let resp = http
        .post(&url)
        .json(&swap_request)
        .send()
        .await
        .context("Jupiter swap request failed")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("Jupiter swap failed (HTTP {}): {}", status, body);
    }

    let swap_resp: JupiterSwapResponse =
        resp.json().await.context("Failed to parse swap response")?;

    Ok(swap_resp.swap_transaction)
}

/// Load a Solana keypair from a JSON file.
#[allow(dead_code)]
pub(crate) fn load_keypair(path: &str) -> Result<Keypair> {
    let expanded = shellexpand::tilde(path);
    let p = Path::new(expanded.as_ref());
    let bytes =
        std::fs::read(p).with_context(|| format!("Failed to read keypair from {}", path))?;

    let key_bytes: Vec<u8> =
        serde_json::from_slice(&bytes).context("Failed to parse keypair JSON")?;

    Keypair::try_from(key_bytes.as_slice()).context("Invalid keypair bytes")
}
