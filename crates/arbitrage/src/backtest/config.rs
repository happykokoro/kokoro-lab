use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct BacktestConfig {
    pub strategy: StrategyConfig,
    pub costs: CostsConfig,
    pub simulation: SimulationConfig,
    pub data: DataConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StrategyConfig {
    #[serde(default = "default_min_spread_threshold_bps")]
    pub min_spread_threshold_bps: u32,
    #[serde(default = "default_min_net_profit_bps")]
    pub min_net_profit_bps: i32,
    #[serde(default = "default_min_net_profit_sol")]
    pub min_net_profit_sol: f64,
    #[serde(default = "default_trade_sizes_sol")]
    pub trade_sizes_sol: Vec<f64>,
    #[serde(default = "default_dedup_cooldown_secs")]
    pub dedup_cooldown_secs: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CostsConfig {
    #[serde(default = "default_jupiter_fee_bps")]
    pub jupiter_fee_bps: u32,
    #[serde(default = "default_raydium_fee_bps")]
    pub raydium_fee_bps: u32,
    #[serde(default = "default_orca_fee_bps")]
    pub orca_fee_bps: u32,
    #[serde(default = "default_slippage_buffer_bps")]
    pub slippage_buffer_bps: u32,
    #[serde(default = "default_tx_fee_lamports")]
    pub tx_fee_lamports: u64,
    #[serde(default = "default_tip_profit_pct")]
    pub tip_profit_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimulationConfig {
    #[serde(default = "default_execution_success_rate")]
    pub execution_success_rate: f64,
    #[serde(default = "default_bundle_land_rate")]
    pub bundle_land_rate: f64,
    #[serde(default = "default_latency_ms")]
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DataConfig {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub csv_path: String,
    #[serde(default = "default_synthetic_tokens")]
    pub synthetic_tokens: usize,
    #[serde(default = "default_synthetic_steps")]
    pub synthetic_steps: usize,
    #[serde(default = "default_synthetic_interval_secs")]
    pub synthetic_interval_secs: i64,
    #[serde(default = "default_synthetic_base_spread_bps")]
    pub synthetic_base_spread_bps: u32,
    #[serde(default = "default_synthetic_volatility")]
    pub synthetic_volatility: f64,
}

fn default_min_spread_threshold_bps() -> u32 {
    7
}
fn default_min_net_profit_bps() -> i32 {
    5
}
fn default_min_net_profit_sol() -> f64 {
    0.001
}
fn default_trade_sizes_sol() -> Vec<f64> {
    vec![0.5, 1.0, 2.0, 5.0]
}
fn default_dedup_cooldown_secs() -> i64 {
    30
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
fn default_tx_fee_lamports() -> u64 {
    15000
}
fn default_tip_profit_pct() -> f64 {
    0.50
}
fn default_execution_success_rate() -> f64 {
    0.70
}
fn default_bundle_land_rate() -> f64 {
    0.85
}
fn default_latency_ms() -> u64 {
    500
}
fn default_mode() -> String {
    "synthetic".into()
}
fn default_synthetic_tokens() -> usize {
    5
}
fn default_synthetic_steps() -> usize {
    1000
}
fn default_synthetic_interval_secs() -> i64 {
    5
}
fn default_synthetic_base_spread_bps() -> u32 {
    15
}
fn default_synthetic_volatility() -> f64 {
    0.02
}

