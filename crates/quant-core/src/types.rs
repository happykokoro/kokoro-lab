use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationResult {
    pub mean: f64,
    pub std_dev: f64,
    pub confidence_interval: (f64, f64),
    pub percentiles: Vec<(f64, f64)>,
    pub num_paths: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ProbRegime {
    Trending,
    MeanReverting,
    Volatile,
    Stable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketMakerQuote {
    pub bid: f64,
    pub ask: f64,
    pub spread: f64,
    pub reservation_price: f64,
    pub inventory: f64,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GbmResult {
    pub terminal_prices: Vec<f64>,
    pub stats: SimulationResult,
    pub paths: Option<Vec<Vec<f64>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McOptionResult {
    pub price: f64,
    pub std_error: f64,
    pub ci_95: (f64, f64),
    pub bs_price: f64,
    pub num_sims: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FitResult {
    pub df: f64,
    pub loc: f64,
    pub scale: f64,
    pub log_likelihood: f64,
    pub aic: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioResult {
    pub weights: Vec<f64>,
    pub expected_return: f64,
    pub volatility: f64,
    pub sharpe_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioConstraints {
    pub min_weight: f64,
    pub max_weight: f64,
    pub fully_invested: bool,
}
