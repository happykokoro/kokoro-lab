use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderFlowState {
    /// Net buy-sell volume (cumulative OFI).
    pub cumulative_ofi: f64,
    /// Rate of OFI change per tick.
    pub flow_momentum: f64,
    /// EMA-smoothed flow momentum.
    pub flow_momentum_ema: f64,
    /// buy_vol / total_vol in window.
    pub buy_volume_ratio: f64,
    /// Number of swap events in window.
    pub event_count: usize,
    /// Events per minute.
    pub intensity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhaleSignal {
    pub timestamp: f64,
    pub is_buy: bool,
    pub volume: f64,
    /// How many sigma above median trade size.
    pub sigma_above_median: f64,
    /// Normalized strength 0-1.
    pub strength: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhaleState {
    /// Non-expired whale signals.
    pub active_signals: Vec<WhaleSignal>,
    /// Sum of signed whale volumes (decayed).
    pub net_whale_pressure: f64,
    /// Whale count in recent window.
    pub whale_count_recent: usize,
    /// Largest recent whale signal.
    pub largest_recent: Option<WhaleSignal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClusterPhase {
    /// Many buys at price floor (price stable or slowly rising).
    Accumulation,
    /// Many sells at price ceiling (price stable or slowly falling).
    Distribution,
    /// Directional burst (price moving with trades).
    Momentum,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveCluster {
    pub start_ts: f64,
    pub end_ts: f64,
    /// true=buy cluster, false=sell cluster.
    pub direction: bool,
    pub trade_count: usize,
    pub total_volume: f64,
    pub avg_trade_size: f64,
    /// Trades per second during cluster.
    pub intensity: f64,
    /// Normalized 0-1.
    pub strength: f64,
    pub phase: ClusterPhase,
}
