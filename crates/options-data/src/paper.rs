use chrono::Utc;
use quant_core::options::{black_scholes, greeks, implied_vol, OptionType};

use crate::types::{ExpirationSlice, OptionContract, OptionsChain, OptionsDataConfig};

/// Generate a synthetic options chain using Black-Scholes pricing.
/// Used in paper/offline mode when no live data source is available.
pub fn generate_synthetic_chain(
    symbol: &str,
    underlying_price: f64,
    iv_base: f64,
    config: &OptionsDataConfig,
) -> OptionsChain {
    let now = Utc::now();
    let expirations: Vec<ExpirationSlice> = config
        .dte_targets
        .iter()
        .map(|&dte_days| {
            let dte = dte_days as f64;
            let t = dte / 365.0;
            // Simple vol term structure: shorter expirations get a small IV premium
            let iv = iv_base * (1.0 + 0.05 * (30.0 / dte).min(2.0));

            let expiration = (now + chrono::Duration::days(dte_days as i64))
                .format("%Y-%m-%d")
                .to_string();

            let calls = build_contracts(
                underlying_price,
                t,
                config.risk_free_rate,
                iv,
                OptionType::Call,
                &expiration,
            );
            let puts = build_contracts(
                underlying_price,
                t,
                config.risk_free_rate,
                iv,
                OptionType::Put,
                &expiration,
            );

            // Compute ATM IV: recover IV from the ATM call price using NR solver
            let atm_call_price = black_scholes(
                underlying_price,
                underlying_price,
                t,
                config.risk_free_rate,
                iv,
                OptionType::Call,
            );
            let atm_iv = implied_vol(
                underlying_price,
                underlying_price,
                t,
                config.risk_free_rate,
                atm_call_price,
                OptionType::Call,
                50,
                1e-6,
            )
            .unwrap_or(iv);

            // 25-delta skew: call25d_iv - put25d_iv
            // Approximate 25-delta strikes: call at ~110% spot, put at ~90% spot
            let call_25d_strike = underlying_price * 1.10;
            let put_25d_strike = underlying_price * 0.90;

            let call_25d_price = black_scholes(
                underlying_price,
                call_25d_strike,
                t,
                config.risk_free_rate,
                iv * 0.95,
                OptionType::Call,
            );
            let put_25d_price = black_scholes(
                underlying_price,
                put_25d_strike,
                t,
                config.risk_free_rate,
                iv * 1.05,
                OptionType::Put,
            );

            let call_25d_iv = implied_vol(
                underlying_price,
                call_25d_strike,
                t,
                config.risk_free_rate,
                call_25d_price,
                OptionType::Call,
                50,
                1e-6,
            )
            .unwrap_or(iv * 0.95);
            let put_25d_iv = implied_vol(
                underlying_price,
                put_25d_strike,
                t,
                config.risk_free_rate,
                put_25d_price,
                OptionType::Put,
                50,
                1e-6,
            )
            .unwrap_or(iv * 1.05);

            let skew_25d = call_25d_iv - put_25d_iv;

            ExpirationSlice {
                expiration,
                dte,
                calls,
                puts,
                atm_iv,
                skew_25d,
            }
        })
        .collect();

    OptionsChain {
        underlying: symbol.to_string(),
        underlying_price,
        timestamp: now.to_rfc3339(),
        expirations,
    }
}

fn build_contracts(
    spot: f64,
    t: f64,
    r: f64,
    iv: f64,
    option_type: OptionType,
    expiration: &str,
) -> Vec<OptionContract> {
    // Generate strikes at ±5%, ±10%, ±15%, ±20% from ATM
    let moneyness = [-0.20, -0.15, -0.10, -0.05, 0.0, 0.05, 0.10, 0.15, 0.20];

    moneyness
        .iter()
        .filter_map(|&m| {
            let strike = (spot * (1.0 + m) / 5.0).round() * 5.0; // round to $5 increments
            if strike <= 0.0 || t <= 0.0 {
                return None;
            }

            // Skew: OTM puts have higher IV, OTM calls have lower IV
            let iv_adjusted = match option_type {
                OptionType::Put => iv * (1.0 - m * 0.3), // higher IV for lower strikes
                OptionType::Call => iv * (1.0 + m * 0.1), // mild smile for calls
            };
            let iv_adjusted = iv_adjusted.max(0.01);

            let g = greeks(spot, strike, t, r, iv_adjusted, option_type);
            let mid = g.price.max(0.01);
            let spread = (mid * 0.02).max(0.05); // 2% bid-ask spread, min $0.05

            Some(OptionContract {
                strike,
                expiration: expiration.to_string(),
                bid: (mid - spread / 2.0).max(0.01),
                ask: mid + spread / 2.0,
                last: mid,
                volume: 0,
                open_interest: 0,
                implied_vol: iv_adjusted,
                delta: g.delta,
                gamma: g.gamma,
                theta: g.theta,
                vega: g.vega,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> OptionsDataConfig {
        OptionsDataConfig {
            symbols: vec!["SPY".to_string()],
            risk_free_rate: 0.05,
            dte_targets: vec![7, 30],
            poll_interval_secs: 60,
        }
    }

    #[test]
    fn test_generate_chain_has_expirations() {
        let chain = generate_synthetic_chain("SPY", 500.0, 0.18, &default_config());
        assert_eq!(chain.underlying, "SPY");
        assert_eq!(chain.expirations.len(), 2);
    }

    #[test]
    fn test_expirations_have_contracts() {
        let chain = generate_synthetic_chain("SPY", 500.0, 0.18, &default_config());
        for exp in &chain.expirations {
            assert!(!exp.calls.is_empty(), "calls should not be empty");
            assert!(!exp.puts.is_empty(), "puts should not be empty");
        }
    }

    #[test]
    fn test_atm_iv_near_base() {
        let chain = generate_synthetic_chain("SPY", 500.0, 0.20, &default_config());
        let exp30 = chain
            .expirations
            .iter()
            .find(|e| e.dte as u32 == 30)
            .unwrap();
        // ATM IV should be close to base IV (allow some term structure adjustment)
        assert!(
            exp30.atm_iv > 0.15 && exp30.atm_iv < 0.30,
            "ATM IV: {}",
            exp30.atm_iv
        );
    }

    #[test]
    fn test_call_delta_range() {
        let chain = generate_synthetic_chain("SPY", 500.0, 0.20, &default_config());
        let exp = &chain.expirations[0];
        for c in &exp.calls {
            assert!(
                c.delta >= 0.0 && c.delta <= 1.0,
                "call delta out of range: {}",
                c.delta
            );
        }
    }

    #[test]
    fn test_put_delta_range() {
        let chain = generate_synthetic_chain("SPY", 500.0, 0.20, &default_config());
        let exp = &chain.expirations[0];
        for p in &exp.puts {
            assert!(
                p.delta >= -1.0 && p.delta <= 0.0,
                "put delta out of range: {}",
                p.delta
            );
        }
    }
}
