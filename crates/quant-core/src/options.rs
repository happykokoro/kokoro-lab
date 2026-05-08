use crate::types::McOptionResult;
use rand::Rng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use statrs::distribution::{ContinuousCDF, Normal};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum OptionType {
    Call,
    Put,
}

#[derive(Debug, Clone)]
pub struct OptionPricing {
    pub price: f64,
    pub delta: f64,
    pub gamma: f64,
    pub theta: f64,
    pub vega: f64,
    pub rho: f64,
}

fn d1(s: f64, k: f64, t: f64, r: f64, sigma: f64) -> f64 {
    ((s / k).ln() + (r + 0.5 * sigma * sigma) * t) / (sigma * t.sqrt())
}

fn d2(s: f64, k: f64, t: f64, r: f64, sigma: f64) -> f64 {
    d1(s, k, t, r, sigma) - sigma * t.sqrt()
}

/// Standard Black-Scholes price for a European option.
pub fn black_scholes(s: f64, k: f64, t: f64, r: f64, sigma: f64, option_type: OptionType) -> f64 {
    let n = Normal::new(0.0, 1.0).unwrap();
    let d1_val = d1(s, k, t, r, sigma);
    let d2_val = d2(s, k, t, r, sigma);
    let df = (-r * t).exp();

    match option_type {
        OptionType::Call => s * n.cdf(d1_val) - k * df * n.cdf(d2_val),
        OptionType::Put => k * df * n.cdf(-d2_val) - s * n.cdf(-d1_val),
    }
}

/// Compute all analytical Greeks for a European option.
pub fn greeks(
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    sigma: f64,
    option_type: OptionType,
) -> OptionPricing {
    let n = Normal::new(0.0, 1.0).unwrap();
    let d1_val = d1(s, k, t, r, sigma);
    let d2_val = d2(s, k, t, r, sigma);
    let df = (-r * t).exp();
    let sqrt_t = t.sqrt();

    // n(d1) = standard normal PDF at d1
    let nd1_pdf = (-0.5 * d1_val * d1_val).exp() / (2.0 * std::f64::consts::PI).sqrt();

    let price = match option_type {
        OptionType::Call => s * n.cdf(d1_val) - k * df * n.cdf(d2_val),
        OptionType::Put => k * df * n.cdf(-d2_val) - s * n.cdf(-d1_val),
    };

    let delta = match option_type {
        OptionType::Call => n.cdf(d1_val),
        OptionType::Put => n.cdf(d1_val) - 1.0,
    };

    // Gamma is the same for calls and puts
    let gamma = nd1_pdf / (s * sigma * sqrt_t);

    let theta = match option_type {
        OptionType::Call => -(s * nd1_pdf * sigma) / (2.0 * sqrt_t) - r * k * df * n.cdf(d2_val),
        OptionType::Put => -(s * nd1_pdf * sigma) / (2.0 * sqrt_t) + r * k * df * n.cdf(-d2_val),
    };

    // Vega is the same for calls and puts (per 1 unit change in sigma)
    let vega = s * sqrt_t * nd1_pdf;

    let rho = match option_type {
        OptionType::Call => k * t * df * n.cdf(d2_val),
        OptionType::Put => -k * t * df * n.cdf(-d2_val),
    };

    OptionPricing {
        price,
        delta,
        gamma,
        theta,
        vega,
        rho,
    }
}

/// Newton-Raphson implied volatility solver.
/// Returns `None` if convergence fails within `max_iterations`.
#[allow(clippy::too_many_arguments)]
pub fn implied_vol(
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    market_price: f64,
    option_type: OptionType,
    max_iterations: usize,
    tolerance: f64,
) -> Option<f64> {
    let mut sigma = 0.2; // initial guess

    for _ in 0..max_iterations {
        let g = greeks(s, k, t, r, sigma, option_type);
        let diff = g.price - market_price;

        if diff.abs() < tolerance {
            return Some(sigma);
        }

        // vega is dPrice/dSigma
        if g.vega.abs() < 1e-15 {
            return None;
        }

        sigma -= diff / g.vega;

        // Keep sigma positive
        if sigma <= 0.0 {
            sigma = 0.001;
        }
    }

    None
}

/// Cox-Ross-Rubinstein binomial tree model for European options.
#[cfg(feature = "binomial")]
pub fn binomial_tree(
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    sigma: f64,
    option_type: OptionType,
    steps: usize,
) -> f64 {
    let dt = t / steps as f64;
    let u = (sigma * dt.sqrt()).exp();
    let d = 1.0 / u;
    let p = (((r * dt).exp()) - d) / (u - d);
    let df = (-r * dt).exp();

    // Terminal payoffs
    let mut prices: Vec<f64> = (0..=steps)
        .map(|i| {
            let spot = s * u.powi(i as i32) * d.powi((steps - i) as i32);
            match option_type {
                OptionType::Call => (spot - k).max(0.0),
                OptionType::Put => (k - spot).max(0.0),
            }
        })
        .collect();

    // Backward induction
    for step in (0..steps).rev() {
        for i in 0..=step {
            prices[i] = df * (p * prices[i + 1] + (1.0 - p) * prices[i]);
        }
    }

    prices[0]
}

#[allow(clippy::too_many_arguments)]
pub fn mc_option_price(
    s: f64,
    k: f64,
    t: f64,
    r: f64,
    sigma: f64,
    option_type: OptionType,
    num_sims: usize,
    seed: Option<u64>,
) -> McOptionResult {
    let mut rng = match seed {
        Some(s) => rand::rngs::StdRng::seed_from_u64(s),
        None => rand::rngs::StdRng::from_entropy(),
    };

    let drift = (r - 0.5 * sigma * sigma) * t;
    let diffusion = sigma * t.sqrt();
    let discount = (-r * t).exp();

    let mut payoffs = Vec::with_capacity(num_sims);
    for _ in 0..num_sims {
        // Box-Muller for N(0,1)
        let u1: f64 = rng.gen::<f64>().max(1e-15);
        let u2: f64 = rng.gen::<f64>();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();

        let s_t = s * (drift + diffusion * z).exp();
        let payoff = match option_type {
            OptionType::Call => (s_t - k).max(0.0),
            OptionType::Put => (k - s_t).max(0.0),
        };
        payoffs.push(payoff);
    }

    let n = num_sims as f64;
    let discounted: Vec<f64> = payoffs.iter().map(|&p| discount * p).collect();
    let price = discounted.iter().sum::<f64>() / n;
    let variance = discounted.iter().map(|&d| (d - price).powi(2)).sum::<f64>() / (n - 1.0);
    let std_error = variance.sqrt() / n.sqrt();
    let ci_95 = (price - 1.96 * std_error, price + 1.96 * std_error);
    let bs_price = black_scholes(s, k, t, r, sigma, option_type);

    McOptionResult {
        price,
        std_error,
        ci_95,
        bs_price,
        num_sims,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bs_atm_call_known_value() {
        // ATM call: s=100, k=100, t=1, r=0.05, sigma=0.2
        // Expected ~10.45
        let price = black_scholes(100.0, 100.0, 1.0, 0.05, 0.2, OptionType::Call);
        assert!(
            (price - 10.45).abs() < 0.1,
            "ATM call should be ~10.45, got {price}"
        );
    }

    #[test]
    fn test_put_call_parity() {
        let s = 100.0;
        let k = 100.0;
        let t = 1.0;
        let r = 0.05;
        let sigma = 0.2;

        let call = black_scholes(s, k, t, r, sigma, OptionType::Call);
        let put = black_scholes(s, k, t, r, sigma, OptionType::Put);

        // Put-call parity: C - P = S - K*exp(-rT)
        let lhs = call - put;
        let rhs = s - k * (-r * t).exp();

        assert!(
            (lhs - rhs).abs() < 1e-10,
            "Put-call parity violated: C-P={lhs}, S-Ke^(-rT)={rhs}"
        );
    }

    #[test]
    fn test_implied_vol_recovery() {
        let s = 100.0;
        let k = 100.0;
        let t = 1.0;
        let r = 0.05;
        let true_sigma = 0.3;

        let market_price = black_scholes(s, k, t, r, true_sigma, OptionType::Call);
        let recovered = implied_vol(s, k, t, r, market_price, OptionType::Call, 100, 1e-8);

        assert!(recovered.is_some(), "IV solver should converge");
        let iv = recovered.unwrap();
        assert!(
            (iv - true_sigma).abs() < 1e-6,
            "Recovered IV {iv} should match true sigma {true_sigma}"
        );
    }

    #[test]
    fn test_greeks_signs_atm() {
        let call = greeks(100.0, 100.0, 1.0, 0.05, 0.2, OptionType::Call);
        let put = greeks(100.0, 100.0, 1.0, 0.05, 0.2, OptionType::Put);

        // Delta: call positive (0,1), put negative (-1,0)
        assert!(
            call.delta > 0.0 && call.delta < 1.0,
            "Call delta: {}",
            call.delta
        );
        assert!(
            put.delta < 0.0 && put.delta > -1.0,
            "Put delta: {}",
            put.delta
        );
        // Gamma: positive and equal for call/put
        assert!(call.gamma > 0.0 && put.gamma > 0.0);
        assert!((call.gamma - put.gamma).abs() < 1e-10);
        // Vega: positive
        assert!(call.vega > 0.0, "Vega: {}", call.vega);
        // Rho: call positive, put negative
        assert!(call.rho > 0.0 && put.rho < 0.0);
        // Theta: call negative (time decay)
        assert!(call.theta < 0.0, "Call theta: {}", call.theta);
    }

    #[cfg(feature = "binomial")]
    #[test]
    fn test_binomial_converges_to_bs() {
        let s = 100.0;
        let k = 100.0;
        let t = 1.0;
        let r = 0.05;
        let sigma = 0.2;

        let bs_price = black_scholes(s, k, t, r, sigma, OptionType::Call);
        let bin_price = binomial_tree(s, k, t, r, sigma, OptionType::Call, 500);

        assert!(
            (bs_price - bin_price).abs() < 0.5,
            "Binomial ({bin_price}) should converge to BS ({bs_price})"
        );
    }

    #[test]
    fn test_mc_call_within_ci_of_bs() {
        let s = 100.0;
        let k = 100.0;
        let t = 1.0;
        let r = 0.05;
        let sigma = 0.2;

        let result = mc_option_price(s, k, t, r, sigma, OptionType::Call, 100_000, Some(42));
        assert!(
            result.bs_price >= result.ci_95.0 && result.bs_price <= result.ci_95.1,
            "BS price {} should be within MC CI ({}, {})",
            result.bs_price,
            result.ci_95.0,
            result.ci_95.1
        );
        assert_eq!(result.num_sims, 100_000);
    }

    #[test]
    fn test_mc_put_within_ci_of_bs() {
        let s = 100.0;
        let k = 105.0;
        let t = 0.5;
        let r = 0.03;
        let sigma = 0.25;

        let result = mc_option_price(s, k, t, r, sigma, OptionType::Put, 100_000, Some(99));
        assert!(
            result.bs_price >= result.ci_95.0 && result.bs_price <= result.ci_95.1,
            "BS price {} should be within MC CI ({}, {})",
            result.bs_price,
            result.ci_95.0,
            result.ci_95.1
        );
    }

    #[test]
    fn test_mc_std_error_decreases_with_sims() {
        let s = 100.0;
        let k = 100.0;
        let t = 1.0;
        let r = 0.05;
        let sigma = 0.2;

        let small = mc_option_price(s, k, t, r, sigma, OptionType::Call, 1_000, Some(42));
        let large = mc_option_price(s, k, t, r, sigma, OptionType::Call, 100_000, Some(42));

        assert!(
            large.std_error < small.std_error,
            "More sims should reduce std_error: {} vs {}",
            large.std_error,
            small.std_error
        );
    }
}
