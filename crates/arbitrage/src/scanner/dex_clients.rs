// TODO(CIL): MultiDexPricer uses reqwest HTTP client directly. Extract a PriceFetcher
// trait and move HTTP implementation to services/ layer.
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;
use tracing::warn;

#[derive(Debug, Clone)]
pub struct DexQuote {
    pub dex: String,
    pub token_mint: String,
    pub price: f64,
    pub timestamp: i64,
}

pub struct MultiDexPricer {
    client: Client,
    jupiter_url: String,
    raydium_url: String,
    orca_url: String,
}

impl Default for MultiDexPricer {
    fn default() -> Self {
        Self::new()
    }
}

impl MultiDexPricer {
    pub fn new() -> Self {
        Self {
            client: Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .expect("HTTP client build"),
            jupiter_url: "https://price.jup.ag/v4".to_string(),
            raydium_url: "https://api-v3.raydium.io".to_string(),
            orca_url: "https://api.mainnet.orca.so/v1".to_string(),
        }
    }

    pub async fn fetch_all_prices(&self, token_mint: &str) -> Vec<DexQuote> {
        let (jupiter, raydium, orca) = tokio::join!(
            self.fetch_jupiter(token_mint),
            self.fetch_raydium(token_mint),
            self.fetch_orca(token_mint),
        );

        let mut quotes = Vec::with_capacity(3);

        match jupiter {
            Ok(q) => quotes.push(q),
            Err(e) => warn!("Jupiter fetch failed for {}: {}", token_mint, e),
        }
        match raydium {
            Ok(q) => quotes.push(q),
            Err(e) => warn!("Raydium fetch failed for {}: {}", token_mint, e),
        }
        match orca {
            Ok(q) => quotes.push(q),
            Err(e) => warn!("Orca fetch failed for {}: {}", token_mint, e),
        }

        quotes
    }

    async fn fetch_jupiter(
        &self,
        token_mint: &str,
    ) -> Result<DexQuote, Box<dyn std::error::Error + Send + Sync>> {
        let url = format!("{}/price?ids={}", self.jupiter_url, token_mint);
        let response: JupiterPriceResponse = self.client.get(&url).send().await?.json().await?;

        if let Some(data) = response.data.get(token_mint) {
            Ok(DexQuote {
                dex: "Jupiter".to_string(),
                token_mint: token_mint.to_string(),
                price: data.price,
                timestamp: Utc::now().timestamp(),
            })
        } else {
            Err("Token not found on Jupiter".into())
        }
    }

    async fn fetch_raydium(
        &self,
        token_mint: &str,
    ) -> Result<DexQuote, Box<dyn std::error::Error + Send + Sync>> {
        let url = format!("{}/mint/price?mints={}", self.raydium_url, token_mint);
        let response: RaydiumPriceResponse = self.client.get(&url).send().await?.json().await?;

        if !response.success {
            return Err("Raydium API returned success=false".into());
        }

        if let Some(price_str) = response.data.get(token_mint) {
            let price: f64 = price_str.parse().map_err(|_| "Invalid price format")?;
            if price <= 0.0 {
                return Err("Raydium returned zero/negative price".into());
            }
            Ok(DexQuote {
                dex: "Raydium".to_string(),
                token_mint: token_mint.to_string(),
                price,
                timestamp: Utc::now().timestamp(),
            })
        } else {
            Err("Token not found on Raydium".into())
        }
    }

    async fn fetch_orca(
        &self,
        token_mint: &str,
    ) -> Result<DexQuote, Box<dyn std::error::Error + Send + Sync>> {
        let url = format!("{}/token/list", self.orca_url);
        let response: OrcaTokenListResponse = self.client.get(&url).send().await?.json().await?;

        if let Some(token) = response.tokens.iter().find(|t| t.mint == token_mint) {
            if let Some(price) = token.price {
                if price <= 0.0 {
                    return Err("Orca returned zero/negative price".into());
                }
                return Ok(DexQuote {
                    dex: "Orca".to_string(),
                    token_mint: token_mint.to_string(),
                    price,
                    timestamp: Utc::now().timestamp(),
                });
            }
        }

        Err("Token not found on Orca".into())
    }
}

/// Jupiter Quote API client for accurate profitability validation.
/// Uses the Quote API (v6) which returns actual executable amounts with
/// fees and price impact already baked in.
pub struct JupiterQuoteClient {
    client: Client,
    base_url: String,
    slippage_bps: u32,
}

#[derive(Debug, Clone)]
pub struct QuoteResult {
    pub in_amount: u64,
    pub out_amount: u64,
    pub price_impact_pct: f64,
}

impl JupiterQuoteClient {
    pub fn new(base_url: &str, slippage_bps: u32) -> Self {
        Self {
            client: Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .expect("HTTP client build"),
            base_url: base_url.to_string(),
            slippage_bps,
        }
    }

    /// Get a Jupiter quote for a swap. Returns actual executable amounts
    /// with fees and price impact included in the out_amount.
    /// Use `dex_filter` to restrict routing to a specific DEX (e.g., "Raydium", "Orca").
    /// Pass None for Jupiter aggregation across all DEXs.
    pub async fn get_quote(
        &self,
        input_mint: &str,
        output_mint: &str,
        amount: u64,
        dex_filter: Option<&str>,
    ) -> Result<QuoteResult, Box<dyn std::error::Error + Send + Sync>> {
        let mut url = format!(
            "{}/quote?inputMint={}&outputMint={}&amount={}&slippageBps={}",
            self.base_url, input_mint, output_mint, amount, self.slippage_bps,
        );
        if let Some(dex) = dex_filter {
            url.push_str(&format!("&dexes={}", dex));
        }

        let response: JupiterQuoteApiResponse = self.client.get(&url).send().await?.json().await?;

        Ok(QuoteResult {
            in_amount: response
                .in_amount
                .parse()
                .map_err(|_| "invalid in_amount")?,
            out_amount: response
                .out_amount
                .parse()
                .map_err(|_| "invalid out_amount")?,
            price_impact_pct: response.price_impact_pct.parse().unwrap_or(0.0),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JupiterQuoteApiResponse {
    in_amount: String,
    out_amount: String,
    #[serde(default)]
    price_impact_pct: String,
}

#[derive(Debug, Deserialize)]
struct JupiterPriceResponse {
    data: HashMap<String, JupiterPriceData>,
}

#[derive(Debug, Deserialize)]
struct JupiterPriceData {
    price: f64,
}

#[derive(Debug, Deserialize)]
struct RaydiumPriceResponse {
    success: bool,
    data: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct OrcaTokenListResponse {
    tokens: Vec<OrcaToken>,
}

#[derive(Debug, Deserialize)]
struct OrcaToken {
    mint: String,
    #[serde(rename = "priceUsdc")]
    price: Option<f64>,
    #[serde(rename = "volume24h")]
    #[allow(dead_code)]
    volume_24h: Option<f64>,
}
