//! Pure DSP/math filters and streaming feature extraction.
//!
//! Contains H-infinity filters, Kalman filters, wavelet analysis, Hilbert
//! transforms, Mellin transforms, Fourier analysis, particle filters,
//! and streaming feature extractors (RollingStats, EWMA, entropy).
//!
//! This is the lowest-level crate in the signal-core family. It has no
//! dependency on market-specific concepts.

pub mod conformal;
pub mod features;
pub mod filters;
pub mod utils;

// Re-export key types at crate root
pub use utils::Ema;
