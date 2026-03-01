use crate::replay::types::ReplayEvent;
use anyhow::Result;
use std::io::Write;

pub fn generate_scenario(
    scenario: &str,
    token_mint: &str,
    steps: u64,
    tick_secs: u64,
    base_price: Option<f64>,
) -> Result<()> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    generate_scenario_to(scenario, token_mint, steps, tick_secs, &mut out, base_price)
}

pub fn generate_scenario_to(
    scenario: &str,
    token_mint: &str,
    steps: u64,
    tick_secs: u64,
    writer: &mut impl Write,
    base_price: Option<f64>,
) -> Result<()> {
    anyhow::ensure!(steps > 0, "steps must be > 0");

    let base_price = base_price.unwrap_or(100.0);
    let base_ts = 1_700_000_000i64;

    // Deterministic pseudo-random tick spacing when tick_secs=0 (variable/realistic)
    let tick_duration = |step: u64| -> i64 {
        if tick_secs > 0 {
            tick_secs as i64
        } else {
            // Variable spacing: 10-120s, deterministic via step index
            let noise = ((step as f64 * 3.17 + 0.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            10 + (noise * 110.0) as i64 // 10..120s
        }
    };

    // Accumulate timestamps from variable durations
    let timestamps: Vec<i64> = {
        let mut ts_vec = Vec::with_capacity(steps as usize);
        let mut t = base_ts;
        for i in 0..steps {
            ts_vec.push(t);
            t += tick_duration(i);
        }
        ts_vec
    };

    match scenario {
        "crash" => {
            let peak_step = steps.max(4) / 4;
            for i in 0..steps {
                let ts = timestamps[i as usize];
                let price = if i <= peak_step {
                    base_price * (1.0 + 0.1 * (i as f64 / peak_step as f64))
                } else {
                    let decay = (i - peak_step) as f64 / (steps - peak_step) as f64;
                    base_price * 1.1 * (1.0 - 0.6 * decay)
                };
                let trending_up = i <= peak_step;
                write_price_event(writer, token_mint, ts, price)?;
                write_scenario_extras(writer, token_mint, ts, price, i, steps, trending_up)?;
            }
        }
        "ramp" => {
            for i in 0..steps {
                let ts = timestamps[i as usize];
                let progress = i as f64 / steps as f64;
                let price = base_price * (1.0 + 1.5 * progress);
                write_price_event(writer, token_mint, ts, price)?;
                write_scenario_extras(writer, token_mint, ts, price, i, steps, true)?;
            }
        }
        "sideways" => {
            for i in 0..steps {
                let ts = timestamps[i as usize];
                let price = base_price * (1.0 + 0.05 * (i as f64 * 0.1).sin());
                let trending_up = (i as f64 * 0.1).cos() > 0.0;
                write_price_event(writer, token_mint, ts, price)?;
                write_scenario_extras(writer, token_mint, ts, price, i, steps, trending_up)?;
            }
        }
        "realistic" => {
            // Multi-regime scenario with variable tick spacing and noise.
            // Phases: sideways warmup -> trend up -> volatile chop -> crash -> recovery
            let phase_len = steps / 5;
            let mut rng_state = 42u64;
            let mut price = base_price * 0.85; // start at 85% of base_price

            for i in 0..steps {
                let ts = timestamps[i as usize];
                // Deterministic pseudo-random noise
                rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let noise = (rng_state >> 33) as f64 / (1u64 << 31) as f64 - 0.5; // [-0.5, 0.5)

                let phase = i / phase_len.max(1);
                let phase_progress = (i % phase_len.max(1)) as f64 / phase_len.max(1) as f64;

                let (drift, vol, trending_up) = match phase {
                    0 => (0.0, 0.3, false),                         // sideways warmup
                    1 => (0.15 * phase_progress, 0.2, true),        // gradual ramp
                    2 => (0.0, 1.5 + phase_progress, false),        // volatile chop
                    3 => (-0.4 * phase_progress, 0.8, false),       // crash
                    _ => (0.1 * (1.0 - phase_progress), 0.4, true), // recovery
                };

                price *= 1.0 + drift / steps as f64 * 5.0 + noise * vol / 100.0;
                price = price.max(1.0);

                write_price_event(writer, token_mint, ts, price)?;
                write_scenario_extras(writer, token_mint, ts, price, i, steps, trending_up)?;
            }
        }
        "manipulation" => {
            // Pump-dump scenario to exercise model stress and spectral event detectors.
            // 4 phases: calm, pump, dump, recovery.
            let calm_end = (steps * 80 / 240).max(1);
            let pump_end = (steps * 140 / 240).max(calm_end + 1);
            let dump_end = (steps * 200 / 240).max(pump_end + 1);
            let mut rng_state = 7u64;
            let mut price = base_price * 1.70; // start at 170% of base_price (calm phase center)

            for i in 0..steps {
                let ts = timestamps[i as usize];
                rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let noise = (rng_state >> 33) as f64 / (1u64 << 31) as f64 - 0.5;

                if i < calm_end {
                    // Phase 1: Calm — stable price, normal noise, organic swaps
                    price *= 1.0 + noise * 0.1 / 100.0;
                    write_price_event(writer, token_mint, ts, price)?;
                    write_scenario_extras(writer, token_mint, ts, price, i, steps, true)?;
                } else if i < pump_end {
                    // Phase 2: Pump — rapid +30% rise over phase, whale buys, high cluster coord
                    let pump_steps = (pump_end - calm_end) as f64;
                    price *= 1.0 + 0.30 / pump_steps + noise * 0.3 / 100.0;
                    price = price.max(1.0);
                    write_price_event(writer, token_mint, ts, price)?;

                    // Frequent whale buys (every 2 steps)
                    if i % 2 == 0 {
                        let whale_amount = price * 5.0 * (1.0 + noise.abs());
                        let wallet = format!("whale_{:02x}", i % 5);
                        let event = ReplayEvent {
                            event_type: "swap".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "signature": format!("sig_pump_{}", i),
                                "wallet": wallet,
                                "wallet_nickname": null,
                                "timestamp": ts,
                                "dex": "Jupiter",
                                "action": "Buy",
                                "token_in": { "mint": "So11111111111111111111111111111111", "symbol": "SOL", "decimals": 9 },
                                "token_out": { "mint": token_mint, "symbol": null, "decimals": 9 },
                                "amount_in": whale_amount,
                                "amount_out": whale_amount * 0.997,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    }
                    // High coordination cluster events (every 5 steps)
                    if i % 5 == 0 {
                        let event = ReplayEvent {
                            event_type: "cluster".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "token_mint": token_mint,
                                "coordination_score": 0.85 + noise.abs() * 0.1,
                                "wallet_count": 3 + (i % 3) as u32,
                                "cluster_id": format!("pump_cluster_{}", i / 5),
                                "timestamp": ts,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    }
                    // OFI heavily buy-skewed
                    if i % 3 == 0 {
                        let buy_vol = price * 8.0;
                        let sell_vol = price * 1.0;
                        let event = ReplayEvent {
                            event_type: "ofi".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "token_mint": token_mint,
                                "buy_volume": buy_vol,
                                "sell_volume": sell_vol,
                                "net_flow": buy_vol - sell_vol,
                                "timestamp": ts,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    }
                } else if i < dump_end {
                    // Phase 3: Dump — sharp -40% crash, reversed flow, whale sells, then herding
                    let phase_progress = (i - pump_end) as f64 / (dump_end - pump_end) as f64;
                    let dump_steps = (dump_end - pump_end) as f64;
                    // Steeper drop: -40% over the dump phase, continuous from pump exit
                    price *= 1.0 - 0.40 / dump_steps + noise * 0.5 / 100.0;
                    price = price.max(1.0);
                    write_price_event(writer, token_mint, ts, price)?;

                    // Whale sells early in dump, then many small sells (herding)
                    let early_dump = phase_progress < 0.4;
                    if early_dump && i % 2 == 0 {
                        let whale_amount = price * 6.0 * (1.0 + noise.abs());
                        let wallet = format!("whale_{:02x}", i % 5);
                        let event = ReplayEvent {
                            event_type: "swap".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "signature": format!("sig_dump_{}", i),
                                "wallet": wallet,
                                "wallet_nickname": null,
                                "timestamp": ts,
                                "dex": "Jupiter",
                                "action": "Sell",
                                "token_in": { "mint": token_mint, "symbol": null, "decimals": 9 },
                                "token_out": { "mint": "So11111111111111111111111111111111", "symbol": "SOL", "decimals": 9 },
                                "amount_in": whale_amount,
                                "amount_out": whale_amount * 0.997,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    } else if !early_dump {
                        // Herding: many small sells from diverse wallets
                        let herd_wallet = format!("herd_{:04x}", (i * 997) % 0xFFFF);
                        let small_amount = price * 0.3 * (1.0 + noise.abs() * 0.5);
                        let event = ReplayEvent {
                            event_type: "swap".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "signature": format!("sig_herd_{}", i),
                                "wallet": herd_wallet,
                                "wallet_nickname": null,
                                "timestamp": ts,
                                "dex": "Jupiter",
                                "action": "Sell",
                                "token_in": { "mint": token_mint, "symbol": null, "decimals": 9 },
                                "token_out": { "mint": "So11111111111111111111111111111111", "symbol": "SOL", "decimals": 9 },
                                "amount_in": small_amount,
                                "amount_out": small_amount * 0.997,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    }
                    // OFI sell-skewed
                    if i % 3 == 0 {
                        let buy_vol = price * 1.0;
                        let sell_vol = price * 7.0;
                        let event = ReplayEvent {
                            event_type: "ofi".to_string(),
                            timestamp: ts,
                            payload: serde_json::json!({
                                "token_mint": token_mint,
                                "buy_volume": buy_vol,
                                "sell_volume": sell_vol,
                                "net_flow": buy_vol - sell_vol,
                                "timestamp": ts,
                            }),
                        };
                        serde_json::to_writer(&mut *writer, &event)?;
                        writeln!(writer)?;
                    }
                } else {
                    // Phase 4: Recovery — gradual normalization
                    let phase_progress = (i - dump_end) as f64 / (steps - dump_end).max(1) as f64;
                    let trough = base_price * 1.70 * 1.30 * 0.60;
                    price = trough * (1.0 + 0.15 * phase_progress) + noise * 0.2;
                    price = price.max(1.0);
                    write_price_event(writer, token_mint, ts, price)?;
                    write_scenario_extras(writer, token_mint, ts, price, i, steps, true)?;
                }
            }
        }
        other => anyhow::bail!(
            "unknown scenario '{}'. Choose: crash, ramp, sideways, realistic, manipulation",
            other
        ),
    }

    Ok(())
}

/// Write OFI, swap, cluster, and pool_state events at appropriate intervals.
fn write_scenario_extras(
    out: &mut impl Write,
    token_mint: &str,
    ts: i64,
    price: f64,
    step: u64,
    total: u64,
    trending_up: bool,
) -> Result<()> {
    if step.is_multiple_of(5) {
        write_ofi_event(out, token_mint, ts, price, step, total)?;
    }
    // Swap events every 3-5 steps (use modulo 4 for determinism)
    if step % 4 == 1 {
        write_swap_event(out, token_mint, ts, price, step, trending_up)?;
    }
    // Cluster events every 10-15 steps (use modulo 12)
    if step % 12 == 5 {
        write_cluster_event(out, token_mint, ts, step)?;
    }
    // Pool state events every 8-10 steps (use modulo 9)
    if step % 9 == 3 {
        write_pool_state_event(out, token_mint, ts, price, step)?;
    }
    Ok(())
}

fn write_price_event(out: &mut impl Write, token_mint: &str, ts: i64, price: f64) -> Result<()> {
    // Deterministic synthetic OHLCV from timestamp and price
    let noise_seed = ts as f64 * 0.0137;
    let spread = price * 0.003; // 0.3% typical intrabar range
    let open = price + (noise_seed.sin() * spread * 0.5);
    let high = price.max(open) + (noise_seed.cos().abs() * spread);
    let low = price.min(open) - ((noise_seed * 1.7).cos().abs() * spread);
    // Sinusoidal volume pattern: base 1000, range +-500
    let volume = 1000.0 + 500.0 * (ts as f64 * 0.001).sin();
    let buy_ratio = 0.5 + 0.2 * (ts as f64 * 0.0023).sin();
    let taker_buy_volume = volume * buy_ratio.clamp(0.2, 0.8);
    let trade_count = (50.0 + 30.0 * (ts as f64 * 0.0017).cos()) as u64;

    let event = ReplayEvent {
        event_type: "price".to_string(),
        timestamp: ts,
        payload: serde_json::json!({
            "token_mint": token_mint,
            "price": price,
            "timestamp": ts,
            "open": open,
            "high": high,
            "low": low,
            "volume": volume,
            "taker_buy_volume": taker_buy_volume,
            "trade_count": trade_count,
        }),
    };
    serde_json::to_writer(&mut *out, &event)?;
    writeln!(out)?;
    Ok(())
}

fn write_ofi_event(
    out: &mut impl Write,
    token_mint: &str,
    ts: i64,
    price: f64,
    step: u64,
    total: u64,
) -> Result<()> {
    let progress = step as f64 / total.max(1) as f64;
    // Deterministic pseudo-noise for reproducibility
    let noise = ((step as f64 * 7.31).sin() * 0.3).abs();
    let buy_volume = price * (1.0 + progress + noise);
    let sell_volume = price * (1.0 - 0.3 * progress + noise * 0.5);
    let event = ReplayEvent {
        event_type: "ofi".to_string(),
        timestamp: ts,
        payload: serde_json::json!({
            "token_mint": token_mint,
            "buy_volume": buy_volume,
            "sell_volume": sell_volume,
            "net_flow": buy_volume - sell_volume,
            "timestamp": ts,
        }),
    };
    serde_json::to_writer(&mut *out, &event)?;
    writeln!(out)?;
    Ok(())
}

fn write_swap_event(
    out: &mut impl Write,
    token_mint: &str,
    ts: i64,
    price: f64,
    step: u64,
    trending_up: bool,
) -> Result<()> {
    let action = if trending_up { "Buy" } else { "Sell" };
    // Deterministic synthetic wallet address
    let wallet = format!("sim_wallet_{:04x}", step * 1337 % 0xFFFF);
    let amount = price * 0.1 * (1.0 + ((step as f64 * 3.17).sin().abs()));
    let event = ReplayEvent {
        event_type: "swap".to_string(),
        timestamp: ts,
        payload: serde_json::json!({
            "signature": format!("sig_{}", step),
            "wallet": wallet,
            "wallet_nickname": null,
            "timestamp": ts,
            "dex": "Jupiter",
            "action": action,
            "token_in": {
                "mint": if trending_up { "So11111111111111111111111111111111" } else { token_mint },
                "symbol": if trending_up { Some("SOL") } else { None::<&str> },
                "decimals": 9
            },
            "token_out": {
                "mint": if trending_up { token_mint } else { "So11111111111111111111111111111111" },
                "symbol": if trending_up { None::<&str> } else { Some("SOL") },
                "decimals": 9
            },
            "amount_in": amount,
            "amount_out": amount * 0.997,
        }),
    };
    serde_json::to_writer(&mut *out, &event)?;
    writeln!(out)?;
    Ok(())
}

fn write_cluster_event(out: &mut impl Write, token_mint: &str, ts: i64, step: u64) -> Result<()> {
    let coordination_score = 0.3 + ((step as f64 * 2.71).sin().abs()) * 0.6;
    let wallet_count = 3 + (step % 8) as u32;
    let event = ReplayEvent {
        event_type: "cluster".to_string(),
        timestamp: ts,
        payload: serde_json::json!({
            "token_mint": token_mint,
            "coordination_score": coordination_score,
            "wallet_count": wallet_count,
            "cluster_id": format!("cluster_{}", step / 12),
            "timestamp": ts,
        }),
    };
    serde_json::to_writer(&mut *out, &event)?;
    writeln!(out)?;
    Ok(())
}

fn write_pool_state_event(
    out: &mut impl Write,
    token_mint: &str,
    ts: i64,
    price: f64,
    _step: u64,
) -> Result<()> {
    // Synthetic tick data: liquidity concentrated around current price
    let current_tick = (price.ln() * 1000.0) as i32;
    let tick_data: Vec<(i32, f64)> = (-3..=3)
        .map(|offset| {
            let tick = current_tick + offset * 10;
            let liq = price * 100.0 * (1.0 - (offset as f64).abs() * 0.2);
            (tick, liq.max(0.0))
        })
        .collect();
    let sqrt_price = price.sqrt();
    let event = ReplayEvent {
        event_type: "pool_state".to_string(),
        timestamp: ts,
        payload: serde_json::json!({
            "pool_address": format!("pool_{}", token_mint),
            "dex": "Orca",
            "token_a": token_mint,
            "token_b": "So11111111111111111111111111111111",
            "current_tick": current_tick,
            "sqrt_price": sqrt_price,
            "tick_data": tick_data,
            "fee_rate": 0.003,
            "timestamp": ts,
        }),
    };
    serde_json::to_writer(&mut *out, &event)?;
    writeln!(out)?;
    Ok(())
}
