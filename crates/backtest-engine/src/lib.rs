//! Backtesting engine for Kokoro Alpha Lab.
//!
//! Provides:
//! - `BacktestRunner`: single-pass backtest over price data
//! - `ParameterOptimizer`: grid/random search across config spaces
//! - `WalkForwardAnalyzer`: rolling train/test window analysis
//! - `MonteCarloSimulator`: randomized path simulation for confidence intervals

mod monte_carlo;
mod optimizer;
mod runner;
mod types;
mod walk_forward;

pub use monte_carlo::{MonteCarloConfig, MonteCarloResult, MonteCarloSimulator};
pub use optimizer::{OptimizationResult, ParameterOptimizer, ParameterRange, SearchStrategy};
pub use runner::{BacktestConfig, BacktestRunner, BacktestSignal, SignalGenerator};
pub use types::*;
pub use walk_forward::{WalkForwardAnalyzer, WalkForwardConfig, WalkForwardResult, WindowResult};
