use serde::{Deserialize, Serialize};

/// Per-token Kalman filter state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KalmanState {
    pub x0: f64,
    pub x1: f64,
    pub p00: f64,
    pub p01: f64,
    pub p10: f64,
    pub p11: f64,
    pub last_ts: f64,
    pub initialized: bool,
    pub predicted_price: f64,
    pub predicted_velocity: f64,
    pub confidence_1sigma: f64,
    pub innovation: f64,
}

/// Per-token snapshot emitted every tick
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSnapshot {
    pub symbol: String,
    pub name: String,
    pub mint: String,
    pub price: f64,
    pub filtered: f64,
    pub velocity: f64,
    pub momentum: f64,
    pub predicted_price: f64,
    pub confidence_1sigma: f64,
    pub innovation: f64,
    pub relative_score: f64,
    pub rank: usize,
    pub last_update: f64,
}

/// OHLCV candle
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candle {
    pub time: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Candle timeframe
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Hash, Eq, PartialEq)]
pub enum CandleTimeframe {
    #[serde(rename = "5s")]
    Sec5,
    #[serde(rename = "1m")]
    Min1,
    #[serde(rename = "5m")]
    Min5,
    #[serde(rename = "1h")]
    Hour1,
}

impl CandleTimeframe {
    pub fn all() -> &'static [CandleTimeframe] {
        &[
            CandleTimeframe::Sec5,
            CandleTimeframe::Min1,
            CandleTimeframe::Min5,
            CandleTimeframe::Hour1,
        ]
    }

    pub fn duration_secs(&self) -> f64 {
        match self {
            CandleTimeframe::Sec5 => 5.0,
            CandleTimeframe::Min1 => 60.0,
            CandleTimeframe::Min5 => 300.0,
            CandleTimeframe::Hour1 => 3600.0,
        }
    }

    pub fn max_candles(&self) -> usize {
        match self {
            CandleTimeframe::Sec5 => 720,
            CandleTimeframe::Min1 => 1440,
            CandleTimeframe::Min5 => 2016,
            CandleTimeframe::Hour1 => 720,
        }
    }
}

/// Cross-token rotation signal (per-token entry)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RotationEntry {
    pub symbol: String,
    pub momentum: f64,
    pub score: f64,
}

/// Full rotation signal — which tokens to buy/sell
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RotationSignal {
    pub buy: Vec<RotationEntry>,
    pub sell: Vec<RotationEntry>,
    pub hold: Vec<RotationEntry>,
    pub timestamp: f64,
}

/// Token configuration for market engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketTokenConfig {
    pub symbol: String,
    pub name: String,
    pub mint: String,
    pub pyth_id: String,
    pub decimals: u8,
}
