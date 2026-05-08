use anyhow::{Context, Result};
use prost::Message as ProstMessage;
use redis::AsyncCommands;
use serde::{de::DeserializeOwned, Serialize};
use tracing::{debug, error, info, warn};

type XRevRangeResult = redis::RedisResult<Vec<(String, Vec<(String, String)>)>>;
type XPendingResult = redis::RedisResult<(u64, Option<String>, Option<String>, Vec<(String, u64)>)>;

// ══════════════════════════════════════════════════════════════════
//  Redis Streams — inter-service message broker
//
//  Stream names are standardized so all services use the same
//  channels. Each service reads from its consumer group and
//  publishes to the appropriate stream.
// ══════════════════════════════════════════════════════════════════

/// Well-known Redis stream names
pub struct StreamNames;

impl StreamNames {
    /// Wallet monitor → lab/engine: raw detected swaps
    pub const SWAPS: &'static str = "stream:swaps";
    /// Pricing service → lab/engine: price updates
    pub const PRICE_UPDATES: &'static str = "stream:price-updates";
    /// Pricing service → lab/engine: order flow imbalance updates
    pub const OFI_UPDATES: &'static str = "stream:ofi-updates";
    /// Wallet monitor → lab/engine: coordinated cluster trading signals
    pub const CLUSTER_EVENTS: &'static str = "stream:cluster-events";
    /// Wallet monitor / pricing → lab/engine: new token discoveries
    pub const TOKEN_DISCOVERY: &'static str = "stream:token-discovery";
    /// Lab/engine → execution: approved trading signals
    pub const APPROVED_SIGNALS: &'static str = "stream:approved-signals";
    /// Arb scanner → arb executor: arbitrage opportunities
    pub const ARB_OPPORTUNITIES: &'static str = "stream:arb-opportunities";
    /// Pricing service → lab: pool state snapshots
    pub const POOL_STATE: &'static str = "stream:pool-state";
    /// Equity data adapter → lab: equity bar data
    pub const EQUITY_BARS: &'static str = "stream:equity-bars";
    /// Social sentiment adapter → lab: social media signals
    pub const SOCIAL_SENTIMENT: &'static str = "stream:social-sentiment";
    /// Payment service → platform/consumers: payment lifecycle events
    pub const PAYMENTS: &'static str = "stream:payments";

    /// Arb cluster coordinator → executors: cluster-level opportunities
    pub const CLUSTER_OPPORTUNITIES: &'static str = "stream:cluster-opportunities";
    /// Arb executors → cluster coordinator: execution results
    pub const CLUSTER_RESULTS: &'static str = "stream:cluster-results";
    /// Arb executors → cluster coordinator: heartbeat/health
    pub const CLUSTER_HEARTBEAT: &'static str = "stream:cluster-heartbeat";
}

/// Configuration for a Redis stream consumer
#[derive(Debug, Clone)]
pub struct StreamConfig {
    pub redis_url: String,
    pub consumer_group: String,
    pub consumer_name: String,
}

impl StreamConfig {
    pub fn new(redis_url: &str, group: &str, name: &str) -> Self {
        Self {
            redis_url: redis_url.to_string(),
            consumer_group: group.to_string(),
            consumer_name: name.to_string(),
        }
    }
}

/// Consumer lag information for monitoring unprocessed messages
#[derive(Debug, Clone, serde::Serialize)]
pub struct ConsumerLagInfo {
    pub stream: String,
    pub group: String,
    pub total_pending: u64,
    pub oldest_pending_id: Option<String>,
    pub newest_pending_id: Option<String>,
    pub consumers: Vec<ConsumerPending>,
}

/// Per-consumer pending message count
#[derive(Debug, Clone, serde::Serialize)]
pub struct ConsumerPending {
    pub name: String,
    pub pending: u64,
}

/// Redis Streams client for publishing and consuming messages
pub struct RedisStreamClient {
    client: redis::Client,
    config: StreamConfig,
}

impl RedisStreamClient {
    /// Create a new Redis stream client
    pub fn new(config: StreamConfig) -> Result<Self> {
        let client = redis::Client::open(config.redis_url.as_str())
            .context("Failed to create Redis client")?;
        Ok(Self { client, config })
    }

    /// Get an async connection
    async fn get_conn(&self) -> Result<redis::aio::MultiplexedConnection> {
        self.client
            .get_multiplexed_async_connection()
            .await
            .context("Failed to connect to Redis")
    }

    /// Ensure consumer group exists for a stream.
    /// Creates the stream + group if they don't exist.
    pub async fn ensure_consumer_group(&self, stream: &str) -> Result<()> {
        let mut conn = self.get_conn().await?;

        // XGROUP CREATE <stream> <group> 0 MKSTREAM
        let result: redis::RedisResult<String> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(stream)
            .arg(&self.config.consumer_group)
            .arg("0")
            .arg("MKSTREAM")
            .query_async(&mut conn)
            .await;

        match result {
            Ok(_) => {
                info!(
                    "Created consumer group '{}' for stream '{}'",
                    self.config.consumer_group, stream
                );
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("BUSYGROUP") {
                    debug!(
                        "Consumer group '{}' already exists for '{}'",
                        self.config.consumer_group, stream
                    );
                } else {
                    return Err(e).context("Failed to create consumer group");
                }
            }
        }

        Ok(())
    }

    /// Default MAXLEN for stream trimming (Issue #28: prevent unbounded growth)
    const DEFAULT_MAXLEN: usize = 10_000;

    /// Publish a message to a Redis stream.
    /// The message is serialized to JSON and stored under the "data" field.
    /// Applies approximate MAXLEN trimming to prevent unbounded stream growth (Issue #28).
    pub async fn publish<T: Serialize>(&self, stream: &str, message: &T) -> Result<String> {
        self.publish_with_maxlen(stream, message, Self::DEFAULT_MAXLEN)
            .await
    }

    /// Publish with explicit MAXLEN trimming.
    pub async fn publish_with_maxlen<T: Serialize>(
        &self,
        stream: &str,
        message: &T,
        maxlen: usize,
    ) -> Result<String> {
        let mut conn = self.get_conn().await?;
        let json = serde_json::to_string(message).context("Failed to serialize message")?;

        let id: String = redis::cmd("XADD")
            .arg(stream)
            .arg("MAXLEN")
            .arg("~")
            .arg(maxlen)
            .arg("*")
            .arg("data")
            .arg(&json)
            .query_async(&mut conn)
            .await
            .context("Failed to publish to stream")?;

        debug!("Published to {}: id={}", stream, id);
        Ok(id)
    }

    /// Publish a message with additional metadata fields.
    /// Applies approximate MAXLEN trimming (Issue #28).
    pub async fn publish_with_meta<T: Serialize>(
        &self,
        stream: &str,
        message: &T,
        msg_type: &str,
    ) -> Result<String> {
        let mut conn = self.get_conn().await?;
        let json = serde_json::to_string(message).context("Failed to serialize message")?;

        let id: String = redis::cmd("XADD")
            .arg(stream)
            .arg("MAXLEN")
            .arg("~")
            .arg(Self::DEFAULT_MAXLEN)
            .arg("*")
            .arg("data")
            .arg(&json)
            .arg("type")
            .arg(msg_type)
            .query_async(&mut conn)
            .await
            .context("Failed to publish to stream")?;

        debug!("Published to {} [type={}]: id={}", stream, msg_type, id);
        Ok(id)
    }

    /// Consume messages from a stream using consumer groups.
    /// Returns a batch of deserialized messages with their stream IDs.
    /// Uses XREADGROUP with `>` to read only new messages.
    pub async fn consume<T: DeserializeOwned>(
        &self,
        stream: &str,
        count: usize,
        block_ms: usize,
    ) -> Result<Vec<(String, T)>> {
        let mut conn = self.get_conn().await?;

        // XREADGROUP GROUP <group> <consumer> COUNT <n> BLOCK <ms> STREAMS <stream> >
        let result: redis::RedisResult<redis::streams::StreamReadReply> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(&self.config.consumer_group)
            .arg(&self.config.consumer_name)
            .arg("COUNT")
            .arg(count)
            .arg("BLOCK")
            .arg(block_ms)
            .arg("STREAMS")
            .arg(stream)
            .arg(">")
            .query_async(&mut conn)
            .await;

        match result {
            Ok(reply) => {
                let mut messages = Vec::new();

                for stream_key in &reply.keys {
                    for entry in &stream_key.ids {
                        let id = entry.id.clone();

                        if let Some(redis::Value::BulkString(data_bytes)) = entry.map.get("data") {
                            let data_str = String::from_utf8_lossy(data_bytes);
                            match serde_json::from_str::<T>(&data_str) {
                                Ok(msg) => {
                                    messages.push((id, msg));
                                }
                                Err(e) => {
                                    warn!("Failed to deserialize message from {}: {}", stream, e);
                                }
                            }
                        }
                    }
                }

                Ok(messages)
            }
            Err(e) => {
                // Timeout is not an error
                let msg = e.to_string();
                if msg.contains("nil") || msg.contains("timeout") {
                    Ok(Vec::new())
                } else {
                    Err(e).context("XREADGROUP failed")
                }
            }
        }
    }

    /// Acknowledge processing of a message
    pub async fn ack(&self, stream: &str, id: &str) -> Result<()> {
        let mut conn = self.get_conn().await?;
        let _: u64 = conn
            .xack(stream, &self.config.consumer_group, &[id])
            .await
            .context("Failed to ACK message")?;
        Ok(())
    }

    /// Acknowledge multiple messages at once
    pub async fn ack_batch(&self, stream: &str, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.get_conn().await?;
        let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        let _: u64 = conn
            .xack(stream, &self.config.consumer_group, &id_refs)
            .await
            .context("Failed to batch ACK messages")?;
        Ok(())
    }

    /// Trim a stream to approximately maxlen entries (for bounded storage)
    pub async fn trim(&self, stream: &str, maxlen: usize) -> Result<()> {
        let mut conn = self.get_conn().await?;
        let _: u64 = redis::cmd("XTRIM")
            .arg(stream)
            .arg("MAXLEN")
            .arg("~")
            .arg(maxlen)
            .query_async(&mut conn)
            .await
            .context("Failed to trim stream")?;
        Ok(())
    }

    /// Get the length of a stream
    pub async fn stream_len(&self, stream: &str) -> Result<u64> {
        let mut conn = self.get_conn().await?;
        let len: u64 = conn
            .xlen(stream)
            .await
            .context("Failed to get stream length")?;
        Ok(len)
    }

    /// Health check: verify Redis connectivity
    pub async fn health_check(&self) -> Result<()> {
        let mut conn = self.get_conn().await?;
        let pong: String = redis::cmd("PING")
            .query_async(&mut conn)
            .await
            .context("Redis PING failed")?;

        if pong != "PONG" {
            anyhow::bail!("Unexpected PING response: {}", pong);
        }
        Ok(())
    }

    /// Read the most recent `count` messages from a stream without consuming them.
    /// Uses XREVRANGE to read the latest entries (read-only, no consumer group).
    pub async fn read_recent<T: DeserializeOwned>(
        &self,
        stream: &str,
        count: usize,
    ) -> Result<Vec<T>> {
        let mut conn = self.get_conn().await?;

        let result: XRevRangeResult = redis::cmd("XREVRANGE")
            .arg(stream)
            .arg("+")
            .arg("-")
            .arg("COUNT")
            .arg(count)
            .query_async(&mut conn)
            .await;

        match result {
            Ok(entries) => {
                let mut messages = Vec::new();
                for (_id, fields) in entries {
                    for (key, value) in &fields {
                        if key == "data" {
                            match serde_json::from_str::<T>(value) {
                                Ok(msg) => messages.push(msg),
                                Err(e) => {
                                    warn!("Failed to deserialize message from {}: {}", stream, e);
                                }
                            }
                        }
                    }
                }
                Ok(messages)
            }
            Err(e) => Err(e).context("XREVRANGE failed"),
        }
    }

    /// Read the most recent `count` messages with dual-format support.
    /// Uses XREVRANGE (read-only, no consumer group). Proto entries are decoded
    /// via `proto_convert`; JSON entries fall back to `serde_json`.
    pub async fn read_recent_auto<T: DeserializeOwned>(
        &self,
        stream: &str,
        count: usize,
        proto_convert: fn(&kokoro_proto::common::MarketEvent) -> Option<T>,
    ) -> Result<Vec<T>> {
        let mut conn = self.get_conn().await?;

        // Use redis::Value to preserve binary data for proto entries
        let raw: redis::Value = redis::cmd("XREVRANGE")
            .arg(stream)
            .arg("+")
            .arg("-")
            .arg("COUNT")
            .arg(count)
            .query_async(&mut conn)
            .await
            .context("XREVRANGE failed")?;

        let mut messages = Vec::new();

        // Parse raw Value: Array of entries, each entry is Array [id, Array [field, value, ...]]
        if let redis::Value::Array(entries) = raw {
            for entry in entries {
                if let redis::Value::Array(pair) = entry {
                    if pair.len() < 2 {
                        continue;
                    }
                    // pair[1] is the field array: [key1, val1, key2, val2, ...]
                    if let redis::Value::Array(ref fields) = pair[1] {
                        let mut data_bytes: Option<&[u8]> = None;
                        let mut is_proto = false;

                        let mut i = 0;
                        while i + 1 < fields.len() {
                            let key = match &fields[i] {
                                redis::Value::BulkString(b) => std::str::from_utf8(b).unwrap_or(""),
                                _ => "",
                            };
                            if key == "data" {
                                if let redis::Value::BulkString(ref b) = fields[i + 1] {
                                    data_bytes = Some(b.as_slice());
                                }
                            } else if key == "enc" {
                                if let redis::Value::BulkString(ref b) = fields[i + 1] {
                                    is_proto = b == b"proto";
                                }
                            }
                            i += 2;
                        }

                        if let Some(data) = data_bytes {
                            if is_proto {
                                match kokoro_proto::common::MarketEvent::decode(data) {
                                    Ok(event) => {
                                        if let Some(msg) = proto_convert(&event) {
                                            messages.push(msg);
                                        }
                                    }
                                    Err(e) => {
                                        warn!("Failed to decode proto from {}: {}", stream, e);
                                    }
                                }
                            } else {
                                let data_str = String::from_utf8_lossy(data);
                                match serde_json::from_str::<T>(&data_str) {
                                    Ok(msg) => messages.push(msg),
                                    Err(e) => {
                                        warn!(
                                            "Failed to deserialize message from {}: {}",
                                            stream, e
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(messages)
    }

    /// Publish a message with a trace ID for distributed tracing.
    /// Stores the trace_id as a separate field alongside the data for easy extraction.
    pub async fn publish_with_trace<T: Serialize>(
        &self,
        stream: &str,
        message: &T,
        trace_id: &str,
    ) -> Result<String> {
        let mut conn = self.get_conn().await?;
        let json = serde_json::to_string(message).context("Failed to serialize message")?;

        let id: String = redis::cmd("XADD")
            .arg(stream)
            .arg("MAXLEN")
            .arg("~")
            .arg(Self::DEFAULT_MAXLEN)
            .arg("*")
            .arg("data")
            .arg(&json)
            .arg("trace_id")
            .arg(trace_id)
            .query_async(&mut conn)
            .await
            .context("Failed to publish to stream")?;

        debug!("Published to {} [trace={}]: id={}", stream, trace_id, id);
        Ok(id)
    }

    /// Consume messages from a stream, returning trace IDs alongside data.
    /// Returns `(stream_id, trace_id, message)` tuples.
    pub async fn consume_with_trace<T: DeserializeOwned>(
        &self,
        stream: &str,
        count: usize,
        block_ms: usize,
    ) -> Result<Vec<(String, Option<String>, T)>> {
        let mut conn = self.get_conn().await?;

        let result: redis::RedisResult<redis::streams::StreamReadReply> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(&self.config.consumer_group)
            .arg(&self.config.consumer_name)
            .arg("COUNT")
            .arg(count)
            .arg("BLOCK")
            .arg(block_ms)
            .arg("STREAMS")
            .arg(stream)
            .arg(">")
            .query_async(&mut conn)
            .await;

        match result {
            Ok(reply) => {
                let mut messages = Vec::new();

                for stream_key in &reply.keys {
                    for entry in &stream_key.ids {
                        let id = entry.id.clone();

                        let trace_id = entry.map.get("trace_id").and_then(|v| {
                            if let redis::Value::BulkString(bytes) = v {
                                Some(String::from_utf8_lossy(bytes).to_string())
                            } else {
                                None
                            }
                        });

                        if let Some(redis::Value::BulkString(data_bytes)) = entry.map.get("data") {
                            let data_str = String::from_utf8_lossy(data_bytes);
                            match serde_json::from_str::<T>(&data_str) {
                                Ok(msg) => {
                                    messages.push((id, trace_id, msg));
                                }
                                Err(e) => {
                                    warn!("Failed to deserialize message from {}: {}", stream, e);
                                }
                            }
                        }
                    }
                }

                Ok(messages)
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("nil") || msg.contains("timeout") {
                    Ok(Vec::new())
                } else {
                    Err(e).context("XREADGROUP failed")
                }
            }
        }
    }

    /// Consumer lag information for a stream's consumer group
    pub async fn check_consumer_lag(&self, stream: &str) -> Result<ConsumerLagInfo> {
        let mut conn = self.get_conn().await?;

        // XPENDING <stream> <group> — summary form returns:
        // [pending_count, min_id, max_id, [[consumer, count], ...]]
        let result: XPendingResult = redis::cmd("XPENDING")
            .arg(stream)
            .arg(&self.config.consumer_group)
            .query_async(&mut conn)
            .await;

        match result {
            Ok((pending, min_id, max_id, consumers)) => {
                let per_consumer: Vec<ConsumerPending> = consumers
                    .into_iter()
                    .map(|(name, count)| ConsumerPending {
                        name,
                        pending: count,
                    })
                    .collect();

                Ok(ConsumerLagInfo {
                    stream: stream.to_string(),
                    group: self.config.consumer_group.clone(),
                    total_pending: pending,
                    oldest_pending_id: min_id,
                    newest_pending_id: max_id,
                    consumers: per_consumer,
                })
            }
            Err(e) => {
                let msg = e.to_string();
                // Empty group or no pending messages returns an error on some Redis versions
                if msg.contains("NOGROUP") || msg.contains("no such key") {
                    Ok(ConsumerLagInfo {
                        stream: stream.to_string(),
                        group: self.config.consumer_group.clone(),
                        total_pending: 0,
                        oldest_pending_id: None,
                        newest_pending_id: None,
                        consumers: vec![],
                    })
                } else {
                    Err(e).context("XPENDING failed")
                }
            }
        }
    }

    /// Check consumer lag across all active streams
    pub async fn check_all_consumer_lag(&self) -> Result<Vec<ConsumerLagInfo>> {
        let streams = [
            StreamNames::SWAPS,
            StreamNames::PRICE_UPDATES,
            StreamNames::OFI_UPDATES,
            StreamNames::CLUSTER_EVENTS,
            StreamNames::TOKEN_DISCOVERY,
            StreamNames::APPROVED_SIGNALS,
            StreamNames::ARB_OPPORTUNITIES,
        ];

        let mut results = Vec::with_capacity(streams.len());
        for stream in &streams {
            match self.check_consumer_lag(stream).await {
                Ok(info) => results.push(info),
                Err(e) => warn!("Failed to check lag for {}: {:#}", stream, e),
            }
        }
        Ok(results)
    }

    /// Publish a protobuf-encoded MarketEvent to a Redis stream.
    /// Stores bytes under `"data"` with `"enc" "proto"` marker for dual-format support.
    pub async fn publish_proto(
        &self,
        stream: &str,
        event: &kokoro_proto::common::MarketEvent,
    ) -> Result<String> {
        let mut conn = self.get_conn().await?;
        let bytes = event.encode_to_vec();

        let id: String = redis::cmd("XADD")
            .arg(stream)
            .arg("MAXLEN")
            .arg("~")
            .arg(Self::DEFAULT_MAXLEN)
            .arg("*")
            .arg("data")
            .arg(&bytes[..])
            .arg("enc")
            .arg("proto")
            .query_async(&mut conn)
            .await
            .context("Failed to publish proto to stream")?;

        debug!("Published proto to {}: id={}", stream, id);
        Ok(id)
    }

    /// Consume messages with automatic format detection (proto or JSON).
    ///
    /// Checks the `"enc"` field on each entry:
    /// - `"proto"` → decode `MarketEvent` via prost, convert to `T` using `proto_convert`
    /// - anything else (or missing) → fall back to JSON deserialization
    ///
    /// This enables a gradual migration: old JSON messages still work,
    /// new proto messages are decoded correctly.
    pub async fn consume_auto<T: DeserializeOwned>(
        &self,
        stream: &str,
        count: usize,
        block_ms: usize,
        proto_convert: fn(&kokoro_proto::common::MarketEvent) -> Option<T>,
    ) -> Result<Vec<(String, T)>> {
        let mut conn = self.get_conn().await?;

        let result: redis::RedisResult<redis::streams::StreamReadReply> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(&self.config.consumer_group)
            .arg(&self.config.consumer_name)
            .arg("COUNT")
            .arg(count)
            .arg("BLOCK")
            .arg(block_ms)
            .arg("STREAMS")
            .arg(stream)
            .arg(">")
            .query_async(&mut conn)
            .await;

        match result {
            Ok(reply) => {
                let mut messages = Vec::new();

                for stream_key in &reply.keys {
                    for entry in &stream_key.ids {
                        let id = entry.id.clone();

                        // Check encoding marker
                        let is_proto = entry.map.get("enc").is_some_and(|v| {
                            if let redis::Value::BulkString(b) = v {
                                b == b"proto"
                            } else {
                                false
                            }
                        });

                        if let Some(redis::Value::BulkString(data_bytes)) = entry.map.get("data") {
                            if is_proto {
                                match kokoro_proto::common::MarketEvent::decode(&data_bytes[..]) {
                                    Ok(event) => {
                                        if let Some(msg) = proto_convert(&event) {
                                            messages.push((id, msg));
                                        } else {
                                            warn!("Proto convert returned None for {}", stream);
                                        }
                                    }
                                    Err(e) => {
                                        warn!("Failed to decode proto from {}: {}", stream, e);
                                    }
                                }
                            } else {
                                // JSON fallback
                                let data_str = String::from_utf8_lossy(data_bytes);
                                match serde_json::from_str::<T>(&data_str) {
                                    Ok(msg) => {
                                        messages.push((id, msg));
                                    }
                                    Err(e) => {
                                        warn!("Failed to deserialize JSON from {}: {}", stream, e);
                                    }
                                }
                            }
                        }
                    }
                }

                Ok(messages)
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("nil") || msg.contains("timeout") {
                    Ok(Vec::new())
                } else {
                    Err(e).context("XREADGROUP failed")
                }
            }
        }
    }

    /// Initialize all active streams and consumer groups (simplified: 13 → 7)
    pub async fn init_all_streams(&self) -> Result<()> {
        let streams = [
            StreamNames::SWAPS,
            StreamNames::PRICE_UPDATES,
            StreamNames::OFI_UPDATES,
            StreamNames::CLUSTER_EVENTS,
            StreamNames::TOKEN_DISCOVERY,
            StreamNames::APPROVED_SIGNALS,
            StreamNames::ARB_OPPORTUNITIES,
        ];

        for stream in &streams {
            if let Err(e) = self.ensure_consumer_group(stream).await {
                error!("Failed to init stream {}: {:#}", stream, e);
            }
        }

        info!(
            "Initialized {} Redis streams with group '{}'",
            streams.len(),
            self.config.consumer_group
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_names() {
        assert_eq!(StreamNames::SWAPS, "stream:swaps");
        assert_eq!(StreamNames::APPROVED_SIGNALS, "stream:approved-signals");
        assert_eq!(StreamNames::PRICE_UPDATES, "stream:price-updates");
    }

    #[test]
    fn test_stream_config_new() {
        let config = StreamConfig::new("redis://localhost:6379", "my-group", "consumer-1");
        assert_eq!(config.redis_url, "redis://localhost:6379");
        assert_eq!(config.consumer_group, "my-group");
        assert_eq!(config.consumer_name, "consumer-1");
    }
}
