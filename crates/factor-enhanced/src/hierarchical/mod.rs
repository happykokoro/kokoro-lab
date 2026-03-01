// Everything re-exported from signal-core
pub use signal_core::config;
pub use signal_core::detectors::cluster_detector;
pub use signal_core::detectors::model_stress;
pub use signal_core::detectors::order_flow;
pub use signal_core::detectors::spectral_event;
pub use signal_core::detectors::swap_tracker;
pub use signal_core::detectors::volume_tracker;
pub use signal_core::detectors::whale_detector;
pub use signal_core::generator;
pub use signal_core::types;

// Re-export key types
pub use signal_core::config::HierarchicalConfig;
pub use signal_core::detectors::cluster_detector::ClusterDetector;
pub use signal_core::detectors::model_stress::{ModelStressDetector, ModelStressState};
pub use signal_core::detectors::order_flow::OrderFlowIndicator;
pub use signal_core::detectors::spectral_event::{SpectralEventDetector, SpectralEventState};
pub use signal_core::detectors::swap_tracker::{SwapMetrics, SwapPressureTracker};
pub use signal_core::detectors::volume_tracker::{OhlcvTick, VolumeState, VolumeTracker};
pub use signal_core::detectors::whale_detector::WhaleDetector;
pub use signal_core::generator::HierarchicalSignalGenerator;
pub use signal_core::types::{
    ActiveCluster, ClusterPhase, ConfidenceBreakdown, HierarchicalSignal, IntervalStats,
    OrderFlowState, PredictionDiagnostics, ReversalDetail, WhaleSignal, WhaleState,
};
