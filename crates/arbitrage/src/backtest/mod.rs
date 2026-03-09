mod config;
mod dataset;
mod engine;
mod metrics;
mod report;
mod simulator;

pub use config::{BacktestConfig, CostsConfig, DataConfig, SimulationConfig, StrategyConfig};
pub use dataset::{load_dataset, PriceSnapshot, TimestepData};
pub use engine::{BacktestEngine, SimulatedTrade};
pub use metrics::{BacktestMetrics, DexPairMetrics, TokenMetrics};
pub use report::print_report;
pub use simulator::{ExecutionSimulator, ProfitResult};
