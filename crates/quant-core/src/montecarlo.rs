use crate::types::{GbmResult, SimulationResult};
use rand::Rng;
use rand::SeedableRng;

/// Simple binary outcome MC simulation
pub fn simulate_binary(prob: f64, num_paths: usize, seed: Option<u64>) -> SimulationResult {
    let mut rng = make_rng(seed);
    let outcomes: Vec<f64> = (0..num_paths)
        .map(|_| if rng.gen::<f64>() < prob { 1.0 } else { 0.0 })
        .collect();
    compute_stats(&outcomes)
}

/// Importance sampling — sample from proposal distribution, reweight by p/q
pub fn importance_sample(
    target_prob: f64,
    proposal_prob: f64,
    num_paths: usize,
    seed: Option<u64>,
) -> SimulationResult {
    let mut rng = make_rng(seed);

    let outcomes: Vec<f64> = (0..num_paths)
        .map(|_| {
            let sample = if rng.gen::<f64>() < proposal_prob {
                1.0
            } else {
                0.0
            };
            // Importance weight: P(x|target) / P(x|proposal)
            let weight = if sample == 1.0 {
                target_prob / proposal_prob
            } else {
                (1.0 - target_prob) / (1.0 - proposal_prob)
            };
            sample * weight
        })
        .collect();

    compute_stats(&outcomes)
}

/// Antithetic variates — use (U, 1-U) pairs for variance reduction
pub fn antithetic_simulate(prob: f64, num_paths: usize, seed: Option<u64>) -> SimulationResult {
    let mut rng = make_rng(seed);
    let half = num_paths / 2;

    let mut outcomes = Vec::with_capacity(num_paths);
    for _ in 0..half {
        let u = rng.gen::<f64>();
        // Original sample
        outcomes.push(if u < prob { 1.0 } else { 0.0 });
        // Antithetic sample using 1-U
        outcomes.push(if (1.0 - u) < prob { 1.0 } else { 0.0 });
    }
    // Handle odd num_paths
    if num_paths % 2 == 1 {
        let u = rng.gen::<f64>();
        outcomes.push(if u < prob { 1.0 } else { 0.0 });
    }

    compute_stats(&outcomes)
}

/// Stratified sampling — divide [0,1] into strata, sample within each
pub fn stratified_simulate(
    prob: f64,
    num_strata: usize,
    samples_per_stratum: usize,
    seed: Option<u64>,
) -> SimulationResult {
    let mut rng = make_rng(seed);
    let mut outcomes = Vec::with_capacity(num_strata * samples_per_stratum);

    for stratum in 0..num_strata {
        let lo = stratum as f64 / num_strata as f64;
        let hi = (stratum + 1) as f64 / num_strata as f64;

        for _ in 0..samples_per_stratum {
            let u = lo + rng.gen::<f64>() * (hi - lo);
            outcomes.push(if u < prob { 1.0 } else { 0.0 });
        }
    }

    compute_stats(&outcomes)
}

/// Control variate — use known E[Z] to reduce variance of E[X]
/// Uses the uniform U as control variate with known mean 0.5
pub fn control_variate_simulate(
    prob: f64,
    num_paths: usize,
    seed: Option<u64>,
) -> SimulationResult {
    let mut rng = make_rng(seed);

    let mut xs = Vec::with_capacity(num_paths);
    let mut zs = Vec::with_capacity(num_paths);

    for _ in 0..num_paths {
        let u = rng.gen::<f64>();
        let x = if u < prob { 1.0 } else { 0.0 };
        xs.push(x);
        zs.push(u); // control variate: U ~ Uniform(0,1), E[U] = 0.5
    }

    let n = num_paths as f64;
    let x_mean = xs.iter().sum::<f64>() / n;
    let z_mean = zs.iter().sum::<f64>() / n;

    // Estimate optimal c = -Cov(X,Z) / Var(Z)
    let mut cov_xz = 0.0;
    let mut var_z = 0.0;
    for i in 0..num_paths {
        cov_xz += (xs[i] - x_mean) * (zs[i] - z_mean);
        var_z += (zs[i] - z_mean).powi(2);
    }

    let c = if var_z > 1e-15 { -cov_xz / var_z } else { 0.0 };

    // Adjusted samples: Y_i = X_i + c * (Z_i - E[Z])
    let adjusted: Vec<f64> = xs
        .iter()
        .zip(zs.iter())
        .map(|(&x, &z)| x + c * (z - 0.5))
        .collect();

    compute_stats(&adjusted)
}

fn make_rng(seed: Option<u64>) -> rand::rngs::StdRng {
    match seed {
        Some(s) => rand::rngs::StdRng::seed_from_u64(s),
        None => rand::rngs::StdRng::from_entropy(),
    }
}

fn compute_stats(samples: &[f64]) -> SimulationResult {
    let n = samples.len() as f64;
    let mean = samples.iter().sum::<f64>() / n;
    let variance = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let std_dev = variance.sqrt();
    let z = 1.96; // 95% CI
    SimulationResult {
        mean,
        std_dev,
        confidence_interval: (mean - z * std_dev / n.sqrt(), mean + z * std_dev / n.sqrt()),
        percentiles: vec![
            (0.05, percentile(samples, 0.05)),
            (0.5, percentile(samples, 0.5)),
            (0.95, percentile(samples, 0.95)),
        ],
        num_paths: samples.len(),
    }
}

fn percentile(samples: &[f64], p: f64) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((sorted.len() as f64 - 1.0) * p) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[allow(clippy::too_many_arguments)]
pub fn gbm_simulate(
    s0: f64,
    mu: f64,
    sigma: f64,
    t: f64,
    num_paths: usize,
    num_steps: usize,
    seed: Option<u64>,
    return_paths: bool,
) -> GbmResult {
    let mut rng = make_rng(seed);
    let dt = t / num_steps as f64;
    let drift = (mu - 0.5 * sigma * sigma) * dt;
    let diffusion = sigma * dt.sqrt();

    let mut terminal_prices = Vec::with_capacity(num_paths);
    let max_stored = num_paths.min(100);
    let mut paths: Vec<Vec<f64>> = if return_paths {
        Vec::with_capacity(max_stored)
    } else {
        Vec::new()
    };

    for i in 0..num_paths {
        let mut s = s0;
        let store_path = return_paths && i < max_stored;
        let mut path = if store_path {
            let mut p = Vec::with_capacity(num_steps + 1);
            p.push(s);
            p
        } else {
            Vec::new()
        };

        for _ in 0..num_steps {
            // Box-Muller for N(0,1)
            let u1: f64 = rng.gen::<f64>().max(1e-15);
            let u2: f64 = rng.gen::<f64>();
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
            s *= (drift + diffusion * z).exp();
            if store_path {
                path.push(s);
            }
        }

        terminal_prices.push(s);
        if store_path {
            paths.push(path);
        }
    }

    let stats = compute_gbm_stats(&terminal_prices);

    GbmResult {
        terminal_prices,
        stats,
        paths: if return_paths { Some(paths) } else { None },
    }
}

fn compute_gbm_stats(samples: &[f64]) -> SimulationResult {
    let n = samples.len() as f64;
    let mean = samples.iter().sum::<f64>() / n;
    let variance = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let std_dev = variance.sqrt();
    let z = 1.96;
    SimulationResult {
        mean,
        std_dev,
        confidence_interval: (mean - z * std_dev / n.sqrt(), mean + z * std_dev / n.sqrt()),
        percentiles: vec![
            (0.05, percentile(samples, 0.05)),
            (0.25, percentile(samples, 0.25)),
            (0.50, percentile(samples, 0.50)),
            (0.75, percentile(samples, 0.75)),
            (0.95, percentile(samples, 0.95)),
        ],
        num_paths: samples.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simulate_binary() {
        // Mean converges to true probability
        let result = simulate_binary(0.7, 10_000, Some(42));
        assert!(
            (result.mean - 0.7).abs() < 0.05,
            "Mean {} should be near 0.7",
            result.mean
        );
        assert_eq!(result.num_paths, 10_000);

        // Confidence interval brackets the mean
        let result2 = simulate_binary(0.5, 10_000, Some(123));
        let (lo, hi) = result2.confidence_interval;
        assert!(lo < result2.mean && result2.mean < hi);
        assert!(lo > 0.0 && hi < 1.0);

        // Deterministic with same seed
        let r1 = simulate_binary(0.5, 1000, Some(42));
        let r2 = simulate_binary(0.5, 1000, Some(42));
        assert!((r1.mean - r2.mean).abs() < 1e-15);
    }

    #[test]
    fn test_importance_sampling_unbiased() {
        let result = importance_sample(0.1, 0.3, 50_000, Some(99));
        assert!(
            (result.mean - 0.1).abs() < 0.05,
            "IS mean {} should be near 0.1",
            result.mean
        );
    }

    #[test]
    fn test_antithetic_variance_reduction() {
        let plain = simulate_binary(0.5, 10_000, Some(42));
        let anti = antithetic_simulate(0.5, 10_000, Some(42));
        // Antithetic should have lower or comparable std_dev
        // Not guaranteed for every seed, but directionally correct
        assert!(
            anti.std_dev <= plain.std_dev * 1.1,
            "Antithetic std_dev {} should be <= plain {} (with margin)",
            anti.std_dev,
            plain.std_dev
        );
    }

    #[test]
    fn test_stratified_sampling() {
        let result = stratified_simulate(0.6, 100, 100, Some(55));
        assert_eq!(result.num_paths, 10_000);
        assert!(
            (result.mean - 0.6).abs() < 0.05,
            "Stratified mean {} should be near 0.6",
            result.mean
        );
    }

    #[test]
    fn test_control_variate() {
        let result = control_variate_simulate(0.5, 10_000, Some(77));
        assert!(
            (result.mean - 0.5).abs() < 0.1,
            "CV mean {} should be near 0.5",
            result.mean
        );
    }

    #[test]
    fn test_gbm_mean_terminal_price() {
        let s0 = 100.0;
        let mu = 0.05;
        let t = 1.0;
        let sigma = 0.2;
        let result = gbm_simulate(s0, mu, sigma, t, 50_000, 252, Some(42), false);

        // E[S_T] = S0 * exp(mu*T)
        let expected_mean = s0 * (mu * t).exp();
        assert!(
            (result.stats.mean - expected_mean).abs() < expected_mean * 0.05,
            "GBM mean {} should be near expected {expected_mean}",
            result.stats.mean
        );
        assert_eq!(result.terminal_prices.len(), 50_000);
        assert!(result.paths.is_none());
    }

    #[test]
    fn test_gbm_with_paths() {
        let result = gbm_simulate(100.0, 0.05, 0.2, 1.0, 200, 50, Some(99), true);
        let paths = result.paths.as_ref().unwrap();
        assert_eq!(paths.len(), 100); // capped at 100
        assert_eq!(paths[0].len(), 51); // s0 + 50 steps
        assert!(
            (paths[0][0] - 100.0).abs() < 1e-10,
            "First path should start at s0"
        );
    }

    #[test]
    fn test_gbm_deterministic_with_seed() {
        let r1 = gbm_simulate(100.0, 0.05, 0.2, 1.0, 100, 50, Some(42), false);
        let r2 = gbm_simulate(100.0, 0.05, 0.2, 1.0, 100, 50, Some(42), false);
        assert!(
            (r1.stats.mean - r2.stats.mean).abs() < 1e-15,
            "Same seed should produce identical results"
        );
    }

    #[test]
    fn test_gbm_percentiles() {
        let result = gbm_simulate(100.0, 0.05, 0.2, 1.0, 10_000, 100, Some(77), false);
        // 5th percentile should be less than median which should be less than 95th
        let p5 = result.stats.percentiles[0].1;
        let p50 = result.stats.percentiles[2].1;
        let p95 = result.stats.percentiles[4].1;
        assert!(p5 < p50, "5th percentile {p5} should be < median {p50}");
        assert!(p50 < p95, "Median {p50} should be < 95th percentile {p95}");
    }
}
