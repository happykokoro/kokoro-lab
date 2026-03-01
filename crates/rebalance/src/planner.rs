use crate::types::*;

/// Generate a trade plan to reduce portfolio drift
pub fn generate_plan(drift: &DriftAnalysis, config: &RebalanceConfig) -> TradePlan {
    if !drift.needs_rebalance {
        return TradePlan {
            trades: vec![],
            total_slippage_cost_sol: 0.0,
            drift_before: drift.max_drift_pct,
            drift_after_estimate: drift.max_drift_pct,
            skipped_reason: Some("No drift exceeds rebalancing band".into()),
        };
    }

    let mut sells = Vec::new();
    let mut buys = Vec::new();

    for entry in &drift.entries {
        if !entry.exceeds_band {
            continue;
        }

        let trade_sol = entry.sol_over_under.abs();
        if trade_sol < config.min_trade_sol {
            continue;
        }

        // Estimate slippage: simple model — 5 bps base + impact proportional to trade size / liquidity
        // This is a placeholder; real slippage comes from microstructure data
        let estimated_slippage = 5.0 + (trade_sol * 2.0); // rough bps estimate

        if estimated_slippage > config.max_slippage_bps {
            continue; // skip if slippage too high
        }

        let trade = RebalanceTrade {
            token_mint: entry.token_mint.clone(),
            token_symbol: entry.token_symbol.clone(),
            action: if entry.drift_pct > 0.0 {
                TradeAction::Sell
            } else {
                TradeAction::Buy
            },
            amount_sol: trade_sol,
            estimated_slippage_bps: estimated_slippage,
            reason: format!(
                "{} drift {:.1}% (target {:.1}%, current {:.1}%)",
                if entry.drift_pct > 0.0 {
                    "Overweight"
                } else {
                    "Underweight"
                },
                entry.drift_pct * 100.0,
                entry.target_pct * 100.0,
                entry.current_pct * 100.0,
            ),
        };

        if entry.drift_pct > 0.0 {
            sells.push(trade);
        } else {
            buys.push(trade);
        }
    }

    // Sort sells by largest drift first (reduce biggest imbalance first)
    sells.sort_by(|a, b| {
        b.amount_sol
            .partial_cmp(&a.amount_sol)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // Sort buys by largest drift first
    buys.sort_by(|a, b| {
        b.amount_sol
            .partial_cmp(&a.amount_sol)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut trades = Vec::new();
    trades.extend(sells);
    trades.extend(buys);

    let total_slippage: f64 = trades
        .iter()
        .map(|t| t.amount_sol * t.estimated_slippage_bps / 10_000.0)
        .sum();

    // Estimate drift after rebalancing
    let drift_after = if trades.is_empty() {
        drift.max_drift_pct
    } else {
        // Rough estimate: reduce drift proportionally to trades executed
        let total_trade_sol: f64 = trades.iter().map(|t| t.amount_sol).sum();
        let reduction_ratio = (total_trade_sol / drift.total_portfolio_sol).min(1.0);
        drift.max_drift_pct * (1.0 - reduction_ratio * 0.8) // 80% effectiveness estimate
    };

    let skipped = if trades.is_empty() {
        Some("All trades below minimum size or exceed slippage limit".into())
    } else {
        None
    };

    TradePlan {
        trades,
        total_slippage_cost_sol: total_slippage,
        drift_before: drift.max_drift_pct,
        drift_after_estimate: drift_after,
        skipped_reason: skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drift::compute_drift;

    fn make_target(mint: &str, target_pct: f64, band_pct: f64) -> AllocationTarget {
        AllocationTarget {
            token_mint: mint.to_string(),
            symbol: Some(mint.to_string()),
            target_pct,
            band_pct,
            max_pct: 1.0,
        }
    }

    fn make_holding(mint: &str, value_sol: f64) -> CurrentHolding {
        CurrentHolding {
            token_mint: mint.to_string(),
            token_symbol: Some(mint.to_string()),
            value_sol,
            liquidity_depth_sol: None,
        }
    }

    fn default_config() -> RebalanceConfig {
        RebalanceConfig {
            enabled: true,
            check_interval_secs: 300,
            band_pct: 0.05,
            min_trade_sol: 0.1,
            max_slippage_bps: 100.0,
            targets: vec![],
        }
    }

    #[test]
    fn no_drift_empty_plan_with_skipped_reason() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        let holdings = vec![make_holding("SOL", 5.0), make_holding("BONK", 5.0)];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = default_config();

        let plan = generate_plan(&drift, &config);
        assert!(plan.trades.is_empty());
        assert!(plan.skipped_reason.is_some());
        assert!(plan
            .skipped_reason
            .unwrap()
            .contains("No drift exceeds rebalancing band"));
    }

    #[test]
    fn overweight_single_token_generates_sell_trade() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // SOL at 80%, BONK at 20%
        let holdings = vec![make_holding("SOL", 8.0), make_holding("BONK", 2.0)];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = default_config();

        let plan = generate_plan(&drift, &config);
        assert!(!plan.trades.is_empty());
        assert!(plan.skipped_reason.is_none());

        let sol_trade = plan.trades.iter().find(|t| t.token_mint == "SOL").unwrap();
        assert_eq!(sol_trade.action, TradeAction::Sell);
        assert!(sol_trade.amount_sol > 0.0);

        let bonk_trade = plan.trades.iter().find(|t| t.token_mint == "BONK").unwrap();
        assert_eq!(bonk_trade.action, TradeAction::Buy);
    }

    #[test]
    fn below_min_trade_sol_skipped() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // Very small drift in SOL terms — portfolio is tiny
        let holdings = vec![make_holding("SOL", 0.6), make_holding("BONK", 0.4)];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = RebalanceConfig {
            min_trade_sol: 0.5, // higher min
            ..default_config()
        };

        let plan = generate_plan(&drift, &config);
        // Drift is 0.1 SOL overweight/underweight — below 0.5 min
        assert!(plan.trades.is_empty());
    }

    #[test]
    fn above_max_slippage_skipped() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // Large drift
        let holdings = vec![make_holding("SOL", 80.0), make_holding("BONK", 20.0)];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = RebalanceConfig {
            max_slippage_bps: 10.0, // very low threshold
            ..default_config()
        };

        let plan = generate_plan(&drift, &config);
        // 30 SOL trade -> slippage = 5 + 60 = 65 bps > 10 bps limit
        assert!(plan.trades.is_empty());
        assert!(plan.skipped_reason.is_some());
    }

    #[test]
    fn multiple_tokens_sorted_by_size() {
        let targets = vec![
            make_target("A", 0.25, 0.05),
            make_target("B", 0.25, 0.05),
            make_target("C", 0.25, 0.05),
            make_target("D", 0.25, 0.05),
        ];
        // A is heavily overweight, C is heavily underweight
        let holdings = vec![
            make_holding("A", 10.0),
            make_holding("B", 5.0),
            make_holding("C", 1.0),
            make_holding("D", 4.0),
        ];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = default_config();

        let plan = generate_plan(&drift, &config);
        assert!(!plan.trades.is_empty());

        // Verify sells come before buys
        let first_sell_idx = plan
            .trades
            .iter()
            .position(|t| t.action == TradeAction::Sell);
        let first_buy_idx = plan
            .trades
            .iter()
            .position(|t| t.action == TradeAction::Buy);
        if let (Some(sell_idx), Some(buy_idx)) = (first_sell_idx, first_buy_idx) {
            assert!(sell_idx < buy_idx, "sells should come before buys");
        }

        // Verify sells are sorted largest first
        let sells: Vec<_> = plan
            .trades
            .iter()
            .filter(|t| t.action == TradeAction::Sell)
            .collect();
        for window in sells.windows(2) {
            assert!(window[0].amount_sol >= window[1].amount_sol);
        }
    }

    #[test]
    fn drift_after_estimate_decreases() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        let holdings = vec![make_holding("SOL", 8.0), make_holding("BONK", 2.0)];
        let drift = compute_drift(&holdings, &targets, 1000);
        let config = default_config();

        let plan = generate_plan(&drift, &config);
        assert!(plan.drift_after_estimate < plan.drift_before);
    }
}
