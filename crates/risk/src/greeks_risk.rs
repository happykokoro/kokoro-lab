use quant_core::options::{self, OptionType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct PortfolioGreeks {
    pub net_delta: f64,
    pub net_gamma: f64,
    pub net_vega: f64,
    pub net_theta: f64,
    pub net_rho: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionPosition {
    pub spot: f64,
    pub strike: f64,
    pub time_to_expiry: f64,
    pub risk_free_rate: f64,
    pub volatility: f64,
    pub option_type: OptionType,
    pub quantity: f64,
}

/// Aggregate Greeks across a portfolio of option positions.
pub fn aggregate_greeks(positions: &[OptionPosition]) -> PortfolioGreeks {
    let mut net_delta = 0.0;
    let mut net_gamma = 0.0;
    let mut net_vega = 0.0;
    let mut net_theta = 0.0;
    let mut net_rho = 0.0;

    for pos in positions {
        let g = options::greeks(
            pos.spot,
            pos.strike,
            pos.time_to_expiry,
            pos.risk_free_rate,
            pos.volatility,
            pos.option_type,
        );
        net_delta += g.delta * pos.quantity;
        net_gamma += g.gamma * pos.quantity;
        net_vega += g.vega * pos.quantity;
        net_theta += g.theta * pos.quantity;
        net_rho += g.rho * pos.quantity;
    }

    PortfolioGreeks {
        net_delta,
        net_gamma,
        net_vega,
        net_theta,
        net_rho,
    }
}

/// Stress test: compute P&L for each combination of spot shock and vol shock.
/// Returns Vec<(spot_shock, vol_shock, pnl)>.
pub fn stress_test(
    positions: &[OptionPosition],
    spot_shocks: &[f64],
    vol_shocks: &[f64],
) -> Vec<(f64, f64, f64)> {
    // Compute base portfolio value
    let base_value: f64 = positions
        .iter()
        .map(|pos| {
            options::black_scholes(
                pos.spot,
                pos.strike,
                pos.time_to_expiry,
                pos.risk_free_rate,
                pos.volatility,
                pos.option_type,
            ) * pos.quantity
        })
        .sum();

    let mut results = Vec::new();

    for &ds in spot_shocks {
        for &dv in vol_shocks {
            let shocked_value: f64 = positions
                .iter()
                .map(|pos| {
                    let new_spot = pos.spot * (1.0 + ds);
                    let new_vol = (pos.volatility + dv).max(0.01);
                    options::black_scholes(
                        new_spot,
                        pos.strike,
                        pos.time_to_expiry,
                        pos.risk_free_rate,
                        new_vol,
                        pos.option_type,
                    ) * pos.quantity
                })
                .sum();

            results.push((ds, dv, shocked_value - base_value));
        }
    }

    results
}

/// Cross-asset position for unified portfolio risk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossAssetPosition {
    pub asset_class: String, // "equity", "options", "crypto"
    pub symbol: String,
    pub quantity: f64,
    pub current_price: f64,
    pub option_position: Option<OptionPosition>,
}

/// Compute portfolio Greeks across equities and options.
/// Equities: delta = quantity (1 delta per share), all other Greeks = 0.
/// Options: use existing aggregate_greeks().
pub fn cross_asset_greeks(positions: &[CrossAssetPosition]) -> PortfolioGreeks {
    let mut net = PortfolioGreeks {
        net_delta: 0.0,
        net_gamma: 0.0,
        net_vega: 0.0,
        net_theta: 0.0,
        net_rho: 0.0,
    };

    for pos in positions {
        if let Some(opt) = &pos.option_position {
            let g = aggregate_greeks(std::slice::from_ref(opt));
            net.net_delta += g.net_delta;
            net.net_gamma += g.net_gamma;
            net.net_vega += g.net_vega;
            net.net_theta += g.net_theta;
            net.net_rho += g.net_rho;
        } else {
            // Equity: delta = quantity, no other Greeks
            net.net_delta += pos.quantity;
        }
    }

    net
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long_call() -> OptionPosition {
        OptionPosition {
            spot: 100.0,
            strike: 100.0,
            time_to_expiry: 1.0,
            risk_free_rate: 0.05,
            volatility: 0.2,
            option_type: OptionType::Call,
            quantity: 1.0,
        }
    }

    fn long_put() -> OptionPosition {
        OptionPosition {
            spot: 100.0,
            strike: 100.0,
            time_to_expiry: 1.0,
            risk_free_rate: 0.05,
            volatility: 0.2,
            option_type: OptionType::Put,
            quantity: 1.0,
        }
    }

    #[test]
    fn test_single_call_greeks() {
        let greeks = aggregate_greeks(&[long_call()]);
        assert!(
            greeks.net_delta > 0.0,
            "Long call should have positive delta"
        );
        assert!(
            greeks.net_gamma > 0.0,
            "Long call should have positive gamma"
        );
        assert!(greeks.net_vega > 0.0, "Long call should have positive vega");
    }

    #[test]
    fn test_delta_neutral_portfolio() {
        // Long call + long put at same strike/expiry: net delta = 2*N(d1) - 1
        // With r=0.05, d1 > 0 so net delta is slightly positive (~0.27).
        // For true delta-neutrality we'd short delta * 100 shares.
        // Here we just verify the straddle has small |delta| relative to each leg.
        let positions = vec![long_call(), long_put()];
        let greeks = aggregate_greeks(&positions);
        let call_only = aggregate_greeks(&[long_call()]);
        assert!(
            greeks.net_delta.abs() < call_only.net_delta,
            "Straddle delta ({}) should be less than call delta ({})",
            greeks.net_delta,
            call_only.net_delta
        );
        // Gamma should be positive (both long options)
        assert!(
            greeks.net_gamma > 0.0,
            "Straddle should have positive gamma"
        );
    }

    #[test]
    fn test_quantity_scaling() {
        let single = aggregate_greeks(&[long_call()]);
        let mut double = long_call();
        double.quantity = 2.0;
        let doubled = aggregate_greeks(&[double]);
        assert!(
            (doubled.net_delta - 2.0 * single.net_delta).abs() < 1e-10,
            "Doubling quantity should double delta"
        );
    }

    #[test]
    fn test_stress_test_spot_up_call() {
        let positions = vec![long_call()];
        let results = stress_test(&positions, &[0.10], &[0.0]);
        assert_eq!(results.len(), 1);
        let (_ds, _dv, pnl) = results[0];
        assert!(
            pnl > 0.0,
            "Spot up should increase call value, got PnL={pnl}"
        );
    }

    #[test]
    fn test_stress_test_spot_down_put() {
        let positions = vec![long_put()];
        let results = stress_test(&positions, &[-0.10], &[0.0]);
        assert_eq!(results.len(), 1);
        let (_ds, _dv, pnl) = results[0];
        assert!(
            pnl > 0.0,
            "Spot down should increase put value, got PnL={pnl}"
        );
    }

    #[test]
    fn test_stress_test_vol_up_long_option() {
        let positions = vec![long_call()];
        let results = stress_test(&positions, &[0.0], &[0.05]);
        assert_eq!(results.len(), 1);
        let (_ds, _dv, pnl) = results[0];
        assert!(
            pnl > 0.0,
            "Vol up should increase long option value, got PnL={pnl}"
        );
    }

    #[test]
    fn test_stress_test_grid() {
        let positions = vec![long_call()];
        let spot_shocks = vec![-0.10, 0.0, 0.10];
        let vol_shocks = vec![-0.05, 0.0, 0.05];
        let results = stress_test(&positions, &spot_shocks, &vol_shocks);
        assert_eq!(results.len(), 9, "3x3 grid should produce 9 scenarios");
    }

    #[test]
    fn test_cross_asset_equity_only() {
        let positions = vec![
            CrossAssetPosition {
                asset_class: "equity".to_string(),
                symbol: "AAPL".to_string(),
                quantity: 100.0,
                current_price: 150.0,
                option_position: None,
            },
            CrossAssetPosition {
                asset_class: "equity".to_string(),
                symbol: "MSFT".to_string(),
                quantity: -50.0,
                current_price: 300.0,
                option_position: None,
            },
        ];
        let greeks = cross_asset_greeks(&positions);
        assert!(
            (greeks.net_delta - 50.0).abs() < 1e-10,
            "Net delta should be 100 - 50 = 50, got {}",
            greeks.net_delta
        );
        assert!(greeks.net_gamma.abs() < 1e-10, "Equity gamma should be 0");
        assert!(greeks.net_vega.abs() < 1e-10, "Equity vega should be 0");
        assert!(greeks.net_theta.abs() < 1e-10, "Equity theta should be 0");
        assert!(greeks.net_rho.abs() < 1e-10, "Equity rho should be 0");
    }

    #[test]
    fn test_cross_asset_mixed() {
        let positions = vec![
            CrossAssetPosition {
                asset_class: "equity".to_string(),
                symbol: "AAPL".to_string(),
                quantity: 100.0,
                current_price: 100.0,
                option_position: None,
            },
            CrossAssetPosition {
                asset_class: "options".to_string(),
                symbol: "AAPL 100C".to_string(),
                quantity: 0.0,
                current_price: 0.0,
                option_position: Some(long_call()),
            },
        ];
        let greeks = cross_asset_greeks(&positions);
        let call_greeks = aggregate_greeks(&[long_call()]);
        // Net delta = 100 (equity) + call delta
        let expected_delta = 100.0 + call_greeks.net_delta;
        assert!(
            (greeks.net_delta - expected_delta).abs() < 1e-10,
            "Mixed delta should be equity + option, got {} expected {}",
            greeks.net_delta,
            expected_delta
        );
        // Gamma/Vega come only from the option
        assert!(
            (greeks.net_gamma - call_greeks.net_gamma).abs() < 1e-10,
            "Gamma should come from option only"
        );
        assert!(
            (greeks.net_vega - call_greeks.net_vega).abs() < 1e-10,
            "Vega should come from option only"
        );
    }

    #[test]
    fn test_cross_asset_empty() {
        let greeks = cross_asset_greeks(&[]);
        assert!(greeks.net_delta.abs() < 1e-10);
        assert!(greeks.net_gamma.abs() < 1e-10);
        assert!(greeks.net_vega.abs() < 1e-10);
        assert!(greeks.net_theta.abs() < 1e-10);
        assert!(greeks.net_rho.abs() < 1e-10);
    }
}
