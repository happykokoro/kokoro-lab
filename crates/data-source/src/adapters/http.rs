use async_trait::async_trait;
use std::sync::Arc;

use crate::adapter::DataSourceAdapter;
use crate::bus::EventBus;
use crate::types::*;

/// HTTP polling adapter stub for future REST API data sources.
/// Will poll an HTTP endpoint at a configurable interval and normalize responses.
pub struct HttpPollingAdapter {
    name: String,
    url: String,
    asset_class: AssetClass,
}

impl HttpPollingAdapter {
    pub fn new(name: &str, url: &str, asset_class: AssetClass) -> Self {
        Self {
            name: name.to_string(),
            url: url.to_string(),
            asset_class,
        }
    }
}

#[async_trait]
impl DataSourceAdapter for HttpPollingAdapter {
    fn name(&self) -> &str {
        &self.name
    }

    fn asset_class(&self) -> AssetClass {
        self.asset_class
    }

    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent> {
        // TODO: Implement response normalization based on configured schema
        serde_json::from_slice(raw).ok()
    }

    async fn run(&self, _bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        // TODO: Implement HTTP polling loop with configurable interval
        // Will use reqwest to GET self.url, normalize response, publish to bus
        tracing::warn!(
            "HttpPollingAdapter::run() not yet implemented for {} ({})",
            self.name,
            self.url
        );
        Ok(())
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        // Attempt to parse as a JSON array of events
        if let Ok(events) = serde_json::from_slice::<Vec<MarketEvent>>(data) {
            return events;
        }
        // Fall back to single event
        if let Some(event) = self.normalize(data) {
            return vec![event];
        }
        Vec::new()
    }
}
