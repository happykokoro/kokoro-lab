use serde::Deserialize;
use shared::config::{RedisConfig, ServerConfig};

#[derive(Debug, Clone, Deserialize)]
pub struct ArbitrageScannerConfig {
    #[serde(default = "default_server")]
    pub server: ServerConfig,
    #[serde(default)]
    pub redis: RedisConfig,
    #[serde(default)]
    pub scanner: ScannerConfig,
    #[serde(default)]
    pub profitability: ProfitabilityConfig,
    #[serde(default)]
    pub jito: JitoConfig,
    #[serde(default)]
    pub tokens: Vec<TokenEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScannerConfig {
    #[serde(default = "default_scan_interval_ms")]
    pub scan_interval_ms: u64,
    #[serde(default = "default_min_spread_threshold_bps")]
    pub min_spread_threshold_bps: u32,
    #[serde(default = "default_max_tokens_per_cycle")]
    pub max_tokens_per_cycle: usize,
    #[serde(default = "default_dedup_cooldown_secs")]
    pub dedup_cooldown_secs: i64,
    #[serde(default = "default_opportunity_ttl_secs")]
    pub opportunity_ttl_secs: i64,
}

impl Default for ScannerConfig {
    fn default() -> Self {
        Self {
            scan_interval_ms: default_scan_interval_ms(),
            min_spread_threshold_bps: default_min_spread_threshold_bps(),
            max_tokens_per_cycle: default_max_tokens_per_cycle(),
            dedup_cooldown_secs: default_dedup_cooldown_secs(),
            opportunity_ttl_secs: default_opportunity_ttl_secs(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfitabilityConfig {
    #[serde(default = "default_min_net_profit_bps")]
    pub min_net_profit_bps: u32,
    #[serde(default = "default_default_trade_size_sol")]
    pub default_trade_size_sol: f64,
    #[serde(default = "default_trade_sizes_sol")]
    pub trade_sizes_sol: Vec<f64>,
    #[serde(default = "default_jupiter_fee_bps")]
    pub jupiter_fee_bps: u32,
    #[serde(default = "default_raydium_fee_bps")]
    pub raydium_fee_bps: u32,
    #[serde(default = "default_orca_fee_bps")]
    pub orca_fee_bps: u32,
    #[serde(default = "default_slippage_buffer_bps")]
    pub slippage_buffer_bps: u32,
    #[serde(default = "default_jupiter_quote_url")]
    pub jupiter_quote_url: String,
    #[serde(default = "default_slippage_refresh_secs")]
    pub slippage_refresh_secs: u64,
    #[serde(default = "default_quote_slippage_bps")]
    pub quote_slippage_bps: u32,
    #[serde(default = "default_fallback_pool_liquidity_sol")]
    pub fallback_pool_liquidity_sol: f64,
}

impl Default for ProfitabilityConfig {
    fn default() -> Self {
        Self {
            min_net_profit_bps: default_min_net_profit_bps(),
            default_trade_size_sol: default_default_trade_size_sol(),
            trade_sizes_sol: default_trade_sizes_sol(),
            jupiter_fee_bps: default_jupiter_fee_bps(),
            raydium_fee_bps: default_raydium_fee_bps(),
            orca_fee_bps: default_orca_fee_bps(),
            slippage_buffer_bps: default_slippage_buffer_bps(),
            jupiter_quote_url: default_jupiter_quote_url(),
            slippage_refresh_secs: default_slippage_refresh_secs(),
            quote_slippage_bps: default_quote_slippage_bps(),
            fallback_pool_liquidity_sol: default_fallback_pool_liquidity_sol(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct JitoConfig {
    #[serde(default = "default_min_tip_lamports")]
    pub min_tip_lamports: u64,
    #[serde(default = "default_max_tip_lamports")]
    pub max_tip_lamports: u64,
    #[serde(default = "default_tip_profit_pct")]
    pub tip_profit_pct: f64,
    #[serde(default = "default_tip_ema_alpha")]
    pub tip_ema_alpha: f64,
}

impl Default for JitoConfig {
    fn default() -> Self {
        Self {
            min_tip_lamports: default_min_tip_lamports(),
            max_tip_lamports: default_max_tip_lamports(),
            tip_profit_pct: default_tip_profit_pct(),
            tip_ema_alpha: default_tip_ema_alpha(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TokenEntry {
    pub mint: String,
    pub symbol: String,
}

fn default_server() -> ServerConfig {
    ServerConfig {
        host: "0.0.0.0".into(),
        port: 4006,
    }
}

fn default_scan_interval_ms() -> u64 {
    2000
}
fn default_min_spread_threshold_bps() -> u32 {
    50
}
fn default_max_tokens_per_cycle() -> usize {
    20
}
fn default_dedup_cooldown_secs() -> i64 {
    30
}
fn default_opportunity_ttl_secs() -> i64 {
    60
}

fn default_min_net_profit_bps() -> u32 {
    10
}
fn default_default_trade_size_sol() -> f64 {
    1.0
}
fn default_trade_sizes_sol() -> Vec<f64> {
    vec![0.5, 1.0, 2.0, 5.0]
}
fn default_jupiter_fee_bps() -> u32 {
    4
}
fn default_raydium_fee_bps() -> u32 {
    25
}
fn default_orca_fee_bps() -> u32 {
    30
}
fn default_slippage_buffer_bps() -> u32 {
    10
}
fn default_jupiter_quote_url() -> String {
    "https://quote-api.jup.ag/v6".into()
}
fn default_slippage_refresh_secs() -> u64 {
    30
}

fn default_quote_slippage_bps() -> u32 {
    50
}
fn default_fallback_pool_liquidity_sol() -> f64 {
    500.0
}

fn default_min_tip_lamports() -> u64 {
    10_000
}
fn default_max_tip_lamports() -> u64 {
    10_000_000
}
fn default_tip_profit_pct() -> f64 {
    0.50
}
fn default_tip_ema_alpha() -> f64 {
    0.1
}
