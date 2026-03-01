//! Hierarchical signal generator orchestrator.
//!
//! Combines DSP filters (`dsp-filters`) and market detectors (`market-detectors`)
//! into a unified `HierarchicalSignalGenerator` that produces trade signals
//! with confidence scoring, regime detection, and prediction generation.

pub mod config;
pub mod generator;
pub mod types;

// Re-export key types at crate root
pub use config::SignalConfig;
pub use generator::SignalGenerator;
pub use types::{
    ActiveCluster, ClusterPhase, ConfidenceBreakdown, HierarchicalSignal, IntervalStats,
    OrderFlowState, Prediction, PredictionDiagnostics, ReversalDetail, WhaleSignal, WhaleState,
};
