use async_trait::async_trait;
use data_source::adapter::DataSourceAdapter;
use data_source::types::{AdapterError, AssetClass, DataFormat, MarketEvent};
use std::sync::Arc;

/// Stub forex data adapter. Placeholder for future forex feed integration.
pub struct ForexAdapter;

impl ForexAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ForexAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl DataSourceAdapter for ForexAdapter {
    fn name(&self) -> &str {
        "forex"
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::Forex
    }

    fn normalize(&self, _raw: &[u8]) -> Option<MarketEvent> {
        None
    }

    async fn run(&self, _bus: Arc<dyn data_source::bus::EventBus>) -> Result<(), AdapterError> {
        tracing::info!("Forex adapter placeholder — not yet connected");
        // Sleep forever to keep the adapter "running"
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    }

    fn parse_batch(&self, _data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stub_adapter() {
        let adapter = ForexAdapter::new();
        assert_eq!(adapter.name(), "forex");
        assert_eq!(adapter.asset_class(), AssetClass::Forex);
        assert!(adapter.normalize(b"anything").is_none());
        assert!(adapter.parse_batch(b"data", DataFormat::Jsonl).is_empty());
    }
}
