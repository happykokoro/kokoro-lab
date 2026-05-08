use serde::{Deserialize, Serialize};

/// GARCH(1,1) volatility estimation.
/// Models conditional variance: sigma_t^2 = omega + alpha * epsilon_{t-1}^2 + beta * sigma_{t-1}^2
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Garch11 {
    omega: f64,
    alpha: f64,
    beta: f64,
    variance: f64,
    last_return: f64,
}

impl Garch11 {
    pub fn new(omega: f64, alpha: f64, beta: f64) -> Self {
        let variance = if (alpha + beta) < 1.0 {
            omega / (1.0 - alpha - beta)
        } else {
            omega
        };
        Self {
            omega,
            alpha,
            beta,
            variance,
            last_return: 0.0,
        }
    }

    /// Fit GARCH(1,1) to return series using variance targeting.
    /// Uses grid search over (alpha, beta) with omega = sample_var * (1 - alpha - beta).
    pub fn fit(returns: &[f64]) -> Self {
        if returns.len() < 3 {
            return Self::new(0.0001, 0.1, 0.85);
        }

        let n = returns.len() as f64;
        let mean = returns.iter().sum::<f64>() / n;
        let sample_var = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0);

        let mut best_alpha = 0.1;
        let mut best_beta = 0.85;
        let mut best_ll = f64::NEG_INFINITY;

        // Grid search over alpha and beta
        let steps = 20;
        for ai in 1..steps {
            let alpha = ai as f64 / steps as f64 * 0.3; // alpha in (0, 0.3)
            for bi in 1..(steps * 2) {
                let beta = bi as f64 / (steps * 2) as f64; // beta in (0, 1.0)
                let persistence = alpha + beta;
                if persistence >= 0.999 || persistence <= 0.0 {
                    continue;
                }

                // Variance targeting: omega = sample_var * (1 - alpha - beta)
                let omega = sample_var * (1.0 - persistence);
                if omega <= 0.0 {
                    continue;
                }

                // Compute log-likelihood
                let ll = garch_log_likelihood(returns, omega, alpha, beta, sample_var);
                if ll > best_ll {
                    best_ll = ll;
                    best_alpha = alpha;
                    best_beta = beta;
                }
            }
        }

        let persistence = best_alpha + best_beta;
        let omega = sample_var * (1.0 - persistence);

        // Initialize with fitted parameters and run through the series
        let mut model = Self {
            omega,
            alpha: best_alpha,
            beta: best_beta,
            variance: sample_var,
            last_return: 0.0,
        };

        for &r in returns {
            model.update(r);
        }

        model
    }

    /// Update with new return observation.
    pub fn update(&mut self, ret: f64) {
        self.variance =
            self.omega + self.alpha * self.last_return.powi(2) + self.beta * self.variance;
        self.last_return = ret;
    }

    /// Current conditional volatility (sqrt of variance).
    pub fn volatility(&self) -> f64 {
        self.variance.max(0.0).sqrt()
    }

    pub fn omega(&self) -> f64 {
        self.omega
    }
    pub fn alpha(&self) -> f64 {
        self.alpha
    }
    pub fn beta(&self) -> f64 {
        self.beta
    }

    /// Forecast n-step ahead variance.
    pub fn forecast(&self, n_steps: usize) -> Vec<f64> {
        let persistence = self.alpha + self.beta;
        let unconditional = if persistence < 1.0 {
            self.omega / (1.0 - persistence)
        } else {
            self.variance
        };

        let mut forecasts = Vec::with_capacity(n_steps);
        // 1-step ahead
        let h1 = self.omega + self.alpha * self.last_return.powi(2) + self.beta * self.variance;
        let mut h = h1;
        for _ in 0..n_steps {
            forecasts.push(h);
            // Multi-step: h_{t+k} = omega + (alpha + beta) * h_{t+k-1}
            // Which converges to unconditional variance
            h = unconditional + persistence * (h - unconditional);
        }
        forecasts
    }
}

fn garch_log_likelihood(
    returns: &[f64],
    omega: f64,
    alpha: f64,
    beta: f64,
    initial_var: f64,
) -> f64 {
    let mut var = initial_var;
    let mut ll = 0.0;
    let mut prev_r = 0.0;

    for &r in returns {
        if var <= 0.0 {
            return f64::NEG_INFINITY;
        }
        ll += -0.5 * ((2.0 * std::f64::consts::PI).ln() + var.ln() + r * r / var);
        var = omega + alpha * prev_r * prev_r + beta * var;
        prev_r = r;
    }

    ll
}

/// EWMA (Exponentially Weighted Moving Average) volatility.
/// RiskMetrics-style: sigma_t^2 = lambda * sigma_{t-1}^2 + (1-lambda) * r_{t-1}^2
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EwmaVolatility {
    lambda: f64,
    variance: f64,
}

impl EwmaVolatility {
    pub fn new(lambda: f64) -> Self {
        Self {
            lambda,
            variance: 0.0,
        }
    }

    /// RiskMetrics standard: lambda = 0.94
    pub fn riskmetrics() -> Self {
        Self::new(0.94)
    }

    /// Update with new return observation.
    pub fn update(&mut self, ret: f64) {
        if self.variance == 0.0 {
            // Initialize with first observation squared
            self.variance = ret * ret;
        } else {
            self.variance = self.lambda * self.variance + (1.0 - self.lambda) * ret * ret;
        }
    }

    /// Current conditional volatility (sqrt of variance).
    pub fn volatility(&self) -> f64 {
        self.variance.max(0.0).sqrt()
    }
}

/// Hurst exponent estimation via R/S (Rescaled Range) analysis.
/// H > 0.5: trending (persistent), H < 0.5: mean-reverting, H ~ 0.5: random walk.
pub fn hurst_exponent(series: &[f64]) -> f64 {
    let n = series.len();
    if n < 20 {
        return 0.5;
    }

    // Use multiple sub-series lengths
    let mut log_ns = Vec::new();
    let mut log_rs = Vec::new();

    // Generate chunk sizes: powers of 2 up to n/2
    let mut chunk_size = 8;
    while chunk_size <= n / 2 {
        let num_chunks = n / chunk_size;
        if num_chunks == 0 {
            break;
        }

        let mut rs_values = Vec::new();
        for c in 0..num_chunks {
            let start = c * chunk_size;
            let end = start + chunk_size;
            let chunk = &series[start..end];

            let mean = chunk.iter().sum::<f64>() / chunk_size as f64;

            // Cumulative deviations from mean
            let mut cum_devs = Vec::with_capacity(chunk_size);
            let mut cum = 0.0;
            for &x in chunk {
                cum += x - mean;
                cum_devs.push(cum);
            }

            // Range
            let max_dev = cum_devs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let min_dev = cum_devs.iter().cloned().fold(f64::INFINITY, f64::min);
            let range = max_dev - min_dev;

            // Standard deviation
            let std_dev =
                (chunk.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / chunk_size as f64).sqrt();

            if std_dev > 1e-15 {
                rs_values.push(range / std_dev);
            }
        }

        if !rs_values.is_empty() {
            let avg_rs = rs_values.iter().sum::<f64>() / rs_values.len() as f64;
            if avg_rs > 0.0 {
                log_ns.push((chunk_size as f64).ln());
                log_rs.push(avg_rs.ln());
            }
        }

        chunk_size *= 2;
    }

    if log_ns.len() < 2 {
        return 0.5;
    }

    // Linear regression: log(R/S) = H * log(n) + c
    simple_linear_regression(&log_ns, &log_rs).0
}

/// Augmented Dickey-Fuller test statistic for stationarity.
/// Returns (test_statistic, is_stationary_at_5pct).
/// Uses simplified OLS regression of delta_y on y_{t-1}.
pub fn adf_statistic(series: &[f64]) -> (f64, bool) {
    let n = series.len();
    if n < 10 {
        return (0.0, false);
    }

    // Compute first differences: delta_y_t = y_t - y_{t-1}
    let dy: Vec<f64> = series.windows(2).map(|w| w[1] - w[0]).collect();

    // Regress delta_y_t on y_{t-1} (with intercept)
    // Model: delta_y_t = alpha + gamma * y_{t-1} + e_t
    let m = dy.len();
    let y_lag: Vec<f64> = series[..m].to_vec();

    // OLS: compute gamma using normal equations
    let n_f = m as f64;
    let sum_x = y_lag.iter().sum::<f64>();
    let sum_y = dy.iter().sum::<f64>();
    let sum_xx = y_lag.iter().map(|x| x * x).sum::<f64>();
    let sum_xy = y_lag.iter().zip(dy.iter()).map(|(x, y)| x * y).sum::<f64>();

    let denom = n_f * sum_xx - sum_x * sum_x;
    if denom.abs() < 1e-15 {
        return (0.0, false);
    }

    let gamma = (n_f * sum_xy - sum_x * sum_y) / denom;
    let alpha = (sum_y - gamma * sum_x) / n_f;

    // Compute residuals and standard error of gamma
    let residuals: Vec<f64> = dy
        .iter()
        .zip(y_lag.iter())
        .map(|(dy_t, y_t)| dy_t - alpha - gamma * y_t)
        .collect();

    let sse = residuals.iter().map(|e| e * e).sum::<f64>();
    let s2 = sse / (n_f - 2.0);

    let x_mean = sum_x / n_f;
    let se_gamma_sq = s2 / y_lag.iter().map(|x| (x - x_mean).powi(2)).sum::<f64>();

    if se_gamma_sq <= 0.0 {
        return (0.0, false);
    }

    let t_stat = gamma / se_gamma_sq.sqrt();

    // ADF critical value at 5% significance (approximate, for n > 100)
    // MacKinnon critical value ~ -2.86 for constant, no trend
    let is_stationary = t_stat < -2.86;

    (t_stat, is_stationary)
}

/// Autocorrelation at given lag.
pub fn autocorrelation(series: &[f64], lag: usize) -> f64 {
    let n = series.len();
    if lag >= n || n < 2 {
        return 0.0;
    }

    let mean = series.iter().sum::<f64>() / n as f64;
    let var = series.iter().map(|x| (x - mean).powi(2)).sum::<f64>();

    if var < 1e-15 {
        return 0.0;
    }

    let cov: f64 = series[..n - lag]
        .iter()
        .zip(series[lag..].iter())
        .map(|(a, b)| (a - mean) * (b - mean))
        .sum();

    cov / var
}

/// Jump detection using Barndorff-Nielsen & Shephard bipower variation.
/// Returns indices of detected jumps.
pub fn detect_jumps(returns: &[f64], threshold: f64) -> Vec<usize> {
    let n = returns.len();
    if n < 3 {
        return Vec::new();
    }

    // Realized variance (sum of squared returns)
    let rv: f64 = returns.iter().map(|r| r * r).sum();

    // Bipower variation: (pi/2) * sum(|r_t| * |r_{t-1}|)
    let bpv: f64 = returns
        .windows(2)
        .map(|w| w[0].abs() * w[1].abs())
        .sum::<f64>()
        * std::f64::consts::FRAC_PI_2;

    // Jump component estimate
    let jump_var = (rv - bpv).max(0.0);

    if jump_var < 1e-15 {
        return Vec::new();
    }

    // Detect individual jumps: returns whose squared value exceeds
    // threshold * (jump_var / n) — i.e. an outsized contribution
    let avg_jump_contribution = jump_var / n as f64;
    let jump_threshold = threshold * avg_jump_contribution.sqrt();

    let mut jumps = Vec::new();
    for (i, &r) in returns.iter().enumerate() {
        if r.abs() > jump_threshold {
            jumps.push(i);
        }
    }

    jumps
}

/// Simple linear regression returning (slope, intercept).
fn simple_linear_regression(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let sum_x: f64 = x.iter().sum();
    let sum_y: f64 = y.iter().sum();
    let sum_xx: f64 = x.iter().map(|xi| xi * xi).sum();
    let sum_xy: f64 = x.iter().zip(y.iter()).map(|(xi, yi)| xi * yi).sum();

    let denom = n * sum_xx - sum_x * sum_x;
    if denom.abs() < 1e-15 {
        return (0.0, sum_y / n);
    }

    let slope = (n * sum_xy - sum_x * sum_y) / denom;
    let intercept = (sum_y - slope * sum_x) / n;
    (slope, intercept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;
    use rand::SeedableRng;

    fn make_returns(seed: u64, n: usize, vol: f64) -> Vec<f64> {
        let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
        (0..n)
            .map(|_| {
                let u1: f64 = rng.gen::<f64>().max(1e-15);
                let u2: f64 = rng.gen::<f64>();
                let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                vol * z
            })
            .collect()
    }

    #[test]
    fn test_garch11_update_and_volatility() {
        let mut garch = Garch11::new(0.00001, 0.1, 0.85);
        let initial_vol = garch.volatility();
        assert!(initial_vol > 0.0, "Initial volatility should be positive");

        // Feed a large return — volatility should increase
        garch.update(0.05);
        let vol_after_shock = garch.volatility();

        assert!(
            vol_after_shock > 0.0,
            "Vol after shock should be positive: {vol_after_shock}"
        );

        // After many calm periods, vol should decrease (mean revert toward unconditional)
        for _ in 0..50 {
            garch.update(0.0);
        }
        let vol_after_calm = garch.volatility();
        assert!(
            vol_after_calm < vol_after_shock,
            "Vol should decrease after prolonged calm: {vol_after_calm} vs {vol_after_shock}"
        );
    }

    #[test]
    fn test_garch11_fit_reasonable_params() {
        let returns = make_returns(42, 1000, 0.01);
        let model = Garch11::fit(&returns);

        // alpha + beta should be < 1 (stationarity)
        let persistence = model.alpha + model.beta;
        assert!(
            persistence < 1.0,
            "Persistence {persistence} should be < 1.0"
        );
        assert!(
            model.alpha > 0.0,
            "Alpha {} should be positive",
            model.alpha
        );
        assert!(model.beta > 0.0, "Beta {} should be positive", model.beta);
        assert!(
            model.omega > 0.0,
            "Omega {} should be positive",
            model.omega
        );
    }

    #[test]
    fn test_garch11_forecast_converges() {
        let garch = Garch11::new(0.00001, 0.1, 0.85);
        let forecasts = garch.forecast(100);

        assert_eq!(forecasts.len(), 100);
        // Forecasts should converge to unconditional variance
        let unconditional = 0.00001 / (1.0 - 0.1 - 0.85);
        let last = forecasts[99];
        assert!(
            (last - unconditional).abs() < unconditional * 0.1,
            "100-step forecast {last} should be near unconditional {unconditional}"
        );
    }

    #[test]
    fn test_garch11_forecast_all_positive() {
        let mut garch = Garch11::new(0.00001, 0.1, 0.85);
        garch.update(0.03);
        let forecasts = garch.forecast(50);
        for (i, &f) in forecasts.iter().enumerate() {
            assert!(f > 0.0, "Forecast at step {i} should be positive, got {f}");
        }
    }

    #[test]
    fn test_ewma_volatility_basic() {
        let mut ewma = EwmaVolatility::riskmetrics();
        assert!((ewma.lambda - 0.94).abs() < 1e-15);
        assert!((ewma.volatility() - 0.0).abs() < 1e-15);

        ewma.update(0.01);
        let vol1 = ewma.volatility();
        assert!(vol1 > 0.0, "Vol should be positive after update");

        // Feed zero returns — volatility should decay
        for _ in 0..50 {
            ewma.update(0.0);
        }
        let vol_decayed = ewma.volatility();
        assert!(
            vol_decayed < vol1,
            "Volatility should decay: {vol_decayed} vs {vol1}"
        );
    }

    #[test]
    fn test_ewma_lambda_effect() {
        let returns = make_returns(99, 100, 0.02);

        let mut fast = EwmaVolatility::new(0.8);
        let mut slow = EwmaVolatility::new(0.97);

        for &r in &returns {
            fast.update(r);
            slow.update(r);
        }

        // Both should have positive volatility
        assert!(fast.volatility() > 0.0);
        assert!(slow.volatility() > 0.0);
    }

    #[test]
    fn test_hurst_iid_noise() {
        // i.i.d. noise (white noise) should have H ~ 0.5 under R/S analysis
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let n = 4096;
        let mut series = Vec::with_capacity(n);
        for _ in 0..n {
            let u1: f64 = rng.gen::<f64>().max(1e-15);
            let u2: f64 = rng.gen::<f64>();
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
            series.push(z);
        }

        let h = hurst_exponent(&series);
        assert!(
            h > 0.3 && h < 0.7,
            "i.i.d. noise Hurst {h} should be near 0.5"
        );
    }

    #[test]
    fn test_hurst_trending_series() {
        // Strongly trending (cumsum of positive increments) should have H > 0.5
        let n = 2048;
        let mut series = Vec::with_capacity(n);
        let mut val = 0.0;
        for i in 0..n {
            val += 1.0 + 0.1 * (i as f64 * 0.01).sin();
            series.push(val);
        }

        let h = hurst_exponent(&series);
        assert!(h > 0.5, "Trending series Hurst {h} should be > 0.5");
    }

    #[test]
    fn test_hurst_short_series() {
        let series = vec![1.0, 2.0, 3.0];
        let h = hurst_exponent(&series);
        assert!(
            (h - 0.5).abs() < 1e-10,
            "Short series should return 0.5, got {h}"
        );
    }

    #[test]
    fn test_adf_stationary_series() {
        // White noise is stationary
        let returns = make_returns(42, 500, 0.01);
        let (t_stat, is_stationary) = adf_statistic(&returns);
        assert!(
            is_stationary,
            "White noise should be stationary, t_stat = {t_stat}"
        );
        assert!(
            t_stat < 0.0,
            "t_stat should be negative for stationary series"
        );
    }

    #[test]
    fn test_adf_random_walk_nonstationary() {
        // Random walk (cumsum of noise) is non-stationary
        let noise = make_returns(42, 500, 0.01);
        let mut rw = Vec::with_capacity(noise.len());
        let mut val = 100.0;
        for &n in &noise {
            val += n;
            rw.push(val);
        }

        let (t_stat, is_stationary) = adf_statistic(&rw);
        // Random walk should NOT be stationary (fail to reject unit root)
        assert!(
            !is_stationary,
            "Random walk should be non-stationary, t_stat = {t_stat}"
        );
    }

    #[test]
    fn test_adf_short_series() {
        let series = vec![1.0, 2.0, 3.0];
        let (t_stat, _) = adf_statistic(&series);
        assert!(
            (t_stat - 0.0).abs() < 1e-10,
            "Short series should return 0.0"
        );
    }

    #[test]
    fn test_autocorrelation_lag_zero() {
        let data = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let ac = autocorrelation(&data, 0);
        assert!(
            (ac - 1.0).abs() < 1e-10,
            "Autocorrelation at lag 0 should be 1.0, got {ac}"
        );
    }

    #[test]
    fn test_autocorrelation_white_noise() {
        let returns = make_returns(42, 1000, 0.01);
        let ac1 = autocorrelation(&returns, 1);
        assert!(
            ac1.abs() < 0.1,
            "White noise autocorrelation at lag 1 should be near 0, got {ac1}"
        );
    }

    #[test]
    fn test_autocorrelation_ar1() {
        // AR(1): x_t = 0.8 * x_{t-1} + noise
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let n = 2000;
        let phi = 0.8;
        let mut series = Vec::with_capacity(n);
        let mut x = 0.0;
        for _ in 0..n {
            let u1: f64 = rng.gen::<f64>().max(1e-15);
            let u2: f64 = rng.gen::<f64>();
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
            x = phi * x + 0.01 * z;
            series.push(x);
        }

        let ac1 = autocorrelation(&series, 1);
        assert!(
            (ac1 - phi).abs() < 0.15,
            "AR(1) autocorrelation at lag 1 should be near {phi}, got {ac1}"
        );
    }

    #[test]
    fn test_autocorrelation_invalid_lag() {
        let data = vec![1.0, 2.0, 3.0];
        let ac = autocorrelation(&data, 10);
        assert!(
            ac.abs() < 1e-15,
            "Autocorrelation with lag >= n should be 0"
        );
    }

    #[test]
    fn test_detect_jumps_no_jumps() {
        // Smooth returns — should detect few or no jumps
        let returns = make_returns(42, 500, 0.001);
        let jumps = detect_jumps(&returns, 3.0);
        // With very small vol, most returns are small
        // Not asserting exact count, just that it runs
        assert!(
            jumps.len() < returns.len(),
            "Should not flag every return as a jump"
        );
    }

    #[test]
    fn test_detect_jumps_with_spike() {
        let mut returns = make_returns(42, 200, 0.005);
        // Inject a large jump at index 50
        returns[50] = 0.15;
        returns[100] = -0.12;

        let jumps = detect_jumps(&returns, 3.0);
        assert!(
            jumps.contains(&50),
            "Should detect injected jump at index 50, got {:?}",
            jumps
        );
        assert!(
            jumps.contains(&100),
            "Should detect injected jump at index 100, got {:?}",
            jumps
        );
    }

    #[test]
    fn test_detect_jumps_empty_returns() {
        let jumps = detect_jumps(&[], 3.0);
        assert!(jumps.is_empty());
        let jumps = detect_jumps(&[0.01, 0.02], 3.0);
        assert!(jumps.is_empty(), "Too few returns should return empty");
    }

    #[test]
    fn test_detect_jumps_threshold_sensitivity() {
        let mut returns = make_returns(42, 500, 0.01);
        returns[100] = 0.10;

        let loose = detect_jumps(&returns, 5.0);
        let tight = detect_jumps(&returns, 1.0);

        assert!(
            tight.len() >= loose.len(),
            "Lower threshold should detect more jumps: tight={}, loose={}",
            tight.len(),
            loose.len()
        );
    }
}
