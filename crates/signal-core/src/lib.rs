//! Chain-agnostic signal processing library.
//!
//! `signal-core` is a facade crate that re-exports the three focused sub-crates:
//! - `dsp-filters`: Pure DSP/math filters (H-inf, Kalman, wavelet, Hilbert, etc.)
//! - `market-detectors`: Market-specific detectors (whale, cluster, OFI, etc.)
//! - `signal-generator`: The HierarchicalSignalGenerator orchestrator
//!
//! All downstream crates should continue to `use signal_core::*` unchanged.

// Re-export all sub-crate modules under their original names
pub use dsp_filters::conformal;
pub use dsp_filters::features;
pub use dsp_filters::filters;
pub use dsp_filters::utils;
pub use dsp_filters::Ema;

pub use market_detectors::detectors;

pub use signal_generator::config;
pub use signal_generator::generator;
pub use signal_generator::types;

// Re-export key types at crate root (backwards compatibility)
pub use signal_generator::config::SignalConfig;
pub use signal_generator::generator::SignalGenerator;
pub use signal_generator::types::{
    ActiveCluster, ClusterPhase, ConfidenceBreakdown, HierarchicalSignal, IntervalStats,
    OrderFlowState, Prediction, PredictionDiagnostics, ReversalDetail, WhaleSignal, WhaleState,
};

// Re-export detector config/state types that were previously at crate root
pub use market_detectors::detectors::reversal_monitor::{
    ReversalMonitorConfig, ReversalMonitorState,
};
