use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderFlowConfig {
    #[serde(default = "OrderFlowConfig::default_max_events")]
    pub max_events: usize,
    #[serde(default = "OrderFlowConfig::default_momentum_window")]
    pub momentum_window: usize,
    #[serde(default = "OrderFlowConfig::default_momentum_ema_alpha")]
    pub momentum_ema_alpha: f64,
    #[serde(default = "OrderFlowConfig::default_min_events_active")]
    pub min_events_active: usize,
}

impl OrderFlowConfig {
    fn default_max_events() -> usize {
        200
    }
    fn default_momentum_window() -> usize {
        20
    }
    fn default_momentum_ema_alpha() -> f64 {
        0.2
    }
    fn default_min_events_active() -> usize {
        5
    }
}

impl Default for OrderFlowConfig {
    fn default() -> Self {
        Self {
            max_events: 200,
            momentum_window: 20,
            momentum_ema_alpha: 0.2,
            min_events_active: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhaleConfig {
    #[serde(default = "WhaleConfig::default_size_threshold_sigma")]
    pub size_threshold_sigma: f64,
    #[serde(default = "WhaleConfig::default_min_volume", alias = "min_volume_sol")]
    pub min_volume: f64,
    #[serde(default = "WhaleConfig::default_decay_secs")]
    pub decay_secs: f64,
    #[serde(default = "WhaleConfig::default_max_signals")]
    pub max_signals: usize,
    #[serde(default = "WhaleConfig::default_rolling_window")]
    pub rolling_window: usize,
}

impl WhaleConfig {
    fn default_size_threshold_sigma() -> f64 {
        3.0
    }
    fn default_min_volume() -> f64 {
        10.0
    }
    fn default_decay_secs() -> f64 {
        300.0
    }
    fn default_max_signals() -> usize {
        50
    }
    fn default_rolling_window() -> usize {
        500
    }
}

impl Default for WhaleConfig {
    fn default() -> Self {
        Self {
            size_threshold_sigma: 3.0,
            min_volume: 10.0,
            decay_secs: 300.0,
            max_signals: 50,
            rolling_window: 500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterConfig {
    #[serde(default = "ClusterConfig::default_min_trades")]
    pub min_trades: usize,
    #[serde(default = "ClusterConfig::default_time_window_secs")]
    pub time_window_secs: f64,
    #[serde(default = "ClusterConfig::default_gap_secs")]
    pub gap_secs: f64,
    #[serde(default = "ClusterConfig::default_min_direction_ratio")]
    pub min_direction_ratio: f64,
    #[serde(default = "ClusterConfig::default_price_change_threshold")]
    pub price_change_threshold: f64,
    #[serde(default = "ClusterConfig::default_max_active_clusters")]
    pub max_active_clusters: usize,
}

impl ClusterConfig {
    fn default_min_trades() -> usize {
        5
    }
    fn default_time_window_secs() -> f64 {
        30.0
    }
    fn default_gap_secs() -> f64 {
        60.0
    }
    fn default_min_direction_ratio() -> f64 {
        0.7
    }
    fn default_price_change_threshold() -> f64 {
        0.001
    }
    fn default_max_active_clusters() -> usize {
        10
    }
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            min_trades: 5,
            time_window_secs: 30.0,
            gap_secs: 60.0,
            min_direction_ratio: 0.7,
            price_change_threshold: 0.001,
            max_active_clusters: 10,
        }
    }
}
