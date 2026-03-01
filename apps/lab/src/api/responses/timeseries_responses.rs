use serde::{Deserialize, Serialize};
use typeshare::typeshare;

// ── GARCH ──

#[derive(Deserialize)]
pub(crate) struct GarchRequest {
    pub returns: Vec<f64>,
    pub alpha: Option<f64>,
    pub beta: Option<f64>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct GarchResponse {
    pub omega: f64,
    pub alpha: f64,
    pub beta: f64,
    pub current_volatility: f64,
    pub forecast: Vec<f64>,
}

// ── Hurst ──

#[derive(Deserialize)]
pub(crate) struct HurstRequest {
    pub series: Vec<f64>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct HurstResponse {
    pub hurst: f64,
    pub interpretation: &'static str,
}

// ── EWMA ──

#[derive(Deserialize)]
pub(crate) struct EwmaRequest {
    pub returns: Vec<f64>,
    pub lambda: Option<f64>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct EwmaResponse {
    pub volatility: f64,
    pub lambda: f64,
}

// ── Jump Detection ──

#[derive(Deserialize)]
pub(crate) struct JumpDetectionRequest {
    pub returns: Vec<f64>,
    pub threshold: Option<f64>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct JumpEntry {
    #[typeshare(serialized_as = "number")]
    pub index: usize,
    pub return_value: f64,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct JumpDetectionResponse {
    pub jumps: Vec<JumpEntry>,
}

// ── Autocorrelation ──

#[derive(Deserialize)]
pub(crate) struct AutocorrelationRequest {
    pub series: Vec<f64>,
    pub max_lag: Option<usize>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct LagEntry {
    #[typeshare(serialized_as = "number")]
    pub lag: usize,
    pub acf: f64,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct AutocorrelationResponse {
    pub lags: Vec<LagEntry>,
}

// ── ADF ──

#[derive(Deserialize)]
pub(crate) struct AdfRequest {
    pub series: Vec<f64>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct AdfResponse {
    pub statistic: f64,
    pub is_stationary: bool,
}

// ── K-Means ──

#[derive(Deserialize)]
pub(crate) struct KmeansRequest {
    pub data: Vec<Vec<f64>>,
    pub k: usize,
    pub max_iter: Option<usize>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct KmeansResponse {
    pub centroids: Vec<Vec<f64>>,
    pub labels: Vec<usize>,
    pub inertia: f64,
    #[typeshare(serialized_as = "number")]
    pub iterations: usize,
}

// ── Feature Extraction ──

#[derive(Deserialize)]
pub(crate) struct FeatureExtractionRequest {
    pub prices: Vec<f64>,
    pub window: Option<usize>,
    pub roc_lookback: Option<usize>,
    pub entropy_bins: Option<usize>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FeatureSummary {
    pub mean_entropy: f64,
    pub mean_z_score: f64,
    pub trend_strength: f64,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FeatureExtractionResponse {
    pub features: Vec<signal_core::features::FeatureVector>,
    pub summary: FeatureSummary,
}
