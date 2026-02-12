use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedPrice {
    pub price: f64,
    pub vwap: f64,
    pub min_price: f64,
    pub max_price: f64,
    pub spread_bps: u32,
    pub sources: Vec<String>,
    pub confidence: f64,
    pub num_sources: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceUpdate {
    pub token_mint: String,
    pub price: f64,
    pub timestamp: i64,
    pub source: String,
    /// Phase 5: depth-score (0–1), if depth data was available
    #[serde(default)]
    pub depth_score: Option<f64>,
    /// Phase 5: bid/ask ratio (>1 = buying pressure)
    #[serde(default)]
    pub bid_ask_ratio: Option<f64>,
    /// Phase 5: slippage at 1 SOL trade (basis points)
    #[serde(default)]
    pub slippage_1sol_bps: Option<u32>,
}

/// Which side of the book a liquidity level sits on.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum OrderSide {
    Bid, // Buy orders — support
    Ask, // Sell orders — resistance
}

/// A single price level in the order book.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiquidityLevel {
    pub price: f64,
    pub size_sol: f64,
    pub side: OrderSide,
}

/// Slippage estimate for a given trade size.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlippageEstimate {
    pub trade_size_sol: f64,
    pub expected_price: f64,
    pub slippage_bps: u32,
    pub price_impact_pct: f64,
}

/// Complete depth profile for a token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepthProfile {
    pub token_mint: String,
    pub mid_price: f64,
    pub bid_depth_sol: f64,
    pub ask_depth_sol: f64,
    pub bid_ask_ratio: f64,
    pub slippage_estimates: Vec<SlippageEstimate>,
    pub depth_score: f64,
    pub timestamp: i64,
}

/// Aggregated price extended with optional depth data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedPriceWithDepth {
    pub base: AggregatedPrice,
    pub depth: Option<DepthProfile>,
}
