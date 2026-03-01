use serde::Serialize;
use typeshare::typeshare;

use crate::state::ConvergenceEvent;

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FilterStateResponse {
    pub layers: Vec<FilterLayerState>,
    pub precision_active: bool,
    #[typeshare(serialized_as = "number")]
    pub precision_ticks_remaining: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision_trigger: Option<String>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct FilterLayerState {
    pub name: String,
    pub state: [f64; 2],
    pub p_matrix: [f64; 4],
    pub innovation: f64,
    pub innovation_variance: f64,
    pub gain: [f64; 2],
    pub r_effective: f64,
    pub reference_price: f64,
    pub gated: bool,
    pub inflated: bool,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ConfidenceBreakdownResponse {
    pub total_confidence: f64,
    pub filter_confidence: f64,
    pub components: Vec<ConfidenceComponent>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ConfidenceComponent {
    pub name: String,
    pub value: f64,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct PredictionInternalsResponse {
    pub horizons: Vec<HorizonPrediction>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct HorizonPrediction {
    #[typeshare(serialized_as = "number")]
    pub horizon_secs: u64,
    pub branch: String,
    pub predicted_price: f64,
    pub drift: f64,
    pub reversion_factor: f64,
    pub damping: f64,
    pub filter_uncertainty: f64,
    pub conformal_low: f64,
    pub conformal_high: f64,
    pub hurst_exponent: f64,
    pub prediction_source: String,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ConvergenceHistoryResponse {
    pub events: Vec<ConvergenceEvent>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}
