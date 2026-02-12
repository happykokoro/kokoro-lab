// shared — Redis Streams messaging + re-exports from shared-types
// Services that need Redis use this crate directly.
// Crates that only need types should depend on shared-types instead.

// Re-export everything from shared-types for backward compatibility
pub use shared_types::config;
pub use shared_types::prometheus;
pub use shared_types::types;

pub use shared_types::config::*;
pub use shared_types::types::*;

// Heavy modules (Redis I/O)
pub mod redis_streams;

// Proto ↔ domain type conversions for Redis Streams migration
pub mod proto_convert;

// SOPS decryption helper
pub mod sops;

pub use redis_streams::{
    ConsumerLagInfo, ConsumerPending, RedisStreamClient, StreamConfig, StreamNames,
};
