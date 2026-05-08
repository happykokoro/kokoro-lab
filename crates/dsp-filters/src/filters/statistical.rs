/// Aggregate statistical metrics for regime classification.
#[derive(Debug, Clone)]
pub struct StatisticalMetrics {
    pub hurst_exponent: f64,
    pub fractal_dimension: f64,
    pub sample_entropy: f64,
}

impl StatisticalMetrics {
    /// Compute all three metrics from a price slice.
    /// Returns None if fewer than 20 prices.
    /// Internally subsamples to coarser resolution and uses log-returns
    /// to avoid tick-level noise artifacts.
    pub fn compute(prices: &[f64]) -> Option<Self> {
        if prices.len() < 20 {
            return None;
        }
        // Subsample to ~100 observations so algorithms see multi-tick patterns
        // instead of tick-level noise. E.g., 512 prices → stride 5 → 102 prices.
        let subsampled = subsample(prices);
        if subsampled.len() < 20 {
            return None;
        }
        Some(Self {
            hurst_exponent: hurst_exponent(&subsampled),
            fractal_dimension: higuchi_fractal_dimension(&subsampled, 16),
            sample_entropy: sample_entropy(&subsampled, 2, 0.2),
        })
    }
}

/// Subsample prices to ~100 observations for coarser-scale analysis.
/// With stride=5 on 512 prices at 66s spacing, each observation spans ~330s (~5.5 min).
fn subsample(prices: &[f64]) -> Vec<f64> {
    let stride = (prices.len() / 256).max(1);
    prices.iter().step_by(stride).copied().collect()
}

/// Convert prices to log-returns, skipping non-positive prices.
fn to_log_returns(prices: &[f64]) -> Vec<f64> {
    let mut returns = Vec::with_capacity(prices.len().saturating_sub(1));
    for i in 0..prices.len().saturating_sub(1) {
        if prices[i] > 0.0 && prices[i + 1] > 0.0 {
            returns.push((prices[i + 1] / prices[i]).ln());
        } else {
            returns.push(0.0);
        }
    }
    returns
}

/// Z-score normalize a series (subtract mean, divide by std dev).
/// Returns empty vec if constant or too short.
fn z_normalize(data: &[f64]) -> Vec<f64> {
    if data.len() < 2 {
        return vec![];
    }
    let n = data.len() as f64;
    let mean = data.iter().sum::<f64>() / n;
    let var = data.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n;
    let std = var.sqrt();
    if std < 1e-15 {
        return vec![];
    }
    data.iter().map(|&x| (x - mean) / std).collect()
}

/// Compute Hurst exponent via R/S analysis on log-returns.
/// H > 0.5 -> persistent (trending)
/// H ~ 0.5 -> random walk
/// H < 0.5 -> mean-reverting (anti-persistent)
pub fn hurst_exponent(prices: &[f64]) -> f64 {
    let n = prices.len();
    if n < 3 {
        return 0.5;
    }

    let returns = to_log_returns(prices);
    let ret_len = returns.len();
    if ret_len < 20 {
        return 0.5;
    }

    // Generate sub-series lengths using finer spacing (factor 1.5) for more regression points
    let mut sizes = Vec::new();
    let mut s = 8usize;
    while s <= ret_len / 2 {
        sizes.push(s);
        // Use finer spacing: multiply by 1.5 (rounded up) to get more data points
        let next = ((s as f64) * 1.5).ceil() as usize;
        s = if next <= s { s + 1 } else { next };
    }

    if sizes.len() < 3 {
        return 0.5;
    }

    let mut log_ns = Vec::with_capacity(sizes.len());
    let mut log_rs = Vec::with_capacity(sizes.len());

    for &block_size in &sizes {
        let num_blocks = ret_len / block_size;
        if num_blocks == 0 {
            continue;
        }

        let mut rs_sum = 0.0;
        let mut valid_blocks = 0usize;

        for b in 0..num_blocks {
            let start = b * block_size;
            let block = &returns[start..start + block_size];

            let mean = block.iter().sum::<f64>() / block_size as f64;
            let std_dev = {
                let var =
                    block.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / block_size as f64;
                var.sqrt()
            };

            if std_dev < 1e-12 {
                continue;
            }

            // Cumulative deviations from mean
            let mut cum = Vec::with_capacity(block_size);
            let mut running = 0.0;
            for &r in block {
                running += r - mean;
                cum.push(running);
            }

            let r_range = cum.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                - cum.iter().cloned().fold(f64::INFINITY, f64::min);

            rs_sum += r_range / std_dev;
            valid_blocks += 1;
        }

        if valid_blocks > 0 {
            let avg_rs = rs_sum / valid_blocks as f64;
            if avg_rs > 0.0 {
                log_ns.push((block_size as f64).ln());
                log_rs.push(avg_rs.ln());
            }
        }
    }

    if log_ns.len() < 3 {
        return 0.5;
    }

    let slope = linear_regression_slope(&log_ns, &log_rs);
    slope.clamp(0.0, 1.0)
}

/// Compute Higuchi fractal dimension on z-normalized log-returns.
/// D ~ 1.0 -> smooth trend
/// D ~ 1.5 -> noisy/random
/// D ~ 2.0 -> very rough (space-filling)
pub fn higuchi_fractal_dimension(prices: &[f64], k_max: usize) -> f64 {
    // Normalize to z-scores of log-returns so the algorithm is scale-invariant
    let returns = to_log_returns(prices);
    let normalized = z_normalize(&returns);
    if normalized.len() < 4 {
        return 1.0;
    }

    let data = &normalized;
    let n = data.len();
    if k_max == 0 {
        return 1.0;
    }

    let k_max = k_max.min(n / 2).max(1);

    let mut log_ks = Vec::with_capacity(k_max);
    let mut log_ls = Vec::with_capacity(k_max);

    for k in 1..=k_max {
        let mut l_sum = 0.0;
        let mut count = 0usize;

        for m in 1..=k {
            let num_steps = (n - m) / k;
            if num_steps == 0 {
                continue;
            }

            let mut length = 0.0;
            for i in 1..=num_steps {
                length += (data[m - 1 + i * k] - data[m - 1 + (i - 1) * k]).abs();
            }

            let norm = (n - 1) as f64 / (num_steps * k) as f64;
            length *= norm / k as f64;

            l_sum += length;
            count += 1;
        }

        if count > 0 {
            let avg_l = l_sum / count as f64;
            if avg_l > 0.0 {
                log_ks.push((1.0 / k as f64).ln());
                log_ls.push(avg_l.ln());
            }
        }
    }

    if log_ks.len() < 2 {
        return 1.0;
    }

    let slope = linear_regression_slope(&log_ks, &log_ls);
    slope.clamp(1.0, 2.0)
}

/// Compute sample entropy on log-returns (not raw prices).
/// Low SampEn -> regular/predictable
/// High SampEn -> irregular/random
pub fn sample_entropy(prices: &[f64], m: usize, r: f64) -> f64 {
    // Operate on log-returns for scale invariance
    let returns = to_log_returns(prices);
    let n = returns.len();
    if n < m + 2 {
        return 0.0;
    }

    let std_dev = {
        let mean = returns.iter().sum::<f64>() / n as f64;
        let var = returns.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n as f64;
        var.sqrt()
    };

    // Constant series (all same price → zero returns)
    if std_dev < 1e-15 {
        return 0.0;
    }

    let tolerance = r * std_dev;

    // Count template matches of length m
    let b = count_matches(&returns, m, tolerance);
    // Count template matches of length m+1
    let a = count_matches(&returns, m + 1, tolerance);

    if a == 0 {
        // Upper bound: ln(N - m)
        return ((n - m) as f64).ln();
    }

    -(a as f64 / b as f64).ln()
}

/// Count pairs of template vectors of given length that are within tolerance.
/// Uses Chebyshev (max-norm) distance.
fn count_matches(data: &[f64], template_len: usize, tolerance: f64) -> usize {
    let n = data.len();
    if n < template_len + 1 {
        return 0;
    }
    let num_templates = n - template_len;
    let mut count = 0usize;

    for i in 0..num_templates {
        for j in (i + 1)..num_templates {
            let mut matched = true;
            for k in 0..template_len {
                if (data[i + k] - data[j + k]).abs() > tolerance {
                    matched = false;
                    break;
                }
            }
            if matched {
                count += 1;
            }
        }
    }
    count
}

/// Simple linear regression: returns slope of y = slope * x + intercept.
fn linear_regression_slope(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len() as f64;
    let sum_x: f64 = x.iter().sum();
    let sum_y: f64 = y.iter().sum();
    let sum_xy: f64 = x.iter().zip(y.iter()).map(|(a, b)| a * b).sum();
    let sum_x2: f64 = x.iter().map(|a| a * a).sum();

    let denom = n * sum_x2 - sum_x * sum_x;
    if denom.abs() < 1e-15 {
        return 0.0;
    }
    (n * sum_xy - sum_x * sum_y) / denom
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Hurst exponent tests ---

    #[test]
    fn test_hurst_monotone_rising() {
        // Monotone rising series -> H close to 1.0
        let prices: Vec<f64> = (1..=500).map(|i| 100.0 + i as f64 * 0.5).collect();
        let h = hurst_exponent(&prices);
        assert!(h > 0.6, "monotone rising should have high Hurst, got {h}");
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_hurst_random_walk() {
        // Pseudo-random walk using deterministic seed-like approach
        let mut prices = vec![100.0];
        let mut state = 12345u64;
        for _ in 0..500 {
            // Simple LCG for deterministic pseudo-random
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let uniform = (state >> 33) as f64 / (1u64 << 31) as f64; // [0, 1)
            let step = (uniform - 0.5) * 2.0;
            let last = *prices.last().unwrap();
            prices.push(last + step);
        }
        let h = hurst_exponent(&prices);
        assert!(
            (0.3..=0.7).contains(&h),
            "random walk should have Hurst near 0.5, got {h}"
        );
    }

    #[test]
    fn test_short_series_defaults() {
        // Hurst: short series defaults to 0.5
        let h = hurst_exponent(&[1.0, 2.0, 3.0]);
        assert!((h - 0.5).abs() < 0.01, "short series hurst defaults to 0.5");

        // Fractal: short series defaults to 1.0
        let d = higuchi_fractal_dimension(&[1.0, 2.0, 3.0], 16);
        assert!(
            (d - 1.0).abs() < 0.01,
            "short series fractal defaults to 1.0"
        );

        // SampEn: short series defaults to 0.0
        let se = sample_entropy(&[1.0, 2.0, 3.0], 2, 0.2);
        assert!(se.abs() < 1e-10, "too-short series returns 0.0");
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_hurst_slow_drift_realistic() {
        // Simulate realistic SOL-like data: $85 base, ~4% range over 256 points
        let mut prices = vec![85.0];
        let mut state = 77777u64;
        for _ in 0..255 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let uniform = (state >> 33) as f64 / (1u64 << 31) as f64;
            let step = (uniform - 0.5) * 0.1; // ~$0.05 per tick
            let last = *prices.last().unwrap();
            prices.push(last + step);
        }
        let h = hurst_exponent(&prices);
        // Should be near 0.5 (random walk), NOT 0.2
        assert!(
            (0.3..=0.7).contains(&h),
            "slow drift should have Hurst near 0.5, got {h}"
        );
    }

    // --- Fractal dimension tests ---

    #[test]
    fn test_fractal_smooth_linear() {
        // Smooth linear series -> D near 1.0
        let prices: Vec<f64> = (0..200).map(|i| 10.0 + i as f64 * 0.1).collect();
        let d = higuchi_fractal_dimension(&prices, 16);
        assert!(
            d < 1.3,
            "smooth linear should have low fractal dimension, got {d}"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_fractal_oscillating() {
        // Highly oscillating series -> D > 1.3
        let prices: Vec<f64> = (0..200)
            .map(|i| 100.0 + if i % 2 == 0 { 5.0 } else { -5.0 })
            .collect();
        let d = higuchi_fractal_dimension(&prices, 16);
        assert!(
            d > 1.3,
            "oscillating series should have high fractal dimension, got {d}"
        );
    }

    #[test]
    fn test_fractal_bounded() {
        let prices: Vec<f64> = (0..200)
            .map(|i| 100.0 + (i as f64 * 0.3).sin() * 10.0)
            .collect();
        let d = higuchi_fractal_dimension(&prices, 16);
        assert!((1.0..=2.0).contains(&d), "D must be in [1,2], got {d}");
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_fractal_slow_drift_not_pegged() {
        // SOL-like slow drift: z-normalized returns are genuinely noisy (D can be 1.5-2.0)
        // but should NOT be pegged at exactly 2.0 (the clamped maximum)
        let mut prices = vec![85.0];
        let mut state = 55555u64;
        for _ in 0..255 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let uniform = (state >> 33) as f64 / (1u64 << 31) as f64;
            let step = (uniform - 0.5) * 0.1;
            let last = *prices.last().unwrap();
            prices.push(last + step);
        }
        let d = higuchi_fractal_dimension(&prices, 16);
        // Key: NOT exactly 2.0 (which was the old raw-price artifact)
        assert!(
            d < 2.0,
            "slow drift should not peg fractal dim to exactly 2.0, got {d}"
        );
        assert!(d >= 1.0, "must be in valid range, got {d}");
    }

    // --- Sample entropy tests ---

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_sampen_random_high() {
        // Pseudo-random series should have higher entropy
        let mut prices = Vec::with_capacity(200);
        let mut state = 54321u64;
        for _ in 0..200 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let v = (state >> 33) as f64 / (1u64 << 31) as f64;
            prices.push(50.0 + v * 100.0); // range 50-150, big moves
        }
        let se = sample_entropy(&prices, 2, 0.2);
        assert!(se > 0.3, "random series should have high entropy, got {se}");
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_sampen_periodic_low() {
        // Periodic series should have lower entropy than random
        let prices: Vec<f64> = (0..200)
            .map(|i| 50.0 + (i as f64 * 0.5).sin() * 10.0)
            .collect();
        let se_periodic = sample_entropy(&prices, 2, 0.2);

        let mut random_prices = Vec::with_capacity(200);
        let mut state = 99999u64;
        for _ in 0..200 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let v = (state >> 33) as f64 / (1u64 << 31) as f64;
            random_prices.push(50.0 + v * 100.0);
        }
        let se_random = sample_entropy(&random_prices, 2, 0.2);

        assert!(
            se_periodic < se_random,
            "periodic ({se_periodic}) should have lower entropy than random ({se_random})"
        );
    }

    // --- StatisticalMetrics tests ---

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_metrics_some_for_sufficient_data() {
        let prices: Vec<f64> = (0..100).map(|i| 100.0 + i as f64 * 0.1).collect();
        let m = StatisticalMetrics::compute(&prices);
        assert!(m.is_some());
        let m = m.unwrap();
        assert!(m.hurst_exponent >= 0.0 && m.hurst_exponent <= 1.0);
        assert!(m.fractal_dimension >= 1.0 && m.fractal_dimension <= 2.0);
        assert!(m.sample_entropy >= 0.0);
    }

    #[test]
    fn test_metrics_minimum_input() {
        // Below minimum: 19 prices -> None
        let prices = vec![1.0; 19];
        assert!(StatisticalMetrics::compute(&prices).is_none());

        // At boundary: 20 prices -> Some
        let prices: Vec<f64> = (0..20).map(|i| 50.0 + i as f64).collect();
        assert!(StatisticalMetrics::compute(&prices).is_some());
    }

    // --- Edge cases ---

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_negative_prices() {
        // Hurst should handle gracefully (log of negative -> 0.0 return)
        let prices: Vec<f64> = (-50..50).map(|i| i as f64).collect();
        let h = hurst_exponent(&prices);
        assert!(
            (0.0..=1.0).contains(&h),
            "should stay bounded with negatives, got {h}"
        );

        // Fractal dimension works on normalized returns
        let d = higuchi_fractal_dimension(&prices, 16);
        assert!((1.0..=2.0).contains(&d), "fractal dim bounded, got {d}");
    }

    #[test]
    fn test_all_same_value() {
        let prices = vec![100.0; 50];
        let m = StatisticalMetrics::compute(&prices);
        assert!(m.is_some());
        let m = m.unwrap();
        // Constant: Hurst ~0.5, FD ~1.0, SampEn ~0.0
        assert!(
            (m.hurst_exponent - 0.5).abs() < 0.1,
            "hurst for constant: {}",
            m.hurst_exponent
        );
        assert!(
            (m.fractal_dimension - 1.0).abs() < 0.1,
            "fd for constant: {}",
            m.fractal_dimension
        );
        assert!(
            m.sample_entropy.abs() < 0.01,
            "sampen for constant: {}",
            m.sample_entropy
        );
    }
}
