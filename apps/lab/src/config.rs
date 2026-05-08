use serde::Deserialize;

/// Lab application configuration. All values have sensible defaults
/// and can be overridden via environment variables.
#[derive(Debug, Clone, Deserialize)]
pub struct LabConfig {
    #[serde(default = "default_max_exposure")]
    pub max_exposure_per_token_pct: f64,
    #[serde(default = "default_max_trades")]
    pub max_trades_per_hour: u32,
    #[serde(default = "default_min_confidence")]
    pub min_confidence_override: f64,
    #[serde(default = "default_approval_ttl")]
    pub approval_ttl_secs: u64,
    #[serde(default = "default_slippage")]
    pub slippage_tolerance_pct: f64,

    #[serde(default = "default_circuit_breaker_threshold")]
    pub circuit_breaker_threshold: u32,
    #[serde(default = "default_trace_capacity")]
    pub trace_capacity: usize,
    #[serde(default = "default_expert_learning_rate")]
    pub expert_learning_rate: f64,
    #[serde(default = "default_backtest_workers")]
    pub backtest_workers: usize,
    #[serde(default = "default_consensus_window")]
    pub consensus_window_secs: u64,
}

fn default_max_exposure() -> f64 {
    0.25
}
fn default_max_trades() -> u32 {
    20
}
fn default_min_confidence() -> f64 {
    0.5
}
fn default_approval_ttl() -> u64 {
    300
}
fn default_slippage() -> f64 {
    1.0
}
fn default_circuit_breaker_threshold() -> u32 {
    5
}
fn default_trace_capacity() -> usize {
    1000
}
fn default_expert_learning_rate() -> f64 {
    0.1
}
fn default_backtest_workers() -> usize {
    3
}
fn default_consensus_window() -> u64 {
    300
}

impl Default for LabConfig {
    fn default() -> Self {
        Self {
            max_exposure_per_token_pct: default_max_exposure(),
            max_trades_per_hour: default_max_trades(),
            min_confidence_override: default_min_confidence(),
            approval_ttl_secs: default_approval_ttl(),
            slippage_tolerance_pct: default_slippage(),
            circuit_breaker_threshold: default_circuit_breaker_threshold(),
            trace_capacity: default_trace_capacity(),
            expert_learning_rate: default_expert_learning_rate(),
            backtest_workers: default_backtest_workers(),
            consensus_window_secs: default_consensus_window(),
        }
    }
}

impl LabConfig {
    /// Load config from environment variables with LAB_ prefix.
    /// Falls back to defaults for any unset value.
    pub fn from_env() -> Self {
        Self {
            max_exposure_per_token_pct: std::env::var("LAB_MAX_EXPOSURE_PCT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_max_exposure),
            max_trades_per_hour: std::env::var("LAB_MAX_TRADES_PER_HOUR")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_max_trades),
            min_confidence_override: std::env::var("LAB_MIN_CONFIDENCE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_min_confidence),
            approval_ttl_secs: std::env::var("LAB_APPROVAL_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_approval_ttl),
            slippage_tolerance_pct: std::env::var("LAB_SLIPPAGE_PCT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_slippage),
            circuit_breaker_threshold: std::env::var("LAB_CIRCUIT_BREAKER_THRESHOLD")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_circuit_breaker_threshold),
            trace_capacity: std::env::var("LAB_TRACE_CAPACITY")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_trace_capacity),
            expert_learning_rate: std::env::var("LAB_EXPERT_LEARNING_RATE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_expert_learning_rate),
            backtest_workers: std::env::var("LAB_BACKTEST_WORKERS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_backtest_workers),
            consensus_window_secs: std::env::var("LAB_CONSENSUS_WINDOW_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(default_consensus_window),
        }
    }
}
