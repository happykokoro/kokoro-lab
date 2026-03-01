use crate::types::*;

/// Compute drift analysis from current holdings vs allocation targets
pub fn compute_drift(
    holdings: &[CurrentHolding],
    targets: &[AllocationTarget],
    timestamp: i64,
) -> DriftAnalysis {
    let total_sol: f64 = holdings.iter().map(|h| h.value_sol).sum();

    if total_sol <= 0.0 {
        return DriftAnalysis {
            entries: vec![],
            total_portfolio_sol: 0.0,
            max_drift_pct: 0.0,
            mean_drift_pct: 0.0,
            needs_rebalance: false,
            timestamp,
        };
    }

    let mut entries = Vec::new();
    let mut max_drift: f64 = 0.0;
    let mut drift_sum: f64 = 0.0;
    let mut needs_rebalance = false;

    for target in targets {
        let holding = holdings.iter().find(|h| h.token_mint == target.token_mint);
        let current_value = holding.map(|h| h.value_sol).unwrap_or(0.0);
        let current_pct = current_value / total_sol;
        let drift = current_pct - target.target_pct;
        let exceeds = drift.abs() > target.band_pct;

        if exceeds {
            needs_rebalance = true;
        }

        max_drift = max_drift.max(drift.abs());
        drift_sum += drift.abs();

        entries.push(DriftEntry {
            token_mint: target.token_mint.clone(),
            token_symbol: target
                .symbol
                .clone()
                .or_else(|| holding.and_then(|h| h.token_symbol.clone())),
            target_pct: target.target_pct,
            current_pct,
            drift_pct: drift,
            sol_over_under: drift * total_sol,
            exceeds_band: exceeds,
        });
    }

    // Check for holdings not in targets (untracked tokens)
    for holding in holdings {
        if !targets.iter().any(|t| t.token_mint == holding.token_mint) {
            let current_pct = holding.value_sol / total_sol;
            entries.push(DriftEntry {
                token_mint: holding.token_mint.clone(),
                token_symbol: holding.token_symbol.clone(),
                target_pct: 0.0,
                current_pct,
                drift_pct: current_pct, // fully overweight (no target)
                sol_over_under: holding.value_sol,
                exceeds_band: true, // any untracked holding exceeds band
            });
            max_drift = max_drift.max(current_pct);
            drift_sum += current_pct;
            needs_rebalance = true;
        }
    }

    let entry_count = entries.len().max(1) as f64;

    DriftAnalysis {
        entries,
        total_portfolio_sol: total_sol,
        max_drift_pct: max_drift,
        mean_drift_pct: drift_sum / entry_count,
        needs_rebalance,
        timestamp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn empty_portfolio_no_drift() {
        let result = compute_drift(&[], &[], 1000);
        assert_eq!(result.entries.len(), 0);
        assert_eq!(result.total_portfolio_sol, 0.0);
        assert!(!result.needs_rebalance);
        assert_eq!(result.max_drift_pct, 0.0);
        assert_eq!(result.mean_drift_pct, 0.0);
    }

    #[test]
    fn perfect_allocation_no_rebalance() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        let holdings = vec![make_holding("SOL", 5.0), make_holding("BONK", 5.0)];

        let result = compute_drift(&holdings, &targets, 1000);
        assert!(!result.needs_rebalance);
        assert!((result.max_drift_pct).abs() < 1e-9);
        assert_eq!(result.total_portfolio_sol, 10.0);
        assert_eq!(result.entries.len(), 2);
        for entry in &result.entries {
            assert!(!entry.exceeds_band);
            assert!((entry.drift_pct).abs() < 1e-9);
        }
    }

    #[test]
    fn single_token_overweight_needs_rebalance() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // SOL is 80% of portfolio, BONK is 20%
        let holdings = vec![make_holding("SOL", 8.0), make_holding("BONK", 2.0)];

        let result = compute_drift(&holdings, &targets, 1000);
        assert!(result.needs_rebalance);
        assert!(result.max_drift_pct > 0.05); // drift exceeds band

        let sol_entry = result
            .entries
            .iter()
            .find(|e| e.token_mint == "SOL")
            .unwrap();
        assert!(sol_entry.drift_pct > 0.0); // overweight
        assert!(sol_entry.exceeds_band);
        assert!(sol_entry.sol_over_under > 0.0);

        let bonk_entry = result
            .entries
            .iter()
            .find(|e| e.token_mint == "BONK")
            .unwrap();
        assert!(bonk_entry.drift_pct < 0.0); // underweight
        assert!(bonk_entry.exceeds_band);
    }

    #[test]
    fn untracked_holding_flagged_as_overweight() {
        let targets = vec![make_target("SOL", 1.0, 0.05)];
        let holdings = vec![
            make_holding("SOL", 8.0),
            make_holding("UNKNOWN", 2.0), // not in targets
        ];

        let result = compute_drift(&holdings, &targets, 1000);
        assert!(result.needs_rebalance);

        let unknown_entry = result
            .entries
            .iter()
            .find(|e| e.token_mint == "UNKNOWN")
            .unwrap();
        assert_eq!(unknown_entry.target_pct, 0.0);
        assert!(unknown_entry.exceeds_band);
        assert!(unknown_entry.drift_pct > 0.0);
        assert!((unknown_entry.current_pct - 0.2).abs() < 1e-9);
    }

    #[test]
    fn zero_total_returns_empty_result() {
        let targets = vec![make_target("SOL", 0.50, 0.05)];
        let holdings = vec![make_holding("SOL", 0.0)];

        let result = compute_drift(&holdings, &targets, 1000);
        assert_eq!(result.entries.len(), 0);
        assert_eq!(result.total_portfolio_sol, 0.0);
        assert!(!result.needs_rebalance);
    }

    #[test]
    fn within_band_no_rebalance() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // Slight drift: SOL at 52%, BONK at 48% — within 5% band
        let holdings = vec![make_holding("SOL", 5.2), make_holding("BONK", 4.8)];

        let result = compute_drift(&holdings, &targets, 1000);
        assert!(!result.needs_rebalance);
        for entry in &result.entries {
            assert!(!entry.exceeds_band);
        }
    }

    #[test]
    fn missing_holding_creates_underweight_entry() {
        let targets = vec![
            make_target("SOL", 0.50, 0.05),
            make_target("BONK", 0.50, 0.05),
        ];
        // Only SOL exists, BONK missing entirely
        let holdings = vec![make_holding("SOL", 10.0)];

        let result = compute_drift(&holdings, &targets, 1000);
        assert!(result.needs_rebalance);

        let bonk_entry = result
            .entries
            .iter()
            .find(|e| e.token_mint == "BONK")
            .unwrap();
        assert_eq!(bonk_entry.current_pct, 0.0);
        assert!((bonk_entry.drift_pct - (-0.5)).abs() < 1e-9);
        assert!(bonk_entry.exceeds_band);
    }
}
