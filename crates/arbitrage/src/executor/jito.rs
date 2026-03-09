use anyhow::{Context, Result};
use rand::Rng;
use serde::{Deserialize, Serialize};
#[allow(deprecated)]
use solana_sdk::system_instruction;
use solana_sdk::{
    hash::Hash, message::Message, pubkey::Pubkey, signer::Signer, transaction::Transaction,
};
use std::str::FromStr;
use tracing::{debug, info, warn};

use super::config::JitoExecutorConfig;

const JITO_TIP_ACCOUNTS: [&str; 8] = [
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
    "HFqU5x63VTqvQss8hp11i4bVqkfRtQ7NmXwkiYx3Gbyj",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
    "ADaUMid9yfUytqMBgopwjb2DTLSLuiv6fQS4YLWU3USB",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
    "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
    "DttWaMuVvTiDuNE4E4WjnXgEmSRTiW2ALYKW2PinEVFN",
    "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub enum BundleStatus {
    Invalid,
    Pending,
    Failed,
    Landed,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BundleLandingResult {
    pub status: BundleStatus,
    pub bundle_id: String,
    pub slot: Option<u64>,
}

pub struct JitoClient {
    config: JitoExecutorConfig,
    http: reqwest::Client,
}

#[derive(Debug, Serialize)]
struct JsonRpcRequest {
    jsonrpc: &'static str,
    id: u64,
    method: String,
    params: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct JsonRpcResponse<T> {
    #[allow(dead_code)]
    jsonrpc: String,
    #[allow(dead_code)]
    id: u64,
    result: Option<T>,
    error: Option<JsonRpcError>,
}

#[derive(Debug, Deserialize)]
struct JsonRpcError {
    #[allow(dead_code)]
    code: i64,
    message: String,
}

#[derive(Debug, Deserialize)]
struct BundleStatusResponse {
    #[allow(dead_code)]
    context: serde_json::Value,
    value: Vec<BundleStatusValue>,
}

#[derive(Debug, Deserialize)]
struct BundleStatusValue {
    #[allow(dead_code)]
    bundle_id: String,
    #[serde(default)]
    confirmation_status: Option<String>,
    #[serde(default)]
    err: Option<serde_json::Value>,
    #[serde(default)]
    #[allow(dead_code)]
    slot: Option<u64>,
}

fn random_tip_account() -> Pubkey {
    let idx = rand::thread_rng().gen_range(0..JITO_TIP_ACCOUNTS.len());
    Pubkey::from_str(JITO_TIP_ACCOUNTS[idx]).expect("Invalid tip account pubkey")
}

impl JitoClient {
    pub fn new(config: &JitoExecutorConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(config.bundle_timeout_ms))
            .build()
            .expect("Failed to build HTTP client");

        Self {
            config: config.clone(),
            http,
        }
    }

    pub fn build_tip_transaction(
        &self,
        payer: &dyn Signer,
        blockhash: Hash,
        tip_lamports: Option<u64>,
    ) -> Transaction {
        let tip_account = random_tip_account();
        let tip = tip_lamports.unwrap_or(self.config.tip_lamports);
        let ix = system_instruction::transfer(&payer.pubkey(), &tip_account, tip);

        let msg = Message::new(&[ix], Some(&payer.pubkey()));
        let mut tx = Transaction::new_unsigned(msg);
        tx.sign(&[payer], blockhash);
        tx
    }

    pub async fn submit_bundle(&self, transactions: &[Vec<u8>]) -> Result<String> {
        let encoded_txs: Vec<String> = transactions
            .iter()
            .map(|tx| bs58::encode(tx).into_string())
            .collect();

        let request = JsonRpcRequest {
            jsonrpc: "2.0",
            id: 1,
            method: "sendBundle".into(),
            params: serde_json::json!([encoded_txs]),
        };

        debug!("Submitting Jito bundle with {} txs", transactions.len());

        let response = self
            .http
            .post(&self.config.block_engine_url)
            .json(&request)
            .send()
            .await
            .context("Jito bundle submission failed")?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!("Jito bundle submit HTTP error ({}): {}", status, body);
        }

        let rpc_resp: JsonRpcResponse<String> = response
            .json()
            .await
            .context("Failed to parse Jito bundle response")?;

        if let Some(err) = rpc_resp.error {
            anyhow::bail!("Jito RPC error: {}", err.message);
        }

        let bundle_id = rpc_resp.result.context("No bundle_id in Jito response")?;

        info!("Jito bundle submitted: {}", bundle_id);
        Ok(bundle_id)
    }

    pub async fn get_bundle_status(&self, bundle_id: &str) -> Result<BundleStatus> {
        let request = JsonRpcRequest {
            jsonrpc: "2.0",
            id: 1,
            method: "getBundleStatuses".into(),
            params: serde_json::json!([[bundle_id]]),
        };

        let response = self
            .http
            .post(&self.config.block_engine_url)
            .json(&request)
            .send()
            .await
            .context("Jito status request failed")?;

        let rpc_resp: JsonRpcResponse<BundleStatusResponse> = response
            .json()
            .await
            .context("Failed to parse Jito status response")?;

        if let Some(err) = rpc_resp.error {
            anyhow::bail!("Jito status RPC error: {}", err.message);
        }

        let status_resp = rpc_resp.result.context("No result in status response")?;

        if status_resp.value.is_empty() {
            return Ok(BundleStatus::Pending);
        }

        let entry = &status_resp.value[0];
        if entry.err.is_some() {
            return Ok(BundleStatus::Failed);
        }

        match entry.confirmation_status.as_deref() {
            Some("confirmed" | "finalized") => Ok(BundleStatus::Landed),
            Some("processed") => Ok(BundleStatus::Pending),
            _ => Ok(BundleStatus::Pending),
        }
    }

    pub async fn wait_for_landing(&self, bundle_id: &str) -> Result<BundleLandingResult> {
        let timeout = std::time::Duration::from_millis(self.config.bundle_timeout_ms);
        let fast_poll = std::time::Duration::from_millis(self.config.poll_interval_ms);
        let slow_poll = std::time::Duration::from_millis(2_000);
        let fast_phase = std::time::Duration::from_millis(2_000);
        let start = std::time::Instant::now();

        loop {
            if start.elapsed() > timeout {
                return Ok(BundleLandingResult {
                    status: BundleStatus::Failed,
                    bundle_id: bundle_id.to_string(),
                    slot: None,
                });
            }

            match self.get_bundle_status(bundle_id).await {
                Ok(BundleStatus::Landed) => {
                    info!("Bundle {} landed!", bundle_id);
                    return Ok(BundleLandingResult {
                        status: BundleStatus::Landed,
                        bundle_id: bundle_id.to_string(),
                        slot: None,
                    });
                }
                Ok(BundleStatus::Failed) => {
                    warn!("Bundle {} failed", bundle_id);
                    return Ok(BundleLandingResult {
                        status: BundleStatus::Failed,
                        bundle_id: bundle_id.to_string(),
                        slot: None,
                    });
                }
                Ok(BundleStatus::Invalid) => {
                    warn!("Bundle {} invalid", bundle_id);
                    return Ok(BundleLandingResult {
                        status: BundleStatus::Invalid,
                        bundle_id: bundle_id.to_string(),
                        slot: None,
                    });
                }
                Ok(BundleStatus::Pending) => {
                    debug!("Bundle {} still pending...", bundle_id);
                }
                Err(e) => {
                    warn!("Error polling bundle status: {:#}", e);
                }
            }

            let interval = if start.elapsed() < fast_phase {
                fast_poll
            } else {
                slow_poll
            };
            tokio::time::sleep(interval).await;
        }
    }

    pub async fn submit_with_retry<F>(&self, build_txs: &F) -> Result<BundleLandingResult>
    where
        F: Fn() -> Result<Vec<Vec<u8>>> + Send + Sync,
    {
        let mut delay_ms = 1000u64;

        for attempt in 0..self.config.max_retries {
            let transactions = build_txs()?;
            match self.submit_bundle(&transactions).await {
                Ok(bundle_id) => {
                    let result = self.wait_for_landing(&bundle_id).await?;
                    match result.status {
                        BundleStatus::Landed => return Ok(result),
                        BundleStatus::Pending | BundleStatus::Failed | BundleStatus::Invalid => {
                            if attempt + 1 < self.config.max_retries {
                                warn!(
                                    "Bundle {:?}, retrying in {}ms (attempt {}/{})",
                                    result.status,
                                    delay_ms,
                                    attempt + 1,
                                    self.config.max_retries
                                );
                                tokio::time::sleep(std::time::Duration::from_millis(delay_ms))
                                    .await;
                                delay_ms *= 2;
                            } else {
                                return Ok(result);
                            }
                        }
                    }
                }
                Err(e) => {
                    if attempt + 1 < self.config.max_retries {
                        warn!("Bundle submit error, retrying in {}ms: {:#}", delay_ms, e);
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                        delay_ms *= 2;
                    } else {
                        return Err(e);
                    }
                }
            }
        }

        anyhow::bail!("All bundle retry attempts exhausted")
    }
}

