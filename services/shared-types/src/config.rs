use anyhow::Result;
use serde::Deserialize;
use std::path::Path;

use crate::types::TrackedWallet;

// ══════════════════════════════════════════════════════════════════
//  Service-agnostic configuration types
//  Each microservice uses a subset of these configs.
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkConfig {
    pub rpc_url: String,
    pub ws_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RedisConfig {
    #[serde(default = "default_redis_url")]
    pub url: String,
    #[serde(default = "default_consumer_group")]
    pub consumer_group: String,
}

impl Default for RedisConfig {
    fn default() -> Self {
        Self {
            url: default_redis_url(),
            consumer_group: default_consumer_group(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct WalletsConfig {
    pub tracked: Vec<TrackedWallet>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SignalConfig {
    #[serde(default = "default_min_confidence")]
    pub min_confidence: f64,
    #[serde(default = "default_min_safety_score")]
    pub min_safety_score: f64,
    #[serde(default = "default_min_liquidity")]
    pub min_liquidity_usd: f64,
    #[serde(default)]
    pub use_enhanced_signals: bool,
    #[serde(default)]
    pub use_ai_ensemble: bool,
    #[serde(default)]
    pub anthropic_api_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RiskConfig {
    #[serde(default = "default_max_open_positions")]
    pub max_open_positions: usize,
    #[serde(default = "default_max_position_size")]
    pub max_position_size_sol: f64,
    #[serde(default = "default_max_exposure")]
    pub max_exposure_per_token_pct: f64,
    #[serde(default = "default_max_trades_per_hour")]
    pub max_trades_per_hour: u32,
    #[serde(default = "default_risk_min_confidence")]
    pub min_confidence_override: f64,
    #[serde(default)]
    pub auto_execute: bool,
    #[serde(default = "default_approval_ttl")]
    pub approval_ttl_secs: i64,
    #[serde(default = "default_stop_loss")]
    pub stop_loss_pct: f64,
    #[serde(default = "default_take_profit")]
    pub take_profit_pct: f64,
    #[serde(default = "default_slippage")]
    pub slippage_tolerance_pct: f64,
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            max_open_positions: default_max_open_positions(),
            max_position_size_sol: default_max_position_size(),
            max_exposure_per_token_pct: default_max_exposure(),
            max_trades_per_hour: default_max_trades_per_hour(),
            min_confidence_override: default_risk_min_confidence(),
            auto_execute: false,
            approval_ttl_secs: default_approval_ttl(),
            stop_loss_pct: default_stop_loss(),
            take_profit_pct: default_take_profit(),
            slippage_tolerance_pct: default_slippage(),
        }
    }
}

// ── Default values ───────────────────────────────────────────

fn default_host() -> String {
    "0.0.0.0".into()
}
fn default_port() -> u16 {
    4000
}
fn default_redis_url() -> String {
    "redis://127.0.0.1:6379".into()
}
fn default_consumer_group() -> String {
    "trading-system".into()
}
fn default_min_confidence() -> f64 {
    0.7
}
fn default_min_safety_score() -> f64 {
    0.6
}
fn default_min_liquidity() -> f64 {
    10_000.0
}
fn default_max_open_positions() -> usize {
    10
}
fn default_max_position_size() -> f64 {
    5.0
}
fn default_max_exposure() -> f64 {
    0.15
}
fn default_max_trades_per_hour() -> u32 {
    20
}
fn default_risk_min_confidence() -> f64 {
    0.5
}
fn default_approval_ttl() -> i64 {
    300
}
fn default_stop_loss() -> f64 {
    -0.15
}
fn default_take_profit() -> f64 {
    0.50
}
fn default_slippage() -> f64 {
    1.0
}

/// Generic config loader from TOML file.
/// Supports env-var overrides so docker-compose environment values take priority:
///   REDIS_URL           → [redis].url
///   RPC_URL             → [network].rpc_url
///   SOLANA_RPC_URL      → [network].rpc_url  (alias)
///   DATABASE_URL        → [database].url
///   USDC_VAULT_ADDRESS  → [vault].usdc_vault_address
///   USDC_MINT           → [vault].usdc_mint
///   PLATFORM_URL        → [platform].url
///   PLATFORM_INTERNAL_API_KEY → [platform].internal_api_key
pub fn load_config<T: serde::de::DeserializeOwned>(path: impl AsRef<Path>) -> Result<T> {
    let content = std::fs::read_to_string(path)?;
    let mut table: toml::Value = toml::from_str(&content)?;

    // Helper to set a nested key: env_override(&mut table, "section", "key", "ENV_VAR")
    fn env_override(table: &mut toml::Value, section: &str, key: &str, env_var: &str) {
        if let Ok(val) = std::env::var(env_var) {
            if !val.is_empty() {
                if let Some(sec) = table.get_mut(section).and_then(|v| v.as_table_mut()) {
                    sec.insert(key.into(), toml::Value::String(val));
                }
            }
        }
    }

    env_override(&mut table, "redis", "url", "REDIS_URL");
    // Accept both RPC_URL and SOLANA_RPC_URL (SOLANA_RPC_URL takes precedence)
    env_override(&mut table, "network", "rpc_url", "RPC_URL");
    env_override(&mut table, "network", "rpc_url", "SOLANA_RPC_URL");
    env_override(&mut table, "database", "url", "DATABASE_URL");
    env_override(
        &mut table,
        "vault",
        "usdc_vault_address",
        "USDC_VAULT_ADDRESS",
    );
    env_override(&mut table, "vault", "usdc_mint", "USDC_MINT");
    env_override(&mut table, "platform", "url", "PLATFORM_URL");
    env_override(
        &mut table,
        "platform",
        "internal_api_key",
        "PLATFORM_INTERNAL_API_KEY",
    );

    let config: T = table.try_into()?;
    Ok(config)
}
