use super::super::diagnostics::DistributionSummary;
use super::super::types::{PredictionOutcome, ProfitableSegment, ReplayOpts};
use super::super::validation::compute_signal_quality;
use super::result_collector::collect_results;
use crate::AppState;
use anyhow::{Context, Result};
use prediction::SignalTier;
use std::io::Write;
use tracing::info;

pub(in crate::replay) async fn print_results(
    state: &AppState,
    opts: &ReplayOpts,
    distributions: Option<&[DistributionSummary]>,
    segments: &[ProfitableSegment],
    outcomes: &[PredictionOutcome],
) {
    if opts.output_json {
        let json = collect_results(state, distributions, segments, outcomes).await;
        println!(
            "{}",
            serde_json::to_string_pretty(&json).unwrap_or_default()
        );
        return;
    }

    let tier = opts.output_tier;

    // Text table output -- compute values inline for table formatting
    let scorecards = state.attribution().all_scorecards();
    let positions: Vec<_> = state.positions.iter().map(|e| e.value().clone()).collect();
    let total_trades = positions.len();
    let open = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .count();
    let closed = total_trades - open;
    let realized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status != shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let unrealized_pnl: f64 = positions
        .iter()
        .filter(|p| p.status == shared::types::PositionStatus::Open)
        .map(|p| p.pnl_sol)
        .sum();
    let total_pnl = realized_pnl + unrealized_pnl;
    let winners = positions
        .iter()
        .filter(|p| p.pnl_sol > 0.0 && p.status != shared::types::PositionStatus::Open)
        .count();
    let win_rate = if closed > 0 {
        winners as f64 / closed as f64
    } else {
        0.0
    };

    // === SUMMARY (Minimal+) ===
    println!();
    println!("══════════════════════════════════════════════════════════════");
    println!("  REPLAY RESULTS");
    println!("══════════════════════════════════════════════════════════════");
    println!();
    println!(
        "  Trades: {} total ({} open, {} closed)",
        total_trades, open, closed
    );
    println!(
        "  Win rate: {:.1}% ({}/{})",
        win_rate * 100.0,
        winners,
        closed
    );
    println!("  Realized PnL:   {:.6} SOL", realized_pnl);
    println!("  Unrealized PnL: {:.6} SOL", unrealized_pnl);
    println!("  Total PnL:      {:.6} SOL", total_pnl);

    // Compute signal quality once for EV summary line (shown at Minimal+)
    let sq = if !outcomes.is_empty() {
        Some(compute_signal_quality(outcomes))
    } else {
        None
    };
    if let Some(ref sq) = sq {
        let overall_ev = sq["overall_ev_bps"].as_f64().unwrap_or(0.0);
        let best_tier = sq["best_tier"].as_str().unwrap_or("Baseline");
        let best_ev = sq["best_tier_ev_bps"].as_f64().unwrap_or(0.0);
        println!();
        println!(
            "  Overall EV: {:>+.1} bps/trade  |  Best tier: {} ({:>+.1} bps)",
            overall_ev, best_tier, best_ev
        );
    }

    // === FACTOR TABLE (Standard+) ===
    if tier.show_factor_table() && !scorecards.is_empty() {
        println!();
        println!("  ┌──────────────────────┬────────┬────────┬──────────┬──────────┬───────────┬──────────┐");
        println!("  │ Factor               │ Signals│ Trades │ Win Rate │ PnL (SOL)│ Dir. Acc. │ MAE      │");
        println!("  ├──────────────────────┼────────┼────────┼──────────┼──────────┼───────────┼──────────┤");
        for s in &scorecards {
            let trades = s.winning_trades + s.losing_trades;
            let name = if s.factor_name.len() > 20 {
                format!("{}...", &s.factor_name[..17])
            } else {
                s.factor_name.clone()
            };
            println!(
                "  │ {:<20} │ {:>6} │ {:>6} │ {:>7.1}% │ {:>+8.4} │ {:>8.1}% │ {:>8.4} │",
                name,
                s.total_signals,
                trades,
                s.win_rate() * 100.0,
                s.total_pnl_sol,
                s.directional_accuracy() * 100.0,
                s.mae(),
            );
        }
        println!("  └──────────────────────┴────────┴────────┴──────────┴──────────┴───────────┴──────────┘");
    }

    // === SIGNAL QUALITY ANALYSIS (Standard+) ===
    if tier.show_signal_quality() {
        if let Some(ref sq) = sq {
            println!();
            println!("  ┌── SIGNAL QUALITY ANALYSIS ───────────────────────────────────────────┐");
            println!("  │ Signal Tier        │  Trades │ EV (bps) │ Win Rate │  Sharpe │ Best  │");
            println!("  ├────────────────────┼─────────┼──────────┼──────────┼─────────┼───────┤");
            for signal_tier in &SignalTier::ALL {
                let key = signal_tier.key();
                if let Some(bucket) = sq["signal_quality"].get(key) {
                    let total = bucket["total"].as_u64().unwrap_or(0);
                    if total == 0 {
                        continue;
                    }
                    let ev = bucket["ev_bps"].as_f64().unwrap_or(0.0);
                    let wr = bucket["win_rate"].as_f64().unwrap_or(0.0);
                    let sharpe = bucket["sharpe"].as_f64().unwrap_or(0.0);
                    let best = bucket["max_win_bps"].as_f64().unwrap_or(0.0);
                    println!(
                        "  │ {:<18} │ {:>7} │ {:>+8.1} │ {:>7.1}% │ {:>+6.2} │ {:>+5.0} │",
                        signal_tier.label(),
                        total,
                        ev,
                        wr * 100.0,
                        sharpe,
                        best
                    );
                }
            }
            println!("  └────────────────────┴─────────┴──────────┴──────────┴─────────┴───────┘");
        }
    }

    // === TIER x HORIZON (Detailed+) ===
    if tier.show_tier_horizon() {
        if let Some(ref sq) = sq {
            let horizons = ["300s", "1800s", "3600s"];
            let has_tier_horizon = !sq["signal_tier_horizon"]
                .as_object()
                .is_none_or(|m| m.is_empty());
            if has_tier_horizon {
                println!();
                println!(
                    "  ┌── EV BY TIER x HORIZON (bps) ────────────────────────────────────────┐"
                );
                println!("  │ Signal Tier        │   300s  │  1800s  │  3600s  │");
                println!("  ├────────────────────┼─────────┼─────────┼─────────┤");
                for signal_tier in &SignalTier::ALL {
                    let key = signal_tier.key();
                    let vals: Vec<String> = horizons
                        .iter()
                        .map(|h| {
                            let th_key = format!("{}_{}", key, h);
                            sq["signal_tier_horizon"]
                                .get(&th_key)
                                .and_then(|b| b["ev_bps"].as_f64())
                                .map(|ev| format!("{:>+7.1}", ev))
                                .unwrap_or_else(|| "      -".to_string())
                        })
                        .collect();
                    let has_any = vals.iter().any(|v| !v.contains('-'));
                    if has_any {
                        println!(
                            "  │ {:<18} │ {} │ {} │ {} │",
                            signal_tier.label(),
                            vals[0],
                            vals[1],
                            vals[2]
                        );
                    }
                }
                println!("  └────────────────────┴─────────┴─────────┴─────────┘");
            }
        }
    }

    if !scorecards.is_empty() {
        let horizon_keys = ["300s", "1800s", "3600s"];
        let has_horizon_data = scorecards.iter().any(|s| !s.horizon_buckets.is_empty());

        // === DIRECTION ACCURACY (Detailed+) ===
        if tier.show_direction_accuracy() && has_horizon_data {
            println!();
            println!("  ═══ DIRECTION ACCURACY (by horizon) ═══");
            println!(
                "  {:.<20} │ {:>6} │ {:>6} │ {:>6}",
                "Factor / Horizon", "300s", "1800s", "3600s"
            );
            for s in &scorecards {
                if s.horizon_buckets.is_empty() {
                    continue;
                }
                let name = if s.factor_name.len() > 20 {
                    format!("{}...", &s.factor_name[..17])
                } else {
                    s.factor_name.clone()
                };
                let vals: Vec<String> = horizon_keys
                    .iter()
                    .map(|k| {
                        s.horizon_buckets
                            .get(*k)
                            .map(|b| format!("{:>5.1}%", b.direction_accuracy() * 100.0))
                            .unwrap_or_else(|| "   -  ".to_string())
                    })
                    .collect();
                println!("  {:<20} │ {} │ {} │ {}", name, vals[0], vals[1], vals[2]);
            }

            // === PRICE ERROR -- MAE (by horizon x density) ===
            let density_keys = ["low", "medium", "high"];
            let has_density_data = scorecards.iter().any(|s| !s.density_buckets.is_empty());
            if has_density_data {
                println!();
                println!("  ═══ PRICE ERROR — MAE (by horizon x density) ═══");
                println!(
                    "  {:.<20} │ {:>8} │ {:>8} │ {:>8}",
                    "Factor / Density", "300s", "1800s", "3600s"
                );
                for s in &scorecards {
                    if s.horizon_buckets.is_empty() {
                        continue;
                    }
                    let short_name = if s.factor_name.len() > 12 {
                        &s.factor_name[..12]
                    } else {
                        &s.factor_name
                    };
                    for dk in &density_keys {
                        if !s.density_buckets.contains_key(*dk) {
                            continue;
                        }
                        let label = format!("{} / {}", short_name, dk);
                        let d_bucket = &s.density_buckets[*dk];
                        println!(
                            "  {:<20} │ {:>8.4} │ {:>8} │ {:>8}",
                            label,
                            d_bucket.mae(),
                            "-",
                            "-"
                        );
                    }
                }
            }
        }

        // === CALIBRATION (Detailed+) ===
        if tier.show_calibration() && has_horizon_data {
            println!();
            println!("  ═══ CALIBRATION (by horizon) ═══");
            println!(
                "  {:.<20} │ {:>6} │ {:>6} │ {:>6}",
                "Factor / Horizon", "300s", "1800s", "3600s"
            );
            for s in &scorecards {
                if s.horizon_buckets.is_empty() {
                    continue;
                }
                let name = if s.factor_name.len() > 20 {
                    format!("{}...", &s.factor_name[..17])
                } else {
                    s.factor_name.clone()
                };
                let vals: Vec<String> = horizon_keys
                    .iter()
                    .map(|k| {
                        s.horizon_buckets
                            .get(*k)
                            .map(|b| format!("{:>5.1}%", b.calibration() * 100.0))
                            .unwrap_or_else(|| "   -  ".to_string())
                    })
                    .collect();
                println!("  {:<20} │ {} │ {} │ {}", name, vals[0], vals[1], vals[2]);
            }
        }

        // === REGIME ACCURACY (Detailed+) ===
        if tier.show_regime_accuracy() {
            let regime_keys = ["Trending", "Ranging", "Volatile"];
            let has_regime_data = scorecards.iter().any(|s| !s.regime_buckets.is_empty());
            if has_regime_data {
                println!();
                println!("  ═══ REGIME ACCURACY ═══");
                println!(
                    "  {:.<20} │ {:>10} │ {:>8} │ {:>8} │ {:>6}",
                    "Factor / Regime", "Dir. Acc.", "MAE", "Calib.", "Count"
                );
                for s in &scorecards {
                    if s.regime_buckets.is_empty() {
                        continue;
                    }
                    let short_name = if s.factor_name.len() > 12 {
                        &s.factor_name[..12]
                    } else {
                        &s.factor_name
                    };
                    for rk in &regime_keys {
                        if let Some(b) = s.regime_buckets.get(*rk) {
                            let label = format!("{} / {}", short_name, rk);
                            println!(
                                "  {:<20} │ {:>9.1}% │ {:>8.4} │ {:>7.1}% │ {:>6}",
                                label,
                                b.direction_accuracy() * 100.0,
                                b.mae(),
                                b.calibration() * 100.0,
                                b.total
                            );
                        }
                    }
                }

                // === HORIZON x REGIME CROSS-TABLE ===
                let has_cross_data = scorecards
                    .iter()
                    .any(|s| !s.horizon_regime_buckets.is_empty());
                if has_cross_data && has_horizon_data {
                    println!();
                    println!("  ═══ HORIZON x REGIME (direction accuracy) ═══");
                    let cross_keys: Vec<String> = regime_keys
                        .iter()
                        .flat_map(|r| horizon_keys.iter().map(move |h| format!("{}_{}", h, r)))
                        .collect();
                    println!(
                        "  {:.<20} │ {:>8} │ {:>8} │ {:>8}",
                        "Horizon_Regime", "Dir.Acc%", "MAE", "Count"
                    );
                    for s in &scorecards {
                        if s.horizon_regime_buckets.is_empty() {
                            continue;
                        }
                        let short_name = if s.factor_name.len() > 10 {
                            &s.factor_name[..10]
                        } else {
                            &s.factor_name
                        };
                        for ck in &cross_keys {
                            if let Some(b) = s.horizon_regime_buckets.get(ck.as_str()) {
                                let label = format!("{}/{}", short_name, ck);
                                println!(
                                    "  {:<20} │ {:>7.1}% │ {:>8.4} │ {:>6}",
                                    label,
                                    b.direction_accuracy() * 100.0,
                                    b.mae(),
                                    b.total
                                );
                            }
                        }
                    }
                }
            }
        }

        // === CONVERGENCE (Detailed+) ===
        if tier.show_convergence() {
            let has_convergence = scorecards
                .iter()
                .any(|s| s.convergence_event_count.is_some());
            if has_convergence {
                println!();
                println!("  ═══ CONVERGENCE ═══");
                println!("  {:.<20} │ Events to MAE < 2%", "Factor");
                for s in &scorecards {
                    let name = if s.factor_name.len() > 20 {
                        format!("{}...", &s.factor_name[..17])
                    } else {
                        s.factor_name.clone()
                    };
                    let val = s
                        .convergence_event_count
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "not yet".to_string());
                    println!("  {:<20} │ {}", name, val);
                }
            }
        }
    }

    // === FILTER HEALTH (Full+) ===
    if tier.show_filter_health() {
        if let Some(dists) = distributions {
            let filter_names = ["fast", "medium", "slow"];
            let has_filter_data = filter_names.iter().any(|f| {
                dists
                    .iter()
                    .any(|d| d.name == format!("filter_{}_innovation", f))
            });
            if has_filter_data {
                println!();
                println!("  ═══ FILTER HEALTH ═══");
                println!(
                    "  {:<8} │ {:>14} │ {:>10} │ {:>10}",
                    "Filter", "Avg Innovation", "Avg R_eff", "Count"
                );
                for f in &filter_names {
                    let inn = dists
                        .iter()
                        .find(|d| d.name == format!("filter_{}_innovation", f));
                    let r_eff = dists
                        .iter()
                        .find(|d| d.name == format!("filter_{}_r_effective", f));
                    if let Some(inn_d) = inn {
                        println!(
                            "  {:<8} │ {:>14.8} │ {:>10.2e} │ {:>10}",
                            f,
                            inn_d.mean,
                            r_eff.map(|d| d.mean).unwrap_or(0.0),
                            inn_d.count,
                        );
                    }
                }
            }

            // === PRECISION FILTER ===
            let precision_dist = dists.iter().find(|d| d.name == "precision_active");
            if let Some(pd) = precision_dist {
                println!();
                println!("  ═══ PRECISION FILTER ═══");
                let activation_rate = pd.mean;
                println!(
                    "  Activation rate: {:.1}% of ticks",
                    activation_rate * 100.0
                );
                println!("  Total ticks tracked: {}", pd.count);
            }
        }
    }

    // === EMPIRICAL ACCURACY (Full+) ===
    if tier.show_empirical_accuracy() {
        if let Some(dists) = distributions {
            let has_empirical = dists
                .iter()
                .any(|d| d.name.starts_with("empirical_accuracy_"));
            if has_empirical {
                println!();
                println!("  ═══ EMPIRICAL ACCURACY ═══");
                for horizon in &["300s", "1800s", "3600s"] {
                    let key = format!("empirical_accuracy_{}", horizon);
                    if let Some(d) = dists.iter().find(|d| d.name == key) {
                        println!(
                            "  {}: {:.1}% (mean over {} ticks)",
                            horizon,
                            d.mean * 100.0,
                            d.count
                        );
                    }
                }
            }
        }
    }

    // === DISTRIBUTION SUMMARIES (Full+) ===
    if tier.show_distributions() {
        if let Some(dists) = distributions {
            if !dists.is_empty() {
                println!();
                println!(
                    "  ═══ DISTRIBUTION SUMMARIES ({} variables) ═══",
                    dists.len()
                );
                println!(
                    "  {:.<30} │ {:>6} │ {:>10} │ {:>10} │ {:>10} │ {:>10}",
                    "Variable", "Count", "Mean", "StdDev", "P50", "P95"
                );
                for d in dists {
                    let name = if d.name.len() > 30 {
                        format!("{}...", &d.name[..27])
                    } else {
                        d.name.clone()
                    };
                    println!(
                        "  {:<30} │ {:>6} │ {:>10.6} │ {:>10.6} │ {:>10.6} │ {:>10.6}",
                        name, d.count, d.mean, d.std_dev, d.p50, d.p95
                    );
                }
            }
        }
    }

    // === PROFITABLE SEGMENTS (Full+) ===
    if tier.show_profitable_segments() {
        if !segments.is_empty() {
            println!();
            println!("  ═══ PROFITABLE SEGMENTS (accuracy >= 55% over 50-prediction window) ═══");
            println!(
                "  {:<6} │ {:>14} │ {:>14} │ {:>6} │ {:>8} │ {:>9} │ {:>8}",
                "Horizon", "Start Time", "End Time", "Count", "Accuracy", "Avg Price", "Range%"
            );
            for seg in segments.iter().take(20) {
                println!(
                    "  {:<6} │ {:>14} │ {:>14} │ {:>6} │ {:>7.1}% │ {:>9.2} │ {:>7.2}%",
                    seg.horizon,
                    seg.start_ts,
                    seg.end_ts,
                    seg.num_predictions,
                    seg.direction_accuracy * 100.0,
                    seg.avg_price,
                    seg.price_range_pct
                );
            }
            if segments.len() > 20 {
                println!("  ... and {} more segments", segments.len() - 20);
            }
        } else {
            println!();
            println!(
                "  ═══ No profitable segments found (accuracy >= 55% over 50 predictions) ═══"
            );
        }
    }

    let pending = state.prediction_store().lock().await.pending_count();
    if pending > 0 {
        println!();
        println!(
            "  ({} predictions still pending — no price data at horizon)",
            pending
        );
    }

    println!();
}

pub(in crate::replay) fn write_detail_log(
    detail_events: &[serde_json::Value],
    path: &str,
) -> Result<()> {
    if detail_events.is_empty() {
        info!("No hierarchical detail events to write");
        return Ok(());
    }

    let file =
        std::fs::File::create(path).with_context(|| format!("creating detail log: {}", path))?;
    let mut writer = std::io::BufWriter::new(file);
    for event in detail_events {
        serde_json::to_writer(&mut writer, event)?;
        writeln!(writer)?;
    }
    info!("Wrote {} detail events to {}", detail_events.len(), path);
    Ok(())
}
