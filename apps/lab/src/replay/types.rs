use prediction::SignalTier;
use serde::{Deserialize, Serialize};

pub(crate) const PREDICTION_EXPIRY_SECS: i64 = 3600;

/// A validated prediction outcome, used for segment and signal quality analysis.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct PredictionOutcome {
    pub(crate) created_at: i64,
    pub(crate) horizon_label: String,
    pub(crate) direction_correct: bool,
    pub(crate) price_at_prediction: f64,
    pub(crate) predicted_price: f64,
    pub(crate) actual_price: f64,
    pub(crate) signed_pnl_bps: f64,
    pub(crate) pnl_after_costs_bps: f64,
    pub(crate) signal_tier: SignalTier,
}

/// A profitable segment identified by rolling window analysis.
#[derive(Debug, Clone, Serialize)]
pub struct ProfitableSegment {
    pub(crate) start_ts: i64,
    pub(crate) end_ts: i64,
    pub(crate) horizon: String,
    pub(crate) num_predictions: usize,
    pub(crate) direction_accuracy: f64,
    pub(crate) avg_price: f64,
    pub(crate) price_range_pct: f64,
}

// ------------------------------------------------------------------
//  Replay event (JSONL format)
// ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayEvent {
    pub event_type: String,
    pub timestamp: i64,
    pub payload: serde_json::Value,
}

// ------------------------------------------------------------------
//  Replay options
// ------------------------------------------------------------------

pub struct ReplayOpts {
    pub output_json: bool,
    pub detail_log: Option<String>,
    pub diagnostics_file: Option<String>,
    pub output_tier: crate::output_tier::OutputTier,
}
