use serde::{Deserialize, Serialize};

/// Asset class for multi-asset support
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    CryptoDex,
    CryptoCex,
    PredictionMarket,
    Options,
    Equity,
    Forex,
    Custom,
}

/// Data format for batch parsing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFormat {
    Jsonl,
    Csv,
    Protobuf,
}

/// Filter for event subscription
#[derive(Debug, Clone, Default)]
pub struct EventFilter {
    pub asset_class: Option<AssetClass>,
    pub asset: Option<String>,
    pub source: Option<String>,
}

/// Internal routing MarketEvent used by the EventBus.
/// Carries a JSON payload for backward compatibility with adapters.
/// For wire encoding, use `kokoro_proto::common::MarketEvent` (protobuf).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketEvent {
    pub source: String,
    pub asset: String,
    pub timestamp_ms: i64,
    pub asset_class: String,
    pub event_type: String,
    pub payload: serde_json::Value,
}

/// Re-export the proto-generated MarketEvent for wire encoding.
pub type ProtoMarketEvent = kokoro_proto::common::MarketEvent;

/// Errors for data source adapters
#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("redis error: {0}")]
    Redis(String),
}

/// Errors for the event bus
#[derive(Debug, thiserror::Error)]
pub enum BusError {
    #[error("publish failed: {0}")]
    Publish(String),
    #[error("subscribe failed: {0}")]
    Subscribe(String),
}
