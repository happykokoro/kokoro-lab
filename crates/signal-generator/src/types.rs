use dsp_filters::filters::precision_filter::PrecisionOutput;
use dsp_filters::filters::trend_filter::TrendOutput;
use dsp_filters::filters::wavelet::MarketRegime;
use market_detectors::detectors::model_stress::ModelStressState;
use market_detectors::detectors::reversal_monitor::ReversalMonitorState;
use market_detectors::detectors::spectral_event::SpectralEventState;
use serde::{Deserialize, Serialize};

// Re-export detector output types for backwards compatibility
pub use market_detectors::types::{
    ActiveCluster, ClusterPhase, OrderFlowState, WhaleSignal, WhaleState,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HierarchicalSignal {
    pub price: f64,
    pub filtered_price: f64,
    pub direction: f64,
    pub trend_velocity: f64,
    pub conditioned_velocity: f64,
    pub confidence: f64,
    /// Pure filter-quality confidence (no regime/swap/reversal penalties).
    /// Use for short-term prediction weighting.
    pub filter_confidence: f64,
    pub regime: MarketRegime,
    pub regime_change: bool,
    pub reversal_flag: bool,
    pub should_trade: bool,
    pub trend_output: TrendOutput,
    pub precision_output: PrecisionOutput,
    pub confidence_breakdown: Option<ConfidenceBreakdown>,
    pub prediction_diagnostics: Vec<PredictionDiagnostics>,
    /// Model stress detector state (CUSUM + Bayesian on innovations).
    pub model_stress_state: Option<ModelStressState>,
    /// Spectral event detector state (Hilbert dual-baseline anomaly).
    pub spectral_event_state: Option<SpectralEventState>,
    /// Fused reversal probability [0, 1] from reversal monitor.
    pub reversal_probability: f64,
    /// Reversal monitor component breakdown.
    pub reversal_state: Option<ReversalMonitorState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfidenceBreakdown {
    pub innovation_quality: f64,
    pub velocity_freshness: f64,
    pub filter_agreement: f64,
    pub uncertainty_conf: f64,
    pub regime_clarity: f64,
    pub regime_penalty: f64,
    pub reversal_penalty: f64,
    pub swap_pressure_mult: f64,
    pub volume_conf_mult: f64,
    pub filter_confidence: f64,
    pub full_confidence: f64,
    pub empirical_accuracy_30s: f64,
    pub empirical_accuracy_60s: f64,
    pub empirical_accuracy_300s: f64,
    pub empirical_accuracy_3600s: f64,
    pub innovation_consistency: f64,
    pub momentum_quality: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredictionDiagnostics {
    pub horizon_secs: u64,
    pub branch: String,
    pub vel_per_sec: f64,
    pub rv: f64,
    pub rv_per_sec: f64,
    pub hurst_exponent: f64,
    pub time_scale: f64,
    pub effective_h: f64,
    pub drift: f64,
    pub reversion_factor: f64,
    pub damping: f64,
    pub model_low: f64,
    pub model_high: f64,
    pub conformal_low: f64,
    pub conformal_high: f64,
    pub final_low: f64,
    pub final_high: f64,
    pub predicted_price: f64,
    /// Price predicted by filter state propagation (predict_ahead).
    pub filter_predicted_price: f64,
    /// Uncertainty from filter P-matrix propagation.
    pub filter_uncertainty: f64,
    /// Velocity at horizon from filter state propagation.
    pub filter_velocity_at_horizon: f64,
    /// Which filter produced this prediction.
    pub prediction_source: String,
    /// Flow momentum at prediction time.
    pub flow_momentum_ema: f64,
    /// Net whale pressure at prediction time.
    pub net_whale_pressure: f64,
    /// Number of active clusters at prediction time.
    pub active_cluster_count: usize,
}

/// Full state snapshot for one H-inf filter at a single tick.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterTickState {
    /// Post-update state [x0, x1] in normalized (ratio) space.
    pub state: [f64; 2],
    /// Post-update P matrix [p00, p01, p10, p11].
    pub p_matrix: [f64; 4],
    /// Predicted state [x0_pred, x1_pred] BEFORE seeing this measurement.
    pub predicted_state: [f64; 2],
    /// Normalized measurement z/ref_price.
    pub measurement: f64,
    /// Innovation = measurement - predicted_state[0].
    pub innovation: f64,
    pub innovation_variance: f64,
    /// Kalman gain [k0, k1].
    pub gain: [f64; 2],
    /// Effective R used for this tick.
    pub r_effective: f64,
    /// Reference price for de-normalization.
    pub reference_price: f64,
    pub gated: bool,
    pub inflated: bool,
}

/// Per-tick diagnostics for filter 1-step prediction tracking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterStateDiagnostics {
    pub fast: FilterTickState,
    pub medium: FilterTickState,
    pub slow: FilterTickState,
    pub precision_active: bool,
    pub precision_ticks_remaining: usize,
    pub precision_trigger: String,
}

/// Generic prediction output, parallel to factor_core::HorizonPrediction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prediction {
    pub horizon_secs: u64,
    pub predicted_price: f64,
    pub prediction_bounds: (f64, f64),
}

/// Per-reversal detail: price and swing magnitude at a velocity sign flip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReversalDetail {
    /// Price swing from previous reversal (or window start) as fraction of price
    pub strength_pct: f64,
    /// Price at the reversal tick
    pub price_at_reversal: f64,
}

/// Statistics for a lookback window (one per prediction horizon).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntervalStats {
    /// Number of velocity sign flips in the window
    pub reversal_count: usize,
    /// Average |swing| across reversals as fraction of price
    pub avg_reversal_strength_pct: f64,
    /// Largest |swing| across reversals as fraction of price
    pub max_reversal_strength_pct: f64,
    /// Individual reversal details
    pub reversals: Vec<ReversalDetail>,
    /// Minimum price observed in the window
    pub min_price: f64,
    /// Maximum price observed in the window
    pub max_price: f64,
    /// (max - min) / current_price as percentage
    pub range_pct: f64,
}
