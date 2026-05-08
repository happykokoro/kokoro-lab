// TODO(CIL): Redis I/O adapter lives in crates/ but should be in services/.
// The DataSourceAdapter trait is CIL-clean; this implementation should move out.
use async_trait::async_trait;
use std::sync::Arc;

use crate::adapter::DataSourceAdapter;
use crate::bus::EventBus;
use crate::types::*;

/// Legacy compatibility wrapper that reads from existing Redis stream names
/// and normalizes into MarketEvents.
pub struct RedisStreamAdapter {
    redis_url: String,
    stream_name: String,
    event_type: String,
    group: String,
}

impl RedisStreamAdapter {
    /// Create a new adapter for a legacy Redis stream.
    ///
    /// Stream name mapping:
    /// - "stream:swaps" -> event_type "swap"
    /// - "stream:price-updates" -> event_type "price_update"
    /// - "stream:ofi-updates" -> event_type "ofi_update"
    /// - "stream:cluster-events" -> event_type "cluster_event"
    /// - "stream:token-discovery" -> event_type "token_discovery"
    /// - "stream:pool-state" -> event_type "pool_state"
    pub fn new(redis_url: &str, stream_name: &str, group: &str) -> Self {
        let event_type = match stream_name {
            "stream:swaps" => "swap",
            "stream:price-updates" => "price_update",
            "stream:ofi-updates" => "ofi_update",
            "stream:cluster-events" => "cluster_event",
            "stream:token-discovery" => "token_discovery",
            "stream:pool-state" => "pool_state",
            _ => "unknown",
        }
        .to_string();

        Self {
            redis_url: redis_url.to_string(),
            stream_name: stream_name.to_string(),
            event_type,
            group: group.to_string(),
        }
    }

    fn adapter_name(&self) -> String {
        format!("redis:{}", self.stream_name)
    }
}

#[async_trait]
impl DataSourceAdapter for RedisStreamAdapter {
    fn name(&self) -> &str {
        // Return a leaked &str from the computed name.
        // This is acceptable because adapters are long-lived singletons.
        // A better approach would be to store the name in the struct.
        &self.stream_name
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::CryptoDex
    }

    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent> {
        let payload: serde_json::Value = serde_json::from_slice(raw).ok()?;

        let asset = payload
            .get("token_mint")
            .or_else(|| payload.get("asset"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let timestamp_ms = payload
            .get("timestamp")
            .and_then(|v| v.as_i64())
            .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());

        Some(MarketEvent {
            source: self.adapter_name(),
            asset,
            timestamp_ms,
            asset_class: "crypto_dex".to_string(),
            event_type: self.event_type.clone(),
            payload,
        })
    }

    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        let client = redis::Client::open(self.redis_url.as_str())
            .map_err(|e| AdapterError::Connection(e.to_string()))?;
        let mut con = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|e| AdapterError::Connection(e.to_string()))?;

        let consumer_name = format!("adapter-{}", uuid::Uuid::new_v4());

        // Ensure consumer group exists (ignore error if already exists)
        let _: Result<(), _> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(&self.stream_name)
            .arg(&self.group)
            .arg("0")
            .arg("MKSTREAM")
            .query_async(&mut con)
            .await;

        loop {
            let result: Result<redis::streams::StreamReadReply, _> = redis::cmd("XREADGROUP")
                .arg("GROUP")
                .arg(&self.group)
                .arg(&consumer_name)
                .arg("COUNT")
                .arg(10)
                .arg("BLOCK")
                .arg(5000)
                .arg("STREAMS")
                .arg(&self.stream_name)
                .arg(">")
                .query_async(&mut con)
                .await;

            match result {
                Ok(reply) => {
                    for key in &reply.keys {
                        for id in &key.ids {
                            // Check encoding marker
                            let is_proto = id.map.get("enc").is_some_and(|v| {
                                if let redis::Value::BulkString(b) = v {
                                    b == b"proto"
                                } else {
                                    false
                                }
                            });

                            if is_proto {
                                // Proto path: decode MarketEvent envelope, use its fields directly
                                if let Some(redis::Value::BulkString(bytes)) = id.map.get("data") {
                                    match prost::Message::decode(&bytes[..])
                                        as Result<kokoro_proto::common::MarketEvent, _>
                                    {
                                        Ok(proto_event) => {
                                            // Serialize the payload variant to JSON for normalize()
                                            let payload_json = if let Some(ref payload) =
                                                proto_event.payload
                                            {
                                                serde_json::to_value(payload).unwrap_or_default()
                                            } else {
                                                serde_json::Value::Object(Default::default())
                                            };
                                            let event = MarketEvent {
                                                source: proto_event.source.clone(),
                                                asset: proto_event.asset.clone(),
                                                timestamp_ms: proto_event.timestamp_ms,
                                                asset_class: proto_event.asset_class.clone(),
                                                event_type: self.event_type.clone(),
                                                payload: payload_json,
                                            };
                                            if let Err(e) = bus.publish(&event).await {
                                                tracing::warn!(
                                                    "{} publish error: {}",
                                                    self.stream_name,
                                                    e
                                                );
                                            }
                                        }
                                        Err(e) => {
                                            tracing::warn!(
                                                "{} proto decode error: {}",
                                                self.stream_name,
                                                e
                                            );
                                        }
                                    }
                                }
                            } else if let Some(data) = id.get::<String>("data") {
                                // JSON fallback (existing behavior)
                                if let Some(event) = self.normalize(data.as_bytes()) {
                                    if let Err(e) = bus.publish(&event).await {
                                        tracing::warn!("{} publish error: {}", self.stream_name, e);
                                    }
                                }
                            }
                            // ACK the message
                            let _: Result<(), _> = redis::cmd("XACK")
                                .arg(&self.stream_name)
                                .arg(&self.group)
                                .arg(&id.id)
                                .query_async(&mut con)
                                .await;
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("{} adapter read error: {}", self.stream_name, e);
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
        }
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        // Redis adapter doesn't support batch parsing from raw bytes
        if let Some(event) = self.normalize(data) {
            vec![event]
        } else {
            Vec::new()
        }
    }
}
