pub mod adapter;
pub mod adapters;
pub mod bus;
pub mod types;

#[cfg(test)]
mod tests;

// Re-exports for convenience
pub use adapter::DataSourceAdapter;
pub use bus::{EventBus, RedisEventBus};
pub use types::*;
