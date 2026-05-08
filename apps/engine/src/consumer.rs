use std::sync::atomic::Ordering;
use std::sync::Arc;

use anyhow::Result;
use factor_core::{FactorInput, FactorInputType};
use kokoro_proto::common::{Direction as ProtoDirection, Position as ProtoPosition};
use kokoro_proto::engine::TradeExecution;
use risk::{MarketContext, RiskVerdict};
use shared::redis_streams::StreamNames;
use shared::types::{
    Position, PositionStatus, SignalAction, SignalMetadata, TradingSignal, TrendDirection,
};
use tracing::{debug, info, warn};

use risk::scaling_policy::{ScalingPolicy, TrackRecord};

use crate::state::EngineState;
use crate::venue::SwapParams;

/// Consume events from Redis streams and run through the frozen pipeline.
/// This is a simplified version of lab's consumer -- no hot-reload, no
/// attribution, no event-store recording. Just signal → compose → risk → log.
pub async fn consumer_loop(redis_url: &str, state: Arc<EngineState>) -> Result<()> {
    let client = redis::Client::open(redis_url)?;
    let mut con = client.get_multiplexed_async_connection().await?;

    let streams = [
        StreamNames::SWAPS,
        StreamNames::PRICE_UPDATES,
        StreamNames::OFI_UPDATES,
        StreamNames::CLUSTER_EVENTS,
    ];

    // Start reading from latest entries
    let mut last_ids: Vec<String> = vec!["$".to_string(); streams.len()];

    info!(
        "Engine consumer started, reading from {} streams",
        streams.len()
    );

    loop {
        // XREAD with 1s block timeout
        let mut cmd = redis::cmd("XREAD");
        cmd.arg("BLOCK")
            .arg(1000)
            .arg("COUNT")
            .arg(100)
            .arg("STREAMS");
        for s in &streams {
            cmd.arg(*s);
        }
        for id in &last_ids {
            cmd.arg(id.as_str());
        }

        let result: Option<Vec<redis::Value>> = cmd.query_async(&mut con).await?;

        let entries = match result {
            Some(v) => v,
            None => continue, // timeout, no new data
        };

        for stream_data in entries.iter() {
            let (stream_name, messages) = match stream_data {
                redis::Value::Array(ref arr) if arr.len() >= 2 => {
                    let name = match &arr[0] {
                        redis::Value::BulkString(b) => String::from_utf8_lossy(b).to_string(),
                        _ => continue,
                    };
                    match &arr[1] {
                        redis::Value::Array(ref msgs) => (name, msgs),
                        _ => continue,
                    }
                }
                _ => continue,
            };

            // Find the index in the original streams array by name
            let original_idx = streams.iter().position(|s| *s == stream_name);

            for msg in messages {
                let (msg_id, payload) = match parse_stream_message(msg) {
                    Some(v) => v,
                    None => continue,
                };

                if let Some(idx) = original_idx {
                    last_ids[idx] = msg_id;
                }

                let input = match payload_to_input(&payload) {
                    Some(i) => i,
                    None => continue,
                };

                run_pipeline(&state, input).await;
            }
        }
    }
}

fn parse_stream_message(msg: &redis::Value) -> Option<(String, serde_json::Value)> {
    match msg {
        redis::Value::Array(ref arr) if arr.len() >= 2 => {
            let id = match &arr[0] {
                redis::Value::BulkString(b) => String::from_utf8_lossy(b).to_string(),
                _ => return None,
            };
            let fields = match &arr[1] {
                redis::Value::Array(ref f) => f,
                _ => return None,
            };

            // Extract fields into a map: [key, value, key, value, ...] → HashMap
            let mut data_bytes: Option<&[u8]> = None;
            let mut is_proto = false;

            for chunk in fields.chunks(2) {
                if chunk.len() == 2 {
                    if let (redis::Value::BulkString(k), redis::Value::BulkString(v)) =
                        (&chunk[0], &chunk[1])
                    {
                        if k == b"data" {
                            data_bytes = Some(v.as_slice());
                        } else if k == b"enc" && v == b"proto" {
                            is_proto = true;
                        }
                    }
                }
            }

            let data = data_bytes?;

            if is_proto {
                // Protobuf path: decode MarketEvent → convert to JSON Value
                use prost::Message as ProstMessage;
                use shared::proto_convert::market_event_to_json_value;
                match kokoro_proto::common::MarketEvent::decode(data) {
                    Ok(event) => match market_event_to_json_value(&event) {
                        Some(value) => Some((id, value)),
                        None => {
                            warn!("Engine: proto payload type not handled, entry {}", id);
                            None
                        }
                    },
                    Err(e) => {
                        warn!("Engine: proto decode failed for entry {}: {}", id, e);
                        None
                    }
                }
            } else {
                // JSON fallback
                let val = serde_json::from_slice(data).ok()?;
                Some((id, val))
            }
        }
        _ => None,
    }
}

fn payload_to_input(payload: &serde_json::Value) -> Option<FactorInput> {
    let token_mint = payload
        .get("token_mint")
        .or_else(|| payload.get("tokenMint"))
        .and_then(|v| v.as_str())?
        .to_string();
    let timestamp = payload
        .get("timestamp")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    let event_type = payload
        .get("type")
        .or_else(|| payload.get("event_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("swap");

    let input_type = match event_type {
        "swap" | "Swap" => FactorInputType::Swap,
        "price" | "price_update" | "PriceUpdate" => FactorInputType::PriceUpdate,
        "ofi" | "ofi_update" | "OfiUpdate" => FactorInputType::OfiUpdate,
        "cluster" | "cluster_event" | "ClusterEvent" => FactorInputType::ClusterEvent,
        _ => FactorInputType::Swap,
    };

    Some(FactorInput {
        input_type,
        token_mint,
        timestamp,
        payload: payload.clone(),
        chain: None,
    })
}

async fn run_pipeline(state: &EngineState, input: FactorInput) {
    // Safety gate: emergency stop check
    if state.emergency_stop.load(Ordering::Relaxed) {
        debug!("Emergency stop active — skipping pipeline");
        return;
    }

    let token_mint = input.token_mint.clone();

    // On price updates: refresh position marks and capture any realized PnL
    // from positions that hit stop-loss or take-profit thresholds.
    if matches!(input.input_type, FactorInputType::PriceUpdate) {
        if let Some(price) = input.payload.get("price").and_then(|v| v.as_f64()) {
            let closed_ids = state
                .risk_positions
                .update_prices(&[(token_mint.clone(), price)])
                .await;

            if !closed_ids.is_empty() {
                // Sum realized PnL for positions that just closed.
                let realized_pnl: f64 = closed_ids
                    .iter()
                    .filter_map(|id| state.positions.get(id.as_str()))
                    .map(|e| e.value().pnl_sol)
                    .sum();

                {
                    let mut pnl = state.daily_pnl.write().await;
                    *pnl += realized_pnl;
                    info!(
                        realized_pnl,
                        daily_pnl = *pnl,
                        closed_count = closed_ids.len(),
                        "Realized PnL from closed positions"
                    );
                    if *pnl <= state.max_daily_loss {
                        state.emergency_stop.store(true, Ordering::Relaxed);
                        warn!(
                            daily_pnl = *pnl,
                            max_daily_loss = state.max_daily_loss,
                            "Daily loss limit breached — emergency stop activated"
                        );
                    }
                }

                // Mirror closed status into the engine's position DashMap.
                for id in &closed_ids {
                    if let Some(mut entry) = state.positions.get_mut(id.as_str()) {
                        if let Some(risk_pos) = state.risk_positions.get_position_by_id(id).await {
                            entry.status = risk_pos.status;
                            entry.pnl_sol = risk_pos.pnl_sol;
                            entry.pnl_pct = risk_pos.pnl_pct;
                            entry.close_reason = risk_pos.close_reason;
                            entry.closed_at = risk_pos.closed_at;
                            entry.current_price = risk_pos.current_price;
                        }
                    }
                }
            }
        }
    }

    // Step 1: Run all factors
    let new_signals = {
        let mut pipeline = state.pipeline.lock().await;
        pipeline.process(&input, &state.blackboard)
    };

    if new_signals.is_empty() {
        return;
    }

    // Step 2: Store signals
    for signal in &new_signals {
        state.active_signals.upsert(signal);
    }

    // Step 3: Compose
    let all_signals = state.active_signals_for_token(&token_mint);
    let (composed, _observer_signals) = {
        let composer = state.composer.read().await;
        composer.compose(&token_mint, &all_signals)
    };

    let composed = match composed {
        Some(c) => c,
        None => return,
    };

    if composed.vetoed_by.is_some() {
        debug!(
            token = %token_mint,
            vetoed_by = ?composed.vetoed_by,
            "Signal vetoed"
        );
        return;
    }

    if composed.confidence < 0.01 {
        return;
    }

    info!(
        token = %token_mint,
        direction = ?composed.direction,
        confidence = composed.confidence,
        "Composed signal"
    );

    // Step 4: Risk check + execution dispatch
    if state.auto_execute {
        // Position ceiling check
        let open_count = state
            .positions
            .iter()
            .filter(|e| matches!(e.value().status, PositionStatus::Open))
            .count();
        if open_count >= state.max_positions {
            debug!(
                token = %token_mint,
                open = open_count,
                max = state.max_positions,
                "Position ceiling reached — skipping execution"
            );
            return;
        }
        let volatility = state
            .blackboard
            .get::<f64>(&format!("volatility:{}", token_mint))
            .unwrap_or(0.0);

        // Determine position size via scaling policy informed by the closed-position history.
        let base_size = {
            let policy = ScalingPolicy::from_env();
            let daily_pnl: Vec<f64> = state
                .positions
                .iter()
                .filter(|e| e.value().status != PositionStatus::Open)
                .map(|e| e.value().pnl_sol)
                .collect();
            let track = TrackRecord::from_daily_pnl(daily_pnl);
            policy.recommended_size(&track)
        };

        let signal = TradingSignal {
            signal_id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            action: match composed.direction {
                factor_core::Direction::Buy => SignalAction::Buy,
                factor_core::Direction::Sell => SignalAction::Sell,
                factor_core::Direction::Hold => SignalAction::Hold,
            },
            token_mint: token_mint.clone(),
            token_symbol: None,
            amount_sol: base_size * composed.confidence, // scaled by both policy and confidence
            confidence: composed.confidence,
            urgency: composed.confidence,
            source_wallet: String::new(),
            price_at_signal: state
                .blackboard
                .get::<f64>(&format!("price:{}", token_mint))
                .unwrap_or(0.0),
            metadata: SignalMetadata {
                dex_used: String::new(),
                liquidity_usd: 0.0,
                holder_count: None,
                safety_score: 0.0,
                trend_direction: TrendDirection::Neutral,
                volatility,
            },
            chain: None,
        };

        let ctx = MarketContext {
            volatility,
            ..MarketContext::default()
        };
        let verdict = state.risk_manager.evaluate(signal, &ctx).await;

        match verdict {
            RiskVerdict::AutoExecute(signal) => {
                info!(
                    token = %signal.token_mint,
                    action = ?signal.action,
                    amount = signal.amount_sol,
                    "Auto-executing signal"
                );

                if let Some(ref venue) = state.venue {
                    let params = SwapParams {
                        token_mint: signal.token_mint.clone(),
                        direction: composed.direction,
                        size_sol: signal.amount_sol,
                        slippage_bps: 0, // Let venue config default apply
                        price_at_signal: signal.price_at_signal,
                    };
                    match venue.execute_swap(params).await {
                        Ok(result) => {
                            info!(
                                token = %signal.token_mint,
                                signature = %result.signature,
                                price = result.price,
                                "Trade executed"
                            );
                            let direction_str = match composed.direction {
                                factor_core::Direction::Buy => "long",
                                factor_core::Direction::Sell => "short",
                                factor_core::Direction::Hold => "flat",
                            };
                            let token_amount = if result.price > 0.0 {
                                result.size_sol / result.price
                            } else {
                                0.0
                            };
                            let position = Position {
                                id: uuid::Uuid::new_v4().to_string(),
                                token_mint: signal.token_mint.clone(),
                                token_symbol: signal.token_symbol.clone(),
                                entry_price: result.price,
                                current_price: result.price,
                                amount_sol: result.size_sol,
                                token_amount,
                                entry_timestamp: signal.timestamp,
                                source_signal_id: signal.signal_id.clone(),
                                source_wallet: signal.source_wallet.clone(),
                                status: PositionStatus::Open,
                                pnl_sol: 0.0,
                                pnl_pct: 0.0,
                                stop_loss_pct: -0.15,
                                take_profit_pct: 0.30,
                                close_reason: None,
                                closed_at: None,
                                user_id: None,
                                stop_loss_breach_start: None,
                                take_profit_breach_start: None,
                                contributing_factors: Some(composed.contributing_factors.clone()),
                                intended_price: Some(signal.price_at_signal),
                                fill_price: Some(result.price),
                                execution_slippage_bps: None,
                                execution_cost_bps: None,
                                execution_latency_ms: None,
                                tx_signature: Some(result.signature.clone()),
                                execution_backend: Some(venue.name().to_string()),
                                direction: Some(direction_str.to_string()),
                            };
                            state
                                .positions
                                .insert(position.id.clone(), position.clone());

                            // Update daily PnL and check loss limit
                            {
                                let mut pnl = state.daily_pnl.write().await;
                                *pnl -= result.fee_sol; // fees reduce PnL
                                if *pnl <= state.max_daily_loss {
                                    state.emergency_stop.store(true, Ordering::Relaxed);
                                    warn!(
                                        daily_pnl = *pnl,
                                        max_daily_loss = state.max_daily_loss,
                                        "Daily loss limit breached — emergency stop activated"
                                    );
                                }
                            }

                            // Record attribution for each contributing factor.
                            // Entry-side attribution: cost is fee_sol (negative PnL at entry).
                            for factor_name in &composed.contributing_factors {
                                state
                                    .attribution
                                    .record_signal(factor_name, composed.confidence);
                                state
                                    .attribution
                                    .record_trade(&attribution::TradeAttribution {
                                        factor_name: factor_name.clone(),
                                        token_mint: signal.token_mint.clone(),
                                        direction: match composed.direction {
                                            factor_core::Direction::Buy => {
                                                factor_core::Direction::Buy
                                            }
                                            factor_core::Direction::Sell => {
                                                factor_core::Direction::Sell
                                            }
                                            factor_core::Direction::Hold => {
                                                factor_core::Direction::Hold
                                            }
                                        },
                                        pnl_sol: -result.fee_sol,
                                        confidence_at_signal: composed.confidence,
                                        timestamp: chrono::Utc::now().timestamp(),
                                    });
                            }

                            // Update equity curve history.
                            {
                                let total_pnl: f64 =
                                    state.positions.iter().map(|e| e.value().pnl_sol).sum();
                                let mut equity = state.equity_history.lock().await;
                                equity.push(crate::state::EquityPoint {
                                    timestamp: chrono::Utc::now().timestamp(),
                                    equity: total_pnl,
                                });
                                // Keep the last 1000 data points to avoid unbounded growth.
                                let len = equity.len();
                                if len > 1000 {
                                    equity.drain(..len - 1000);
                                }
                            }

                            // Broadcast position update to gRPC subscribers
                            let proto_pos = position_to_proto(&position);
                            let _ = state.position_tx.send(proto_pos);

                            // Broadcast trade execution to gRPC subscribers
                            let trade_event = TradeExecution {
                                trade_id: position.id.clone(),
                                bot_id: state.bot_id.clone(),
                                token_mint: signal.token_mint.clone(),
                                direction: direction_to_proto(composed.direction) as i32,
                                price: result.price,
                                size_sol: result.size_sol,
                                fee_sol: result.fee_sol,
                                signature: result.signature.clone(),
                                timestamp_ms: chrono::Utc::now().timestamp_millis(),
                                status: "confirmed".to_string(),
                            };
                            let _ = state.trade_tx.send(trade_event);
                        }
                        Err(e) => {
                            tracing::error!(
                                token = %signal.token_mint,
                                error = %e,
                                "Trade execution failed"
                            );
                        }
                    }
                } else {
                    debug!(
                        token = %signal.token_mint,
                        "No venue configured, skipping execution"
                    );
                }
            }
            RiskVerdict::QueueForApproval(checked) => {
                info!(
                    token = %checked.signal.token_mint,
                    "Signal queued for approval"
                );
            }
            RiskVerdict::Rejected(reason) => {
                debug!(
                    token = %token_mint,
                    reason = %reason,
                    "Signal rejected by risk manager"
                );
            }
        }
    }
}

fn direction_to_proto(d: factor_core::Direction) -> ProtoDirection {
    match d {
        factor_core::Direction::Buy => ProtoDirection::Buy,
        factor_core::Direction::Sell => ProtoDirection::Sell,
        factor_core::Direction::Hold => ProtoDirection::Hold,
    }
}

fn position_to_proto(p: &Position) -> ProtoPosition {
    let direction = match p.direction.as_deref() {
        Some("long") => ProtoDirection::Buy as i32,
        Some("short") => ProtoDirection::Sell as i32,
        _ => ProtoDirection::Hold as i32,
    };

    ProtoPosition {
        id: p.id.clone(),
        token_mint: p.token_mint.clone(),
        token_symbol: p.token_symbol.clone(),
        direction,
        entry_price: p.entry_price,
        current_price: p.current_price,
        size_sol: p.amount_sol,
        token_amount: p.token_amount,
        unrealized_pnl: p.pnl_sol,
        pnl_pct: p.pnl_pct,
        entry_timestamp_ms: p.entry_timestamp,
        source_signal_id: p.source_signal_id.clone(),
        stop_loss_pct: p.stop_loss_pct,
        take_profit_pct: p.take_profit_pct,
        status: p.status.to_string(),
    }
}
