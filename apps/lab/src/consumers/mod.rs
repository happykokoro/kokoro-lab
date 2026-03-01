pub(crate) mod adapter_bridge;
pub(crate) mod adapter_registry;
mod equity;
mod execution_dispatch;
mod parsers;
mod pipeline;
#[cfg(feature = "polymarket")]
mod polymarket;
mod prediction_recording;
mod price_update;
mod signal_storage;
mod social;
mod validation;

pub(crate) use adapter_registry::build_redis_adapters;
pub(crate) use parsers::{
    parse_cluster_input, parse_discovery_input, parse_ofi_input, parse_pool_state_input,
    parse_price_input, parse_swap_input,
};
#[cfg(feature = "polymarket")]
pub(crate) use polymarket::parse_polymarket_input;
pub(crate) use equity::parse_equity_input;
pub(crate) use social::parse_social_input;
pub(crate) use pipeline::run_pipeline;

use crate::AppState;
use anyhow::Result;
use factor_core::FactorInput;
use prost::Message as ProstMessage;
use shared::proto_convert::market_event_to_json_value;
use shared::redis_streams::StreamNames;
use std::sync::Arc;
use tracing::{debug, info, warn};

type StreamParser = fn(&AppState, serde_json::Value) -> Option<FactorInput>;

/// Start all Redis stream consumers.
pub async fn start_consumers(redis_url: &str, state: Arc<AppState>) -> Result<()> {
    let client = redis::Client::open(redis_url)?;
    let mut con = client.get_multiplexed_async_connection().await?;

    info!("Connected to Redis at {}", redis_url);

    let mut streams: Vec<&str> = vec![
        StreamNames::SWAPS,
        StreamNames::PRICE_UPDATES,
        StreamNames::OFI_UPDATES,
        StreamNames::CLUSTER_EVENTS,
        StreamNames::TOKEN_DISCOVERY,
        StreamNames::POOL_STATE,
        StreamNames::EQUITY_BARS,
        StreamNames::SOCIAL_SENTIMENT,
    ];
    #[cfg(feature = "polymarket")]
    streams.push(StreamNames::POLYMARKET);

    let group = "lab-consumer-group";
    for stream in &streams {
        let result: Result<(), _> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(stream)
            .arg(group)
            .arg("0")
            .arg("MKSTREAM")
            .query_async(&mut con)
            .await;
        if result.is_ok() {
            info!("Created consumer group for {}", stream);
        }
    }

    let consumer_name = format!("lab-{}", uuid::Uuid::new_v4());

    // Spawn consumer loops for each stream type
    let mut streams_and_handlers: Vec<(&str, StreamParser)> = vec![
        (StreamNames::SWAPS, parse_swap_input),
        (StreamNames::PRICE_UPDATES, parse_price_input),
        (StreamNames::OFI_UPDATES, parse_ofi_input),
        (StreamNames::CLUSTER_EVENTS, parse_cluster_input),
        (StreamNames::TOKEN_DISCOVERY, parse_discovery_input),
        (StreamNames::POOL_STATE, parse_pool_state_input),
        (StreamNames::EQUITY_BARS, parse_equity_input),
        (StreamNames::SOCIAL_SENTIMENT, parse_social_input),
    ];
    #[cfg(feature = "polymarket")]
    streams_and_handlers.push((StreamNames::POLYMARKET, parse_polymarket_input));

    for (stream, parser) in streams_and_handlers {
        let s = state.clone();
        let c = client.get_multiplexed_async_connection().await?;
        let cn = consumer_name.clone();
        let grp = group.to_string();
        let stream_name = stream.to_string();
        tokio::spawn(async move {
            consumer_loop(c, &grp, &cn, &stream_name, s, parser).await;
        });
    }

    // Spawn prediction validation background task
    {
        let s = state.clone();
        tokio::spawn(async move {
            validation::prediction_validation_loop(s).await;
        });
    }

    info!("All consumers started");
    Ok(())
}

/// Generic consumer loop for any Redis stream.
async fn consumer_loop(
    mut con: redis::aio::MultiplexedConnection,
    group: &str,
    consumer: &str,
    stream: &str,
    state: Arc<AppState>,
    parser: fn(&AppState, serde_json::Value) -> Option<FactorInput>,
) {
    loop {
        let result: Result<redis::streams::StreamReadReply, _> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(group)
            .arg(consumer)
            .arg("COUNT")
            .arg(10)
            .arg("BLOCK")
            .arg(5000)
            .arg("STREAMS")
            .arg(stream)
            .arg(">")
            .query_async(&mut con)
            .await;

        match result {
            Ok(reply) => {
                for stream_key in &reply.keys {
                    for entry in &stream_key.ids {
                        // Check encoding marker: "proto" or JSON (default)
                        let is_proto = entry.map.get("enc").map_or(false, |v| {
                            if let redis::Value::BulkString(b) = v {
                                b == b"proto"
                            } else {
                                false
                            }
                        });

                        let processed = if let Some(redis::Value::BulkString(bytes)) =
                            entry.map.get("data")
                        {
                            if is_proto {
                                // Protobuf path: decode MarketEvent → convert to JSON Value → same parser
                                match kokoro_proto::common::MarketEvent::decode(&bytes[..]) {
                                    Ok(event) => {
                                        if let Some(value) = market_event_to_json_value(&event) {
                                            if let Some(factor_input) = parser(&state, value.clone()) {
                                                let bb_key = format!(
                                                    "last_event:{}:{}",
                                                    stream, factor_input.token_mint
                                                );
                                                state.blackboard.set(&bb_key, value);
                                                run_pipeline(&state, factor_input).await;
                                            } else {
                                                debug!(
                                                    stream = %stream,
                                                    entry_id = %entry.id,
                                                    "Proto decoded but no factor_input produced — ACKing"
                                                );
                                            }
                                            true
                                        } else {
                                            warn!("{} proto payload type not handled for entry {} — ACKing to prevent PEL growth", stream, entry.id);
                                            true
                                        }
                                    }
                                    Err(e) => {
                                        warn!("{} failed to decode proto for entry {}: {} — ACKing to prevent PEL poison pill", stream, entry.id, e);
                                        true
                                    }
                                }
                            } else if let Ok(json_str) = std::str::from_utf8(bytes) {
                                // JSON fallback path (existing behavior)
                                if let Ok(value) =
                                    serde_json::from_str::<serde_json::Value>(json_str)
                                {
                                    if let Some(factor_input) = parser(&state, value.clone()) {
                                        let bb_key = format!(
                                            "last_event:{}:{}",
                                            stream, factor_input.token_mint
                                        );
                                        state.blackboard.set(&bb_key, value);
                                        run_pipeline(&state, factor_input).await;
                                    } else {
                                        warn!(
                                            stream = %stream,
                                            entry_id = %entry.id,
                                            "JSON parsed but no factor_input produced (schema mismatch) — ACKing to prevent infinite retry"
                                        );
                                    }
                                    true
                                } else {
                                    warn!("{} failed to parse JSON for entry {}", stream, entry.id);
                                    false
                                }
                            } else {
                                warn!("{} invalid UTF-8 in entry {}", stream, entry.id);
                                false
                            }
                        } else {
                            warn!("{} missing 'data' field in entry {}", stream, entry.id);
                            false
                        };

                        // Only ACK if the message was successfully parsed
                        if processed {
                            let _: Result<(), _> = redis::cmd("XACK")
                                .arg(stream)
                                .arg(group)
                                .arg(&entry.id)
                                .query_async(&mut con)
                                .await;
                        }
                    }
                }
            }
            Err(e) => {
                warn!("{} consumer error: {}", stream, e);
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}
