use serde::Deserialize;
use shared::config::{RedisConfig, ServerConfig};

#[derive(Debug, Clone, Deserialize)]
pub struct ArbitrageExecutorConfig {
    #[serde(default = "default_server")]
    pub server: ServerConfig,
    #[serde(default)]
    pub redis: RedisConfig,
    #[serde(default)]
    pub bot: BotConfig,
    #[serde(default)]
    pub jupiter: JupiterConfig,
    #[serde(default)]
    pub jito: JitoExecutorConfig,
    #[serde(default)]
    pub execution: ExecutionConfig,
    #[serde(default)]
    pub profitability: ProfitabilityConfig,
    #[serde(default)]
    pub solana: SolanaConfig,
}

fn default_server() -> ServerConfig {
    ServerConfig {
        host: "0.0.0.0".into(),
        port: 4007,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct BotConfig {
    #[serde(default = "default_bot_id")]
    pub bot_id: String,
    #[serde(default = "default_user_id")]
    pub user_id: String,
    #[serde(default = "default_keypair_path")]
    pub keypair_path: String,
    #[serde(default)]
    pub keypair_index: u32,
    #[serde(default = "default_capital_sol")]
    pub capital_sol: f64,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            bot_id: default_bot_id(),
            user_id: default_user_id(),
            keypair_path: default_keypair_path(),
            keypair_index: 0,
            capital_sol: default_capital_sol(),
        }
    }
}

fn default_bot_id() -> String {
    "arb-executor-1".into()
}
fn default_user_id() -> String {
    "system".into()
}
fn default_keypair_path() -> String {
    "./executor-keypair.json".into()
}
fn default_capital_sol() -> f64 {
    5.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct JupiterConfig {
    #[serde(default = "default_jupiter_api_url")]
    pub api_url: String,
    #[serde(default = "default_slippage_bps")]
    pub slippage_bps: u32,
    #[serde(default = "default_jupiter_timeout_ms")]
    pub timeout_ms: u64,
}

impl Default for JupiterConfig {
    fn default() -> Self {
        Self {
            api_url: default_jupiter_api_url(),
            slippage_bps: default_slippage_bps(),
            timeout_ms: default_jupiter_timeout_ms(),
        }
    }
}

fn default_jupiter_api_url() -> String {
    "https://quote-api.jup.ag/v6".into()
}
fn default_slippage_bps() -> u32 {
    50
}
fn default_jupiter_timeout_ms() -> u64 {
    5000
}

#[derive(Debug, Clone, Deserialize)]
pub struct JitoExecutorConfig {
    #[serde(default = "default_block_engine_url")]
    pub block_engine_url: String,
    #[serde(default = "default_tip_lamports")]
    pub tip_lamports: u64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_bundle_timeout_ms")]
    pub bundle_timeout_ms: u64,
    #[serde(default = "default_poll_interval_ms")]
    pub poll_interval_ms: u64,
}

impl Default for JitoExecutorConfig {
    fn default() -> Self {
        Self {
            block_engine_url: default_block_engine_url(),
            tip_lamports: default_tip_lamports(),
            max_retries: default_max_retries(),
            bundle_timeout_ms: default_bundle_timeout_ms(),
            poll_interval_ms: default_poll_interval_ms(),
        }
    }
}

fn default_block_engine_url() -> String {
    "https://mainnet.block-engine.jito.wtf/api/v1/bundles".into()
}
fn default_tip_lamports() -> u64 {
    10_000
}
fn default_max_retries() -> u32 {
    3
}
fn default_bundle_timeout_ms() -> u64 {
    8_000
}
fn default_poll_interval_ms() -> u64 {
    400
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExecutionConfig {
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
    #[serde(default = "default_cooldown_ms")]
    pub cooldown_ms: u64,
    #[serde(default = "default_max_slippage_bps")]
    pub max_slippage_bps: u32,
    #[serde(default = "default_min_profit_threshold")]
    pub min_profit_threshold_sol: f64,
    #[serde(default = "default_requote_max_deviation_pct")]
    pub requote_max_deviation_pct: f64,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            max_concurrent: default_max_concurrent(),
            cooldown_ms: default_cooldown_ms(),
            max_slippage_bps: default_max_slippage_bps(),
            min_profit_threshold_sol: default_min_profit_threshold(),
            requote_max_deviation_pct: default_requote_max_deviation_pct(),
        }
    }
}

fn default_max_concurrent() -> usize {
    3
}
fn default_cooldown_ms() -> u64 {
    1000
}
fn default_max_slippage_bps() -> u32 {
    100
}
fn default_min_profit_threshold() -> f64 {
    0.001
}
fn default_requote_max_deviation_pct() -> f64 {
    5.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct SolanaConfig {
    #[serde(default = "default_rpc_url")]
    pub rpc_url: String,
}

impl Default for SolanaConfig {
    fn default() -> Self {
        Self {
            rpc_url: default_rpc_url(),
        }
    }
}

fn default_rpc_url() -> String {
    "https://api.devnet.solana.com".into()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfitabilityConfig {
    #[serde(default = "default_min_net_profit_sol")]
    pub min_net_profit_sol: f64,
    #[serde(default = "default_min_net_profit_bps")]
    pub min_net_profit_bps: u32,
    #[serde(default = "default_slippage_buffer_bps")]
    pub slippage_buffer_bps: u32,
    #[serde(default = "default_profitability_min_tip")]
    pub min_tip_lamports: u64,
    #[serde(default = "default_profitability_max_tip")]
    pub max_tip_lamports: u64,
    #[serde(default = "default_profitability_tip_pct")]
    pub tip_profit_pct: f64,
    #[serde(default = "default_profitability_tip_ema")]
    pub tip_ema_alpha: f64,
    #[serde(default = "default_competition_window")]
    pub competition_window: usize,
    #[serde(default = "default_urgency_max_multiplier")]
    pub urgency_max_multiplier: f64,
    #[serde(default = "default_failure_escalation_pct")]
    pub failure_escalation_pct: f64,
    #[serde(default = "default_max_competition_multiplier")]
    pub max_competition_multiplier: f64,
    #[serde(default = "default_competition_decay_per_success")]
    pub competition_decay_per_success: f64,
    #[serde(default = "default_idle_decay_secs")]
    pub idle_decay_secs: u64,
    #[serde(default = "default_idle_decay_rate")]
    pub idle_decay_rate: f64,
}

impl Default for ProfitabilityConfig {
    fn default() -> Self {
        Self {
            min_net_profit_sol: default_min_net_profit_sol(),
            min_net_profit_bps: default_min_net_profit_bps(),
            slippage_buffer_bps: default_slippage_buffer_bps(),
            min_tip_lamports: default_profitability_min_tip(),
            max_tip_lamports: default_profitability_max_tip(),
            tip_profit_pct: default_profitability_tip_pct(),
            tip_ema_alpha: default_profitability_tip_ema(),
            competition_window: default_competition_window(),
            urgency_max_multiplier: default_urgency_max_multiplier(),
            failure_escalation_pct: default_failure_escalation_pct(),
            max_competition_multiplier: default_max_competition_multiplier(),
            competition_decay_per_success: default_competition_decay_per_success(),
            idle_decay_secs: default_idle_decay_secs(),
            idle_decay_rate: default_idle_decay_rate(),
        }
    }
}

fn default_min_net_profit_sol() -> f64 {
    0.001
}
fn default_min_net_profit_bps() -> u32 {
    5
}
fn default_slippage_buffer_bps() -> u32 {
    10
}
fn default_profitability_min_tip() -> u64 {
    10_000
}
fn default_profitability_max_tip() -> u64 {
    10_000_000
}
fn default_profitability_tip_pct() -> f64 {
    0.50
}
fn default_profitability_tip_ema() -> f64 {
    0.1
}
fn default_competition_window() -> usize {
    20
}
fn default_urgency_max_multiplier() -> f64 {
    1.5
}
fn default_failure_escalation_pct() -> f64 {
    0.20
}
fn default_max_competition_multiplier() -> f64 {
    3.0
}
fn default_competition_decay_per_success() -> f64 {
    0.15
}
fn default_idle_decay_secs() -> u64 {
    60
}
fn default_idle_decay_rate() -> f64 {
    0.05
}
