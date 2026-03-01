//! Market-specific detectors for signal processing.
//!
//! Contains whale detection, cluster detection, order flow indicators,
//! swap pressure tracking, volume tracking, spectral event detection,
//! model stress detection, and reversal monitoring.
//!
//! Depends on `dsp-filters` for Hilbert transforms and EMA utilities.

pub mod config;
pub mod detectors;
pub mod types;

// Re-export detector output types that downstream crates need
pub use detectors::reversal_monitor::{ReversalMonitorConfig, ReversalMonitorState};
