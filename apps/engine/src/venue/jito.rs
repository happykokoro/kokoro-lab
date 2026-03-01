use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use base64::Engine as _;
use factor_core::Direction;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::{Keypair, Signer};
#[allow(deprecated)]
use solana_sdk::system_instruction;
use solana_sdk::transaction::VersionedTransaction;
use tracing::{debug, info, warn};

#[allow(unused_imports)]
use super::{DEFAULT_JUPITER_API, LAMPORTS_PER_SOL, SOL_MINT};

#[allow(dead_code)]
const DEFAULT_BLOCK_ENGINE: &str = "https://mainnet.block-engine.jito.wtf";
#[allow(dead_code)]
const BUNDLE_POLL_INTERVAL: Duration = Duration::from_secs(2);
#[allow(dead_code)]
const BUNDLE_POLL_TIMEOUT: Duration = Duration::from_secs(30);

/// Well-known Jito tip accounts. One is chosen at random per bundle
/// to distribute load across validators.
const JITO_TIP_ACCOUNTS: &[&str] = &[
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
    "HFqU5x63VTqvQss8hp11i4bVqkfRtQ7NmXwkiL8Dtm8w",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
    "ADaUMid9yfUytqMBgopwjb2DTLSseL7hdNrwfDGhR6rU",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
    "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
    "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL",
    "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT",
];

#[allow(dead_code)]
pub struct JitoConfig {
    pub rpc_url: String,
    pub jupiter_api_url: String,
    pub block_engine_url: String,
    pub tip_lamports: u64,
    pub max_retries: u32,
    pub keypair_path: Option<String>,
    pub slippage_bps: u32,
    pub timeout_secs: u64,
    pub priority_fee_lamports: u64,
    pub max_price_impact_pct: f64,
}

impl Default for JitoConfig {
    fn default() -> Self {
        Self {
            rpc_url: "https://api.devnet.solana.com".to_string(),
            jupiter_api_url: DEFAULT_JUPITER_API.to_string(),
            block_engine_url: DEFAULT_BLOCK_ENGINE.to_string(),
            tip_lamports: 10_000,
            max_retries: 3,
            keypair_path: None,
            slippage_bps: 100,
            timeout_secs: 30,
            priority_fee_lamports: 10_000,
            max_price_impact_pct: 5.0,
        }
    }
}

#[allow(dead_code)]
pub struct JitoBackend {
    config: JitoConfig,
    http: reqwest::Client,
    keypair: Option<Keypair>,
}

#[allow(dead_code)]
impl JitoBackend {
    pub fn new(rpc_url: &str) -> Result<Self> {
        Self::with_config(JitoConfig {
            rpc_url: rpc_url.to_string(),
            ..Default::default()
        })
    }

    pub fn with_config(config: JitoConfig) -> Result<Self> {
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

    /// Get a swap quote from Jupiter V6.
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

    /// Get a serialized swap transaction from Jupiter V6.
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

    /// Build a standalone SOL transfer transaction to a random Jito tip account.
    /// Returns a base64-encoded signed transaction.
    #[allow(deprecated)] // solana-sdk 2.x; needs solana-system-interface migration
    async fn build_tip_transaction(&self) -> Result<String> {
        let keypair = self
            .keypair
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No keypair configured -- cannot build tip tx"))?;

        let tip_account = pick_random_tip_account()?;
        let tip_lamports = self.config.tip_lamports;
        let pubkey = keypair.pubkey();

        let ix = system_instruction::transfer(&pubkey, &tip_account, tip_lamports);

        // Fetch the latest blockhash in a blocking task to avoid blocking the async runtime
        let rpc_url = self.config.rpc_url.clone();
        let blockhash = tokio::task::spawn_blocking(move || {
            let rpc = solana_client::rpc_client::RpcClient::new(rpc_url);
            rpc.get_latest_blockhash()
                .context("Failed to get latest blockhash for tip tx")
        })
        .await
        .context("Blockhash fetch task panicked")??;

        let msg =
            solana_sdk::message::Message::new_with_blockhash(&[ix], Some(&pubkey), &blockhash);
        let tx = solana_sdk::transaction::Transaction::new(&[keypair], msg, blockhash);

        let tx_bytes = bincode::serialize(&tx).context("Failed to serialize tip transaction")?;
        Ok(base64::engine::general_purpose::STANDARD.encode(&tx_bytes))
    }

    /// Sign the Jupiter swap transaction with our keypair.
    /// Returns the base64-encoded signed transaction.
    fn sign_swap_transaction(&self, swap_tx_b64: &str) -> Result<String> {
        let keypair = self
            .keypair
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No keypair configured -- cannot sign transactions"))?;

        let tx_bytes = base64::engine::general_purpose::STANDARD
            .decode(swap_tx_b64)
            .context("Failed to decode swap transaction from base64")?;

        let tx: VersionedTransaction =
            bincode::deserialize(&tx_bytes).context("Failed to deserialize swap transaction")?;

        // Re-sign with proper API instead of manual signature manipulation
        let tx = VersionedTransaction::try_new(tx.message, &[keypair])
            .context("Failed to sign swap transaction")?;

        let signed_bytes =
            bincode::serialize(&tx).context("Failed to serialize signed transaction")?;
        Ok(base64::engine::general_purpose::STANDARD.encode(&signed_bytes))
    }

    /// Submit a bundle of base64-encoded transactions to Jito's block engine.
    /// Returns the bundle ID on success.
    async fn submit_bundle(&self, transactions: Vec<String>) -> Result<String> {
        let url = format!("{}/api/v1/bundles", self.config.block_engine_url);

        let request = JitoRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: "sendBundle".to_string(),
            params: serde_json::json!([transactions]),
        };

        debug!(
            url = %url,
            tx_count = transactions.len(),
            "Submitting bundle to Jito"
        );

        let resp = self
            .http
            .post(&url)
            .json(&request)
            .send()
            .await
            .context("Jito bundle submission request failed")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("Jito sendBundle failed (HTTP {}): {}", status, body);
        }

        let rpc_resp: JitoRpcResponse = resp
            .json()
            .await
            .context("Failed to parse Jito sendBundle response")?;

        if let Some(err) = rpc_resp.error {
            anyhow::bail!("Jito sendBundle RPC error: {}", err);
        }

        let bundle_id = rpc_resp
            .result
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .ok_or_else(|| anyhow::anyhow!("Jito sendBundle returned no bundle ID"))?;

        info!(bundle_id = %bundle_id, "Bundle submitted to Jito");
        Ok(bundle_id)
    }

    /// Poll Jito's block engine for the bundle status until it lands or times out.
    /// Returns the first transaction signature on success.
    async fn poll_bundle_status(&self, bundle_id: &str) -> Result<BundleOutcome> {
        let url = format!("{}/api/v1/bundles", self.config.block_engine_url);
        let deadline = tokio::time::Instant::now() + BUNDLE_POLL_TIMEOUT;

        loop {
            if tokio::time::Instant::now() >= deadline {
                return Ok(BundleOutcome::Timeout);
            }

            tokio::time::sleep(BUNDLE_POLL_INTERVAL).await;

            let request = JitoRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: 1,
                method: "getBundleStatuses".to_string(),
                params: serde_json::json!([[bundle_id]]),
            };

            let resp = match self.http.post(&url).json(&request).send().await {
                Ok(r) => r,
                Err(e) => {
                    warn!(error = %e, "Jito status poll request failed, retrying");
                    continue;
                }
            };

            if !resp.status().is_success() {
                warn!(
                    status = %resp.status(),
                    "Jito getBundleStatuses non-200 response, retrying"
                );
                continue;
            }

            let rpc_resp: JitoRpcResponse = match resp.json().await {
                Ok(r) => r,
                Err(e) => {
                    warn!(error = %e, "Failed to parse bundle status response, retrying");
                    continue;
                }
            };

            if let Some(err) = &rpc_resp.error {
                warn!(error = %err, "Jito getBundleStatuses RPC error, retrying");
                continue;
            }

            // result is an array of BundleStatus objects (one per queried bundle_id)
            let statuses: Vec<BundleStatus> = match rpc_resp.result {
                Some(val) => {
                    // The result structure is { "value": [ ... ] }
                    let arr = val
                        .get("value")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .or_else(|| val.as_array().cloned())
                        .unwrap_or_default();

                    arr.into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect()
                }
                None => Vec::new(),
            };

            if let Some(status) = statuses.first() {
                debug!(
                    bundle_id = %status.bundle_id,
                    confirmation = ?status.confirmation_status,
                    slot = ?status.slot,
                    "Bundle status update"
                );

                if let Some(ref err) = status.err {
                    return Ok(BundleOutcome::Failed(format!(
                        "Bundle execution error: {}",
                        err
                    )));
                }

                match status.confirmation_status.as_deref() {
                    Some("Landed") | Some("Confirmed") | Some("Finalized") => {
                        let sig = status
                            .transactions
                            .first()
                            .cloned()
                            .unwrap_or_else(|| bundle_id.to_string());
                        return Ok(BundleOutcome::Landed { signature: sig });
                    }
                    Some("Failed") => {
                        return Ok(BundleOutcome::Failed("Bundle status: Failed".to_string()));
                    }
                    _ => {
                        // Still processing, keep polling
                    }
                }
            }
        }
    }

    /// Fallback: send the signed swap transaction directly to Solana RPC
    /// when the Jito bundle fails.
    async fn fallback_rpc_send(&self, signed_tx_b64: &str) -> Result<String> {
        info!("Falling back to direct RPC submission");

        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendTransaction",
            "params": [
                signed_tx_b64,
                { "encoding": "base64" }
            ]
        });

        let resp = self
            .http
            .post(&self.config.rpc_url)
            .json(&request)
            .send()
            .await
            .context("Fallback RPC sendTransaction request failed")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!(
                "Fallback sendTransaction failed (HTTP {}): {}",
                status,
                body
            );
        }

        let rpc_resp: JitoRpcResponse = resp
            .json()
            .await
            .context("Failed to parse fallback sendTransaction response")?;

        if let Some(err) = rpc_resp.error {
            anyhow::bail!("Fallback sendTransaction RPC error: {}", err);
        }

        let signature = rpc_resp
            .result
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .ok_or_else(|| anyhow::anyhow!("Fallback sendTransaction returned no signature"))?;

        info!(signature = %signature, "Transaction sent via fallback RPC");
        Ok(signature)
    }
}

#[async_trait]
impl super::ExecutionBackend for JitoBackend {
    fn name(&self) -> &str {
        "jito"
    }

    async fn execute_swap(&self, params: super::SwapParams) -> anyhow::Result<super::SwapResult> {
        if params.direction == Direction::Hold {
            anyhow::bail!("Cannot execute swap for Hold direction");
        }

        let slippage_bps = if params.slippage_bps > 0 {
            params.slippage_bps
        } else {
            self.config.slippage_bps
        };

        // Validate size_sol before lamport conversion
        if !params.size_sol.is_finite() || params.size_sol <= 0.0 {
            anyhow::bail!("Invalid trade size: {} SOL", params.size_sol);
        }

        // Determine input/output mints and amount
        let (input_mint, output_mint, amount_lamports) = match params.direction {
            Direction::Buy => {
                let lamports = (params.size_sol * LAMPORTS_PER_SOL).min(u64::MAX as f64) as u64;
                if lamports == 0 {
                    anyhow::bail!("Trade size too small: results in 0 lamports");
                }
                (SOL_MINT.to_string(), params.token_mint.clone(), lamports)
            }
            Direction::Sell => {
                let lamports = (params.size_sol * LAMPORTS_PER_SOL).min(u64::MAX as f64) as u64;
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
            tip_lamports = self.config.tip_lamports,
            "Executing Jito bundle swap"
        );

        // Step 1: Get Jupiter quote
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
            "Quote received for Jito bundle"
        );

        // Step 2: Get swap transaction from Jupiter
        let user_pubkey = match &self.keypair {
            Some(kp) => kp.pubkey().to_string(),
            None => anyhow::bail!("No keypair configured -- cannot build swap transaction"),
        };

        let swap_tx_b64 = self.get_swap_transaction(&quote, &user_pubkey).await?;

        // Step 3: Sign the swap transaction
        let signed_swap_b64 = self.sign_swap_transaction(&swap_tx_b64)?;

        // Step 4: Build tip transaction
        let tip_tx_b64 = self.build_tip_transaction().await?;

        // Step 5: Submit bundle (swap tx + tip tx) with retries
        let bundle_txs = vec![signed_swap_b64.clone(), tip_tx_b64];

        let mut last_error = None;
        for attempt in 1..=self.config.max_retries {
            debug!(
                attempt = attempt,
                max = self.config.max_retries,
                "Bundle submission attempt"
            );

            match self.submit_bundle(bundle_txs.clone()).await {
                Ok(bundle_id) => {
                    // Step 6: Poll for bundle landing
                    match self.poll_bundle_status(&bundle_id).await? {
                        BundleOutcome::Landed { signature } => {
                            info!(
                                signature = %signature,
                                bundle_id = %bundle_id,
                                attempt = attempt,
                                "Jito bundle landed"
                            );

                            let price = compute_price(params.direction, in_amount, out_amount);
                            let fee_sol = (self.config.priority_fee_lamports as f64
                                + self.config.tip_lamports as f64
                                + 5000.0)
                                / LAMPORTS_PER_SOL;

                            return Ok(super::SwapResult {
                                signature,
                                price,
                                size_sol: params.size_sol,
                                fee_sol,
                            });
                        }
                        BundleOutcome::Failed(reason) => {
                            warn!(
                                bundle_id = %bundle_id,
                                attempt = attempt,
                                reason = %reason,
                                "Jito bundle failed"
                            );
                            last_error = Some(reason);
                        }
                        BundleOutcome::Timeout => {
                            warn!(
                                bundle_id = %bundle_id,
                                attempt = attempt,
                                "Jito bundle timed out"
                            );
                            last_error = Some("Bundle poll timeout".to_string());
                        }
                    }
                }
                Err(e) => {
                    warn!(
                        attempt = attempt,
                        error = %e,
                        "Bundle submission failed"
                    );
                    last_error = Some(e.to_string());
                }
            }
        }

        // Step 7: Fallback to direct RPC after all retries exhausted
        let fallback_reason = last_error.unwrap_or_else(|| "unknown".to_string());
        warn!(
            reason = %fallback_reason,
            "All Jito bundle attempts failed, falling back to direct RPC"
        );

        let signature = self.fallback_rpc_send(&signed_swap_b64).await?;

        let price = compute_price(params.direction, in_amount, out_amount);
        let fee_sol = (self.config.priority_fee_lamports as f64 + 5000.0) / LAMPORTS_PER_SOL;

        Ok(super::SwapResult {
            signature,
            price,
            size_sol: params.size_sol,
            fee_sol,
        })
    }

    async fn health_check(&self) -> anyhow::Result<bool> {
        // Check both Jupiter API and Jito block engine
        let jup_url = format!("{}/health", self.config.jupiter_api_url);
        let jup_ok = match self.http.get(&jup_url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(e) => {
                warn!(error = %e, "Jupiter health check failed");
                false
            }
        };

        // Jito block engine doesn't have a dedicated health endpoint, so we
        // try a lightweight getBundleStatuses with an empty list.
        let jito_url = format!("{}/api/v1/bundles", self.config.block_engine_url);
        let jito_request = JitoRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: 1,
            method: "getBundleStatuses".to_string(),
            params: serde_json::json!([[]]),
        };

        let jito_ok = match self.http.post(&jito_url).json(&jito_request).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(e) => {
                warn!(error = %e, "Jito block engine health check failed");
                false
            }
        };

        Ok(jup_ok && jito_ok)
    }
}

// --- Internal types ---

#[allow(dead_code)]
enum BundleOutcome {
    Landed { signature: String },
    Failed(String),
    Timeout,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct JitoRpcRequest {
    jsonrpc: String,
    id: u64,
    method: String,
    params: serde_json::Value,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct JitoRpcResponse {
    result: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct BundleStatus {
    bundle_id: String,
    transactions: Vec<String>,
    slot: Option<u64>,
    confirmation_status: Option<String>,
    err: Option<serde_json::Value>,
}

// --- Helpers ---

#[allow(dead_code)]
fn pick_random_tip_account() -> Result<Pubkey> {
    let mut rng = rand::thread_rng();
    let account_str = JITO_TIP_ACCOUNTS
        .choose(&mut rng)
        .ok_or_else(|| anyhow::anyhow!("Empty tip accounts list"))?;

    account_str
        .parse::<Pubkey>()
        .with_context(|| format!("Invalid tip account pubkey: {}", account_str))
}

#[allow(dead_code)]
fn compute_price(direction: Direction, in_amount: u64, out_amount: u64) -> f64 {
    match direction {
        Direction::Buy => {
            if out_amount > 0 {
                (in_amount as f64 / LAMPORTS_PER_SOL) / (out_amount as f64)
            } else {
                0.0
            }
        }
        Direction::Sell => {
            if in_amount > 0 {
                (out_amount as f64 / LAMPORTS_PER_SOL) / (in_amount as f64)
            } else {
                0.0
            }
        }
        Direction::Hold => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let cfg = JitoConfig::default();
        assert_eq!(cfg.slippage_bps, 100);
        assert_eq!(cfg.tip_lamports, 10_000);
        assert_eq!(cfg.max_retries, 3);
        assert_eq!(cfg.block_engine_url, DEFAULT_BLOCK_ENGINE);
        assert_eq!(cfg.jupiter_api_url, DEFAULT_JUPITER_API);
        assert_eq!(cfg.priority_fee_lamports, 10_000);
    }

    #[test]
    fn new_backend_from_rpc_url() {
        let backend = JitoBackend::new("https://api.devnet.solana.com").unwrap();
        assert_eq!(backend.config.rpc_url, "https://api.devnet.solana.com");
        assert!(backend.keypair.is_none());
    }

    #[test]
    fn backend_name() {
        let backend = JitoBackend::new("https://api.devnet.solana.com").unwrap();
        assert_eq!(
            <JitoBackend as super::super::ExecutionBackend>::name(&backend),
            "jito"
        );
    }

    #[test]
    fn random_tip_account_is_valid() {
        for _ in 0..50 {
            let pubkey = pick_random_tip_account().unwrap();
            assert_ne!(pubkey, Pubkey::default());
        }
    }

    #[test]
    fn all_tip_accounts_parse() {
        for account in JITO_TIP_ACCOUNTS {
            let pk: Pubkey = account.parse().unwrap();
            assert_ne!(pk, Pubkey::default());
        }
    }

    #[test]
    fn compute_price_buy() {
        // Bought 1000 tokens with 0.5 SOL
        let price = compute_price(Direction::Buy, 500_000_000, 1000);
        assert!((price - 0.0005).abs() < 1e-10);
    }

    #[test]
    fn compute_price_sell() {
        // Sold 2000 tokens for 1.0 SOL
        let price = compute_price(Direction::Sell, 2000, 1_000_000_000);
        assert!((price - 0.0005).abs() < 1e-10);
    }

    #[test]
    fn compute_price_zero_amount() {
        assert_eq!(compute_price(Direction::Buy, 100, 0), 0.0);
        assert_eq!(compute_price(Direction::Sell, 0, 100), 0.0);
        assert_eq!(compute_price(Direction::Hold, 100, 100), 0.0);
    }
}
