use serde::{Deserialize, Serialize};

/// Single OFI measurement at a point in time
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OFISnapshot {
    pub token_mint: String,
    pub timestamp: i64,
    pub best_bid: f64,
    pub best_bid_size: f64,
    pub best_ask: f64,
    pub best_ask_size: f64,
    pub delta_bid_volume: f64,
    pub delta_ask_volume: f64,
    pub ofi: f64,
}

/// Rolling OFI summary for a token
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OFISummary {
    pub token_mint: String,
    pub timestamp: i64,
    /// 1-minute rolling OFI
    pub ofi_1m: f64,
    /// 5-minute rolling OFI
    pub ofi_5m: f64,
    /// 15-minute rolling OFI
    pub ofi_15m: f64,
    /// OFI / average_volume (scale-independent)
    pub normalized_ofi: f64,
    /// Trend of OFI magnitude
    pub ofi_trend: OFITrend,
    /// Classified order pressure
    pub pressure: OrderPressure,
}

/// Trend in OFI magnitude over time
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OFITrend {
    /// OFI magnitude increasing
    Accelerating,
    /// OFI magnitude stable
    Steady,
    /// OFI magnitude decreasing
    Decelerating,
}

/// Classified net order-flow pressure
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderPressure {
    /// normalized_ofi > 2.0
    StrongBuy,
    /// normalized_ofi > 0.5
    MildBuy,
    /// -0.5 <= normalized_ofi <= 0.5
    Neutral,
    /// normalized_ofi < -0.5
    MildSell,
    /// normalized_ofi < -2.0
    StrongSell,
}
