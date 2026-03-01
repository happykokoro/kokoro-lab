use crate::consumers::{
    parse_cluster_input, parse_ofi_input, parse_pool_state_input, parse_price_input,
    parse_swap_input, run_pipeline,
};
use crate::state::{EquityPoint, PricePoint};
use crate::AppState;
use anyhow::{Context, Result};
use std::io::BufRead;
use std::sync::Arc;
use tracing::{debug, info, warn};

use super::types::ReplayEvent;

/// Stream replay events through the pipeline with real-time pacing.
///
/// Unlike `run_replay`, this function sleeps between events based on their
/// timestamp deltas divided by `speed`, so the dashboard updates progressively.
pub async fn run_replay_live(state: Arc<AppState>, path: &str, speed: f64) -> Result<()> {
    let file =
        std::fs::File::open(path).with_context(|| format!("opening replay file: {}", path))?;
    let reader = std::io::BufReader::new(file);

    let lines: Vec<String> = reader
        .lines()
        .collect::<std::io::Result<Vec<_>>>()
        .context("reading replay file")?;

    let mut event_count = 0u64;
    let mut price_event_count = 0u64;
    let mut prev_ts: Option<i64> = None;
    let speed = speed.max(0.1); // floor to avoid division issues
                                // OHLCV candle aggregation: 60-second buckets
    let mut candle_start: Option<i64> = None;
    let mut candle_open = 0.0f64;
    let mut candle_high = 0.0f64;
    let mut candle_low = 0.0f64;
    let mut candle_close = 0.0f64;
    let mut candle_volume = 0.0f64;

    info!(
        "Starting live replay from {} (speed={:.1}x, {} lines)",
        path,
        speed,
        lines.len()
    );

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let event: ReplayEvent = match serde_json::from_str(trimmed) {
            Ok(e) => e,
            Err(err) => {
                warn!("skipping malformed line: {}", err);
                continue;
            }
        };

        // Sleep based on timestamp delta
        if let Some(prev) = prev_ts {
            let delta_secs = (event.timestamp - prev) as f64 / speed;
            if delta_secs > 0.0 {
                // Cap individual sleep to 5s to avoid long pauses on gaps
                let sleep_secs = delta_secs.min(5.0);
                tokio::time::sleep(tokio::time::Duration::from_secs_f64(sleep_secs)).await;
            }
        }
        prev_ts = Some(event.timestamp);

        // Update blackboard for price events + collect chart data
        if event.event_type == "price" {
            if let (Some(price), Some(token)) = (
                event.payload.get("price").and_then(|p| p.as_f64()),
                event.payload.get("token_mint").and_then(|t| t.as_str()),
            ) {
                state.blackboard.set(&format!("price:{}", token), price);

                let volume = event
                    .payload
                    .get("volume")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);

                // Aggregate into 60-second OHLCV candles
                let bucket = event.timestamp - (event.timestamp % 60);
                match candle_start {
                    Some(start) if start == bucket => {
                        candle_high = candle_high.max(price);
                        candle_low = candle_low.min(price);
                        candle_close = price;
                        candle_volume += volume;
                    }
                    Some(start) => {
                        // Flush previous candle
                        let point = PricePoint {
                            timestamp: start,
                            open: candle_open,
                            high: candle_high,
                            low: candle_low,
                            close: candle_close,
                            volume: candle_volume,
                        };
                        state.price_history().lock().await.push(point);

                        // Start new candle
                        candle_start = Some(bucket);
                        candle_open = price;
                        candle_high = price;
                        candle_low = price;
                        candle_close = price;
                        candle_volume = volume;
                    }
                    None => {
                        candle_start = Some(bucket);
                        candle_open = price;
                        candle_high = price;
                        candle_low = price;
                        candle_close = price;
                        candle_volume = volume;
                    }
                }

                // Snapshot equity every 10th price event
                price_event_count += 1;
                if price_event_count.is_multiple_of(10) {
                    let cumulative_pnl: f64 =
                        state.positions.iter().map(|e| e.value().pnl_sol).sum();
                    state.equity_history().lock().await.push(EquityPoint {
                        timestamp: event.timestamp,
                        equity: cumulative_pnl,
                    });
                }
            }
        }

        // Route through parsers
        let factor_input = match event.event_type.as_str() {
            "swap" => parse_swap_input(&state, event.payload),
            "price" => parse_price_input(&state, event.payload),
            "ofi" => parse_ofi_input(&state, event.payload),
            "cluster" => parse_cluster_input(&state, event.payload),
            "pool_state" => parse_pool_state_input(&state, event.payload),
            other => {
                debug!("unknown event_type '{}', skipping", other);
                None
            }
        };

        if let Some(ref input) = factor_input {
            run_pipeline(&state, input.clone()).await;
        }

        event_count += 1;
        if event_count.is_multiple_of(100) {
            info!("Live replay: {} events processed", event_count);
        }
    }

    // Flush last candle
    if let Some(start) = candle_start {
        let point = PricePoint {
            timestamp: start,
            open: candle_open,
            high: candle_high,
            low: candle_low,
            close: candle_close,
            volume: candle_volume,
        };
        state.price_history().lock().await.push(point);
    }

    info!("Live replay complete: {} events processed", event_count);
    Ok(())
}
