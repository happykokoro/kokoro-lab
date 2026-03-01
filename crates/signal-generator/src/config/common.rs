use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeGateConfig {
    #[serde(default = "TradeGateConfig::default_min_relative_velocity")]
    pub min_relative_velocity: f64,
    #[serde(default = "TradeGateConfig::default_near_zero_velocity")]
    pub near_zero_velocity: f64,
    /// Minimum confidence required to trade (default 0.15).
    #[serde(default = "TradeGateConfig::default_min_confidence")]
    pub min_confidence: f64,
    /// Minimum flow momentum magnitude to consider flow active (default 0.01).
    #[serde(default = "TradeGateConfig::default_flow_momentum_threshold")]
    pub flow_momentum_threshold: f64,
    /// Minimum momentum confidence for velocity threshold relaxation (default 0.5).
    #[serde(default = "TradeGateConfig::default_momentum_confidence_threshold")]
    pub momentum_confidence_threshold: f64,
    /// Velocity threshold multiplier when momentum boosts (default 0.8).
    #[serde(default = "TradeGateConfig::default_momentum_boost_multiplier")]
    pub momentum_boost_multiplier: f64,
    /// Velocity threshold multiplier when microstructure is active (default 0.9).
    #[serde(default = "TradeGateConfig::default_micro_active_multiplier")]
    pub micro_active_multiplier: f64,
}

impl TradeGateConfig {
    fn default_min_relative_velocity() -> f64 {
        0.0001
    }
    fn default_near_zero_velocity() -> f64 {
        1e-8
    }
    fn default_min_confidence() -> f64 {
        0.15
    }
    fn default_flow_momentum_threshold() -> f64 {
        0.01
    }
    fn default_momentum_confidence_threshold() -> f64 {
        0.5
    }
    fn default_momentum_boost_multiplier() -> f64 {
        0.8
    }
    fn default_micro_active_multiplier() -> f64 {
        0.9
    }
}

impl Default for TradeGateConfig {
    fn default() -> Self {
        Self {
            min_relative_velocity: 0.0001,
            near_zero_velocity: 1e-8,
            min_confidence: 0.15,
            flow_momentum_threshold: 0.01,
            momentum_confidence_threshold: 0.5,
            momentum_boost_multiplier: 0.8,
            micro_active_multiplier: 0.9,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmaConfig {
    #[serde(default = "EmaConfig::default_medium_window")]
    pub medium_window: usize,
    #[serde(default = "EmaConfig::default_slow_window")]
    pub slow_window: usize,
}

impl EmaConfig {
    fn default_medium_window() -> usize {
        10
    }
    fn default_slow_window() -> usize {
        30
    }
}

impl Default for EmaConfig {
    fn default() -> Self {
        Self {
            medium_window: 10,
            slow_window: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalConfig {
    #[serde(default = "InternalConfig::default_max_history")]
    pub max_history: usize,
    #[serde(default = "InternalConfig::default_stats_update_interval")]
    pub stats_update_interval: usize,
    #[serde(default = "InternalConfig::default_min_dt")]
    pub min_dt: f64,
    #[serde(default = "InternalConfig::default_tick_ema_alpha")]
    pub tick_ema_alpha: f64,
    #[serde(default = "InternalConfig::default_zigzag_min_swing")]
    pub zigzag_min_swing: f64,
}

impl InternalConfig {
    fn default_max_history() -> usize {
        512
    }
    fn default_stats_update_interval() -> usize {
        20
    }
    fn default_min_dt() -> f64 {
        0.1
    }
    fn default_tick_ema_alpha() -> f64 {
        0.1
    }
    fn default_zigzag_min_swing() -> f64 {
        0.0005
    }
}

impl Default for InternalConfig {
    fn default() -> Self {
        Self {
            max_history: 512,
            stats_update_interval: 20,
            min_dt: 0.1,
            tick_ema_alpha: 0.1,
            zigzag_min_swing: 0.0005,
        }
    }
}
