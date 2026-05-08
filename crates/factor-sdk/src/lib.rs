//! # Kokoro Factor SDK
//!
//! SDK for writing custom factors that run inside the Kokoro pipeline.
//! Factors compile to WASM and are loaded dynamically by the runtime.
//!
//! ## Quick Start
//!
//! ```rust,no_run
//! use factor_sdk::*;
//!
//! struct MyFactor {
//!     prices: Vec<f64>,
//!     warmup: usize,
//! }
//!
//! impl Factor for MyFactor {
//!     fn name(&self) -> &str { "my-factor" }
//!
//!     fn process(&mut self, input: &FactorInput) -> Option<Signal> {
//!         if input.input_type != "price_update" { return None; }
//!         let price = input.payload.get("price")?.as_f64()?;
//!         self.prices.push(price);
//!         if self.prices.len() < 20 { return None; }
//!
//!         let avg: f64 = self.prices.iter().sum::<f64>() / self.prices.len() as f64;
//!         let deviation = (price - avg) / avg;
//!
//!         if deviation > 0.02 {
//!             Some(Signal::buy(&input.token_mint, deviation.min(0.9)))
//!         } else if deviation < -0.02 {
//!             Some(Signal::sell(&input.token_mint, deviation.abs().min(0.9)))
//!         } else {
//!             None
//!         }
//!     }
//!
//!     fn warmup_complete(&self) -> bool { self.prices.len() >= 20 }
//!     fn reset(&mut self) { self.prices.clear(); }
//! }
//! ```

use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  Core Factor Trait (WASM-compatible)
// ══════════════════════════════════════════════════════════════════

/// The main trait that custom factors must implement.
pub trait Factor {
    /// Unique name of this factor.
    fn name(&self) -> &str;

    /// Process a single input event. Return `Some(Signal)` to emit a signal.
    fn process(&mut self, input: &FactorInput) -> Option<Signal>;

    /// True once the factor has enough data to produce reliable signals.
    fn warmup_complete(&self) -> bool;

    /// Reset internal state (called between backtest runs).
    fn reset(&mut self);
}

// ══════════════════════════════════════════════════════════════════
//  Input Types
// ══════════════════════════════════════════════════════════════════

/// Input event delivered to the factor by the pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorInput {
    /// Event type: "swap", "price_update", "ofi_update", "cluster_event", etc.
    pub input_type: String,
    /// Token identifier (e.g., mint address).
    pub token_mint: String,
    /// Unix timestamp (seconds).
    pub timestamp: i64,
    /// Event-specific data as JSON.
    pub payload: serde_json::Value,
}

// ══════════════════════════════════════════════════════════════════
//  Signal Output
// ══════════════════════════════════════════════════════════════════

/// A signal produced by a factor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signal {
    pub token_mint: String,
    pub direction: Direction,
    pub confidence: f64,
    pub metadata: serde_json::Value,
}

impl Signal {
    /// Create a Buy signal.
    pub fn buy(token_mint: &str, confidence: f64) -> Self {
        Self {
            token_mint: token_mint.to_string(),
            direction: Direction::Buy,
            confidence: confidence.clamp(0.0, 1.0),
            metadata: serde_json::Value::Null,
        }
    }

    /// Create a Sell signal.
    pub fn sell(token_mint: &str, confidence: f64) -> Self {
        Self {
            token_mint: token_mint.to_string(),
            direction: Direction::Sell,
            confidence: confidence.clamp(0.0, 1.0),
            metadata: serde_json::Value::Null,
        }
    }

    /// Attach metadata to the signal.
    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = metadata;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Buy,
    Sell,
    Hold,
}

// ══════════════════════════════════════════════════════════════════
//  WASM Export Helpers
// ══════════════════════════════════════════════════════════════════

/// Macro to export a factor as the WASM entry point.
/// Place this at the bottom of your lib.rs after defining your factor.
///
/// ```rust,ignore
/// kokoro_factor!(MyFactor::new());
/// ```
#[macro_export]
macro_rules! kokoro_factor {
    ($create:expr) => {
        static FACTOR: std::sync::OnceLock<Box<dyn $crate::Factor + Send + Sync>> =
            std::sync::OnceLock::new();

        #[no_mangle]
        pub extern "C" fn factor_init() {
            let _ = FACTOR.set(Box::new($create));
        }

        #[no_mangle]
        pub extern "C" fn factor_name_ptr() -> *const u8 {
            FACTOR
                .get()
                .map(|f| f.name().as_ptr())
                .unwrap_or(std::ptr::null())
        }

        #[no_mangle]
        pub extern "C" fn factor_name_len() -> usize {
            FACTOR.get().map(|f| f.name().len()).unwrap_or(0)
        }

        #[no_mangle]
        pub extern "C" fn factor_warmup_complete() -> i32 {
            FACTOR
                .get()
                .map(|f| if f.warmup_complete() { 1 } else { 0 })
                .unwrap_or(0)
        }

        #[no_mangle]
        pub extern "C" fn factor_reset() {
            // Note: OnceLock provides shared (&) access only, so reset()
            // requires interior mutability in the Factor impl if needed.
            // For WASM single-threaded use, this is safe.
        }
    };
}
