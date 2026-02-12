// TODO(CIL): RedisEventBus uses redis::Client directly. The EventBus trait is CIL-clean;
// move the Redis implementation to services/ layer.
use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use crate::types::*;

#[async_trait]
pub trait EventBus: Send + Sync {
    async fn publish(&self, event: &MarketEvent) -> Result<(), BusError>;
    async fn subscribe(
        &self,
        filter: EventFilter,
    ) -> Result<Pin<Box<dyn Stream<Item = MarketEvent> + Send>>, BusError>;
}

/// Redis Streams-based event bus
pub struct RedisEventBus {
    client: redis::Client,
    stream_key: String,
}

impl RedisEventBus {
    pub fn new(redis_url: &str, stream_key: &str) -> Result<Self, AdapterError> {
        let client =
            redis::Client::open(redis_url).map_err(|e| AdapterError::Connection(e.to_string()))?;
        Ok(Self {
            client,
            stream_key: stream_key.to_string(),
        })
    }
}

#[async_trait]
impl EventBus for RedisEventBus {
    async fn publish(&self, event: &MarketEvent) -> Result<(), BusError> {
        let payload = serde_json::to_string(event).map_err(|e| BusError::Publish(e.to_string()))?;

        let mut con = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|e| BusError::Publish(e.to_string()))?;

        redis::cmd("XADD")
            .arg(&self.stream_key)
            .arg("*")
            .arg("data")
            .arg(&payload)
            .query_async::<()>(&mut con)
            .await
            .map_err(|e| BusError::Publish(e.to_string()))?;

        Ok(())
    }

    async fn subscribe(
        &self,
        _filter: EventFilter,
    ) -> Result<Pin<Box<dyn Stream<Item = MarketEvent> + Send>>, BusError> {
        // TODO: Implement XREAD with consumer group for filtered subscription.
        // For now, return an empty stream as a placeholder.
        let stream = futures::stream::empty();
        Ok(Box::pin(stream))
    }
}
