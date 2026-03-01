mod diagnostics;
mod live;
mod output;
mod scenario_generator;
mod types;
mod validation;

pub use live::run_replay_live;
pub use output::collect_results;
pub use scenario_generator::{generate_scenario, generate_scenario_to};
pub use types::{ReplayEvent, ReplayOpts};

use crate::consumers::{
    parse_cluster_input, parse_ofi_input, parse_pool_state_input, parse_price_input,
    parse_swap_input, run_pipeline,
};
use crate::AppState;
use anyhow::{Context, Result};
use diagnostics::DiagnosticsCollector;
use output::{print_results, write_detail_log};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::Arc;
use tracing::{debug, info, warn};
use types::{PredictionOutcome, PREDICTION_EXPIRY_SECS};
use validation::{find_profitable_segments, validate_due_predictions};

pub async fn run_replay(state: Arc<AppState>, path: &str, opts: &ReplayOpts) -> Result<()> {
    let file =
        std::fs::File::open(path).with_context(|| format!("opening replay file: {}", path))?;
    let reader = std::io::BufReader::new(file);

    let mut event_count = 0u64;
    let mut parse_errors = 0u64;
    let mut line_number = 0u64;
    let mut max_ts: i64 = 0;
    let mut price_history: HashMap<String, Vec<(i64, f64)>> = HashMap::new();
    let mut detail_events: Vec<serde_json::Value> = Vec::new();
    let collect_details = opts.detail_log.is_some();
    let collect_diagnostics = opts.diagnostics_file.is_some();
    let mut diagnostics_collector = DiagnosticsCollector::new();
    let mut diag_writer: Option<std::io::BufWriter<std::fs::File>> =
        if let Some(ref diag_path) = opts.diagnostics_file {
            let file = std::fs::File::create(diag_path)
                .with_context(|| format!("creating diagnostics file: {}", diag_path))?;
            Some(std::io::BufWriter::new(file))
        } else {
            None
        };
    let mut tick_num = 0u64;
    let mut prediction_outcomes: Vec<PredictionOutcome> = Vec::new();

    info!("Starting replay from {}", path);

    // Enable per-tick detail events from factors if we need detail log or diagnostics
    if collect_details || collect_diagnostics {
        let mut pipeline = state.pipeline.lock().await;
        pipeline.enable_details();
    }

    for line in reader.lines() {
        line_number += 1;
        let line = line.context("reading JSONL line")?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let event: ReplayEvent = match serde_json::from_str(trimmed) {
            Ok(e) => e,
            Err(err) => {
                parse_errors += 1;
                warn!("skipping malformed line {}: {}", line_number, err);
                continue;
            }
        };

        max_ts = max_ts.max(event.timestamp);

        // Update blackboard price and price history if this is a price event
        let is_price_event = event.event_type == "price";
        let current_price = if is_price_event {
            event.payload.get("price").and_then(|p| p.as_f64())
        } else {
            None
        };
        if let Some(price) = current_price {
            if let Some(token) = event.payload.get("token_mint").and_then(|t| t.as_str()) {
                state.blackboard.set(&format!("price:{}", token), price);
                price_history
                    .entry(token.to_string())
                    .or_default()
                    .push((event.timestamp, price));
            }
        }

        // Extract price event data before payload is moved
        let price_event_data = if (collect_details || collect_diagnostics) && is_price_event {
            let p = event.payload.get("price").and_then(|p| p.as_f64());
            let t = event
                .payload
                .get("token_mint")
                .and_then(|t| t.as_str())
                .map(String::from);
            p.zip(t)
        } else {
            None
        };

        // Route through existing parsers -> FactorInput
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
            // Increment event counts for pending predictions on this token
            {
                let mut store = state.prediction_store().lock().await;
                store.increment_event_counts(&input.token_mint);
            }
            run_pipeline(&state, input.clone()).await;
        }

        // Drain per-tick detail events from the factor pipeline
        let factor_details = if (collect_details || collect_diagnostics) && is_price_event {
            let mut pipeline = state.pipeline.lock().await;
            pipeline.take_detail_events()
        } else {
            Vec::new()
        };

        // Collect per-tick detail and diagnostics for price events
        if let Some((price, ref token)) = price_event_data {
            tick_num += 1;
            let key = ("hierarchical-filters".to_string(), token.clone());
            let signal_snapshot = state
                .active_signals
                .inner()
                .get(&key)
                .map(|r| r.value().clone());
            let is_current = signal_snapshot.as_ref().is_some_and(|sig| {
                sig.metadata
                    .get("virtual_timestamp")
                    .and_then(|v| v.as_i64())
                    == Some(event.timestamp)
            });

            // Detail log (existing behavior)
            if collect_details {
                let mut detail = serde_json::json!({
                    "timestamp": event.timestamp,
                    "price": price,
                });
                if let Some(ref sig) = signal_snapshot {
                    if is_current {
                        detail["direction"] = serde_json::json!(format!("{:?}", sig.direction));
                        detail["confidence"] = serde_json::json!(sig.confidence);
                        for (k, v) in sig.metadata.as_object().into_iter().flatten() {
                            if k != "virtual_timestamp" && k != "filter_state" {
                                detail[k] = v.clone();
                            }
                        }
                        let preds: Vec<_> = sig
                            .predictions
                            .iter()
                            .map(|p| {
                                serde_json::json!({
                                    "horizon_secs": p.horizon_secs,
                                    "predicted_price": p.predicted_price,
                                    "bounds": [p.prediction_bounds.0, p.prediction_bounds.1],
                                })
                            })
                            .collect();
                        detail["predictions"] = serde_json::json!(preds);
                    } else {
                        detail["stale_signal"] = serde_json::json!(true);
                    }
                }
                // Get convergence_block from factor's per-tick detail events
                // (accurate even when signal is suppressed by the convergence gate)
                if let Some(fd) = factor_details.last() {
                    let cb = fd
                        .get("convergence_block")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    detail["convergence_block"] = serde_json::json!(cb);
                    // Carry detector state from factor details for non-signal ticks
                    if !is_current {
                        for k in ["model_stress", "spectral_event"] {
                            if let Some(v) = fd.get(k) {
                                detail[k] = v.clone();
                            }
                        }
                    }
                }
                detail_events.push(detail);
            }

            // Diagnostics JSONL (new: all pipeline variables per tick)
            if let Some(ref mut writer) = diag_writer {
                let mut diag_line = serde_json::json!({
                    "tick_num": tick_num,
                    "timestamp": event.timestamp,
                    "price": price,
                });

                if let Some(ref sig) = signal_snapshot {
                    if is_current {
                        diag_line["direction"] = serde_json::json!(format!("{:?}", sig.direction));
                        diag_line["confidence"] = serde_json::json!(sig.confidence);
                        diag_line["regime"] = sig
                            .metadata
                            .get("regime")
                            .cloned()
                            .unwrap_or(serde_json::Value::Null);

                        // Full signal metadata (all diagnostics)
                        if let Some(obj) = sig.metadata.as_object() {
                            for (k, v) in obj {
                                if k != "virtual_timestamp" && k != "filter_state" {
                                    diag_line[format!("signal_{}", k)] = v.clone();
                                }
                            }
                        }

                        // Predictions
                        let preds: Vec<_> = sig
                            .predictions
                            .iter()
                            .map(|p| {
                                serde_json::json!({
                                    "horizon_secs": p.horizon_secs,
                                    "predicted_price": p.predicted_price,
                                    "bounds": [p.prediction_bounds.0, p.prediction_bounds.1],
                                })
                            })
                            .collect();
                        diag_line["predictions"] = serde_json::json!(preds);

                        // Feed to diagnostics collector for distribution summaries
                        diagnostics_collector.extract_from_signal_metadata(&sig.metadata);
                    }
                }

                // Convergence block from factor detail events
                if let Some(fd) = factor_details.last() {
                    if let Some(cb) = fd.get("convergence_block") {
                        diag_line["convergence_block"] = cb.clone();
                    }
                }

                // Composition diagnostics from pending/composed signals
                if let Some(composed) = state
                    .pending_signals
                    .iter()
                    .next()
                    .map(|e| e.value().clone())
                {
                    if let Some(ref cd) = composed.diagnostics {
                        diag_line["composition"] = serde_json::to_value(cd).unwrap_or_default();
                        diagnostics_collector.extract_from_composition(cd);
                    }
                }

                serde_json::to_writer(&mut *writer, &diag_line)?;
                writeln!(writer)?;
            }
        }

        // Validate predictions due at this event's virtual time
        validate_due_predictions(
            &state,
            event.timestamp,
            &price_history,
            &mut prediction_outcomes,
        )
        .await;

        event_count += 1;
    }

    // Final sweep: validate remaining predictions at max_time + expiry window
    let sweep_ts = max_ts + PREDICTION_EXPIRY_SECS;
    info!(
        "Replay complete: {} events processed ({} parse errors). Running final validation sweep at t+3600...",
        event_count, parse_errors
    );
    validate_due_predictions(&state, sweep_ts, &price_history, &mut prediction_outcomes).await;

    // Write hierarchical detail log if requested
    if let Some(detail_path) = &opts.detail_log {
        write_detail_log(&detail_events, detail_path)?;
    }

    // Flush diagnostics file
    if let Some(ref mut writer) = diag_writer {
        writer.flush()?;
        info!(
            "Wrote {} diagnostic ticks to {}",
            tick_num,
            opts.diagnostics_file.as_deref().unwrap_or("")
        );
    }

    // Compute distribution summaries for results
    let distribution_summaries = if collect_diagnostics {
        Some(diagnostics_collector.compute_summaries())
    } else {
        None
    };

    // Compute profitable segments from validated predictions
    let profitable_segments = find_profitable_segments(&prediction_outcomes, 50, 0.55);

    print_results(
        &state,
        opts,
        distribution_summaries.as_deref(),
        &profitable_segments,
        &prediction_outcomes,
    )
    .await;

    Ok(())
}
