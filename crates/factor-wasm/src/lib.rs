//! WASM factor runtime for Kokoro Alpha Lab.
//!
//! Loads user-uploaded WASM modules compiled with the factor-sdk crate and
//! wraps them as native `AlphaFactor` trait objects for the pipeline.

mod runtime;
mod store;

pub use runtime::WasmFactor;
pub use store::WasmFactorStore;
