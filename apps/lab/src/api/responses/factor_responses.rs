use serde::Serialize;
use typeshare::typeshare;

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FactorsResponse {
    pub factors: Vec<FactorSummary>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FactorSummary {
    pub name: String,
    pub enabled: bool,
    #[typeshare(serialized_as = "string")]
    pub role: factor_core::FactorRole,
    pub weight: f64,
    pub win_rate: f64,
    pub total_pnl: f64,
    pub consecutive_losses: u32,
    #[typeshare(serialized_as = "number")]
    pub total_signals: u64,
    pub avg_confidence: f64,
}

#[derive(Serialize)]
pub(crate) struct ScorecardResponse {
    pub scorecard: attribution::FactorScorecard,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FactorAccuracyResponse {
    pub factor: String,
    #[typeshare(serialized_as = "number")]
    pub predictions_made: u64,
    pub directional_accuracy: f64,
    pub mae: f64,
    pub rmse: f64,
    pub calibration: f64,
    #[typeshare(serialized_as = "number")]
    pub predictions_correct_direction: u64,
    #[typeshare(serialized_as = "number")]
    pub predictions_within_bounds: u64,
}

// ── Predictions ──

#[derive(Serialize)]
pub(crate) struct PredictionsResponse {
    pub predictions: Vec<prediction::PredictionRecord>,
    pub count: usize,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct PredictionResultsResponse {
    pub results: Vec<PredictionResult>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct PredictionResult {
    pub factor: String,
    #[typeshare(serialized_as = "number")]
    pub predictions_made: u64,
    pub directional_accuracy: f64,
    pub mae: f64,
    pub rmse: f64,
    pub calibration: f64,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExpertWeightsResponse {
    pub experts: Vec<ExpertEntry>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExpertEntry {
    pub expert: String,
    pub weight: f64,
}
