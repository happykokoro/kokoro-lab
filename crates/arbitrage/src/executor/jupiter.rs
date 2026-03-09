// TODO(CIL): Jupiter executor uses reqwest HTTP client directly. Extract a DexClient
// trait for HTTP calls and move the reqwest implementation to services/ layer.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use tracing::{debug, warn};

use super::config::JupiterConfig;

pub struct JupiterClient {
    config: JupiterConfig,
    http: reqwest::Client,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JupiterQuoteResponse {
    pub input_mint: String,
    pub in_amount: String,
    pub output_mint: String,
    pub out_amount: String,
    pub other_amount_threshold: String,
    pub swap_mode: String,
    pub slippage_bps: u32,
    pub price_impact_pct: String,
    #[serde(default)]
    pub route_plan: Vec<serde_json::Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SwapRequest {
    user_public_key: String,
    quote_response: JupiterQuoteResponse,
    wrap_and_unwrap_sol: bool,
    dynamic_compute_unit_limit: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SwapResponse {
    swap_transaction: String,
}

impl JupiterClient {
    pub fn new(config: &JupiterConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(config.timeout_ms))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            config: config.clone(),
            http,
        }
    }

    pub async fn get_quote(
        &self,
        input_mint: &str,
        output_mint: &str,
        amount_lamports: u64,
        slippage_bps: u32,
        dex_filter: Option<&str>,
    ) -> Result<JupiterQuoteResponse> {
        let mut url = format!(
            "{}/quote?inputMint={}&outputMint={}&amount={}&slippageBps={}",
            self.config.api_url, input_mint, output_mint, amount_lamports, slippage_bps,
        );

        if let Some(dex) = dex_filter {
            url.push_str(&format!("&dexes={}", dex));
        }

        debug!("Jupiter quote: {}", url);

        let response = self
            .http
            .get(&url)
            .send()
            .await
            .context("Jupiter quote request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!("Jupiter quote failed ({}): {}", status, body);
        }

        let quote: JupiterQuoteResponse = response
            .json()
            .await
            .context("Failed to parse Jupiter quote response")?;

        debug!(
            "Jupiter quote: {} {} -> {} {}",
            quote.in_amount, input_mint, quote.out_amount, output_mint
        );

        Ok(quote)
    }

    pub async fn get_quote_with_retry(
        &self,
        input_mint: &str,
        output_mint: &str,
        amount_lamports: u64,
        slippage_bps: u32,
        dex_filter: Option<&str>,
    ) -> Result<JupiterQuoteResponse> {
        match self
            .get_quote(
                input_mint,
                output_mint,
                amount_lamports,
                slippage_bps,
                dex_filter,
            )
            .await
        {
            Ok(q) => Ok(q),
            Err(e) => {
                warn!("Jupiter quote failed, retrying in 500ms: {:#}", e);
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                self.get_quote(
                    input_mint,
                    output_mint,
                    amount_lamports,
                    slippage_bps,
                    dex_filter,
                )
                .await
            }
        }
    }

    pub async fn get_swap_transaction(
        &self,
        quote: &JupiterQuoteResponse,
        user_pubkey: &Pubkey,
    ) -> Result<Vec<u8>> {
        let url = format!("{}/swap", self.config.api_url);

        let request = SwapRequest {
            user_public_key: user_pubkey.to_string(),
            quote_response: quote.clone(),
            wrap_and_unwrap_sol: true,
            dynamic_compute_unit_limit: true,
        };

        let response = self
            .http
            .post(&url)
            .json(&request)
            .send()
            .await
            .context("Jupiter swap request failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!("Jupiter swap failed ({}): {}", status, body);
        }

        let swap_resp: SwapResponse = response
            .json()
            .await
            .context("Failed to parse Jupiter swap response")?;

        let tx_bytes = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &swap_resp.swap_transaction,
        )
        .context("Failed to decode swap transaction base64")?;

        debug!("Jupiter swap tx: {} bytes", tx_bytes.len());

        Ok(tx_bytes)
    }
}

