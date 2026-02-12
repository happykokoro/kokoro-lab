use async_trait::async_trait;
use std::sync::Arc;

use crate::bus::EventBus;
use crate::types::*;

#[async_trait]
pub trait DataSourceAdapter: Send + Sync {
    /// Unique name of this adapter
    fn name(&self) -> &str;

    /// Asset class this adapter provides
    fn asset_class(&self) -> AssetClass;

    /// Normalize a raw byte payload into a MarketEvent
    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent>;

    /// Start streaming from the external source, publishing to the event bus
    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError>;

    /// Parse a batch of data (for file uploads)
    fn parse_batch(&self, data: &[u8], format: DataFormat) -> Vec<MarketEvent>;
}
