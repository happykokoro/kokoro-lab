use dsp_filters::filters::hinf_filter::{HInfUpdateResult, HInfinityFilter};
use dsp_filters::Ema;
use market_detectors::detectors::model_stress::{ModelStressDetector, ModelStressState};
use market_detectors::detectors::reversal_monitor::{ReversalMonitor, ReversalMonitorState};
use market_detectors::detectors::spectral_event::{SpectralEventDetector, SpectralEventState};

/// H-infinity filter bank (fast/medium/slow).
pub(crate) struct FilterBank {
    pub fast: HInfinityFilter,
    pub medium: HInfinityFilter,
    pub slow: HInfinityFilter,
    pub last_fast_result: Option<HInfUpdateResult>,
    pub last_medium_result: Option<HInfUpdateResult>,
    pub last_slow_result: Option<HInfUpdateResult>,
}

/// Velocity tracking state.
pub(crate) struct VelocityState {
    pub ema_fast: Ema,
    pub ema_medium: Ema,
    pub ema_slow: Ema,
    pub prev_sign: bool,
    pub sign_age: usize,
    pub prev_velocity: f64,
}

/// Precision filter activation state.
pub(crate) struct PrecisionState {
    pub active: bool,
    pub ticks_remaining: usize,
    pub trigger: String,
}

/// Convergence gate detector state.
pub(crate) struct ConvergenceState {
    pub model_stress_detector: Option<ModelStressDetector>,
    pub spectral_event_detector: Option<SpectralEventDetector>,
    pub last_model_stress: ModelStressState,
    pub last_spectral_event: SpectralEventState,
    pub last_convergence_block: bool,
    pub reversal_monitor: ReversalMonitor,
    pub last_reversal_state: ReversalMonitorState,
    /// Countdown for filter parameter restoration after reversal detection.
    pub reversal_recovery_ticks: usize,
}
