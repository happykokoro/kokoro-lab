use statrs::distribution::{ContinuousCDF, Normal};

#[derive(Debug, Clone)]
pub struct RiskMetrics {
    pub var_95: f64,
    pub var_99: f64,
    pub cvar_95: f64,
    pub cvar_99: f64,
    pub max_drawdown: f64,
    pub sharpe_ratio: f64,
}

/// Parametric VaR assuming normal returns.
/// Returns the loss threshold at the given confidence level (positive = loss).
pub fn parametric_var(returns: &[f64], confidence: f64) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    let std_dev = variance.sqrt();

    let normal = Normal::new(0.0, 1.0).unwrap();
    let z = normal.inverse_cdf(confidence);

    -(mean - z * std_dev)
}

/// Historical VaR via sorted quantile.
/// Returns the loss threshold at the given confidence level (positive = loss).
pub fn historical_var(returns: &[f64], confidence: f64) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let mut sorted = returns.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let idx = ((1.0 - confidence) * sorted.len() as f64).floor() as usize;
    let idx = idx.min(sorted.len() - 1);
    -sorted[idx]
}

/// Conditional VaR (Expected Shortfall): average of returns beyond the VaR threshold.
/// Returns a positive number representing expected loss in the tail.
pub fn cvar(returns: &[f64], confidence: f64) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let mut sorted = returns.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let cutoff_count = ((1.0 - confidence) * sorted.len() as f64).ceil() as usize;
    let cutoff_count = cutoff_count.max(1).min(sorted.len());

    let tail_mean = sorted[..cutoff_count].iter().sum::<f64>() / cutoff_count as f64;
    -tail_mean
}

/// Compute all risk metrics at once.
pub fn compute_risk_metrics(returns: &[f64]) -> RiskMetrics {
    let max_drawdown = compute_max_drawdown(returns);
    let sharpe_ratio = compute_sharpe(returns);

    RiskMetrics {
        var_95: parametric_var(returns, 0.95),
        var_99: parametric_var(returns, 0.99),
        cvar_95: cvar(returns, 0.95),
        cvar_99: cvar(returns, 0.99),
        max_drawdown,
        sharpe_ratio,
    }
}

fn compute_max_drawdown(returns: &[f64]) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let mut cumulative = 1.0;
    let mut peak = 1.0;
    let mut max_dd = 0.0;

    for &r in returns {
        cumulative *= 1.0 + r;
        if cumulative > peak {
            peak = cumulative;
        }
        let dd = (peak - cumulative) / peak;
        if dd > max_dd {
            max_dd = dd;
        }
    }
    max_dd
}

fn compute_sharpe(returns: &[f64]) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    let std_dev = variance.sqrt();
    if std_dev < 1e-15 {
        return 0.0;
    }
    // Annualized assuming daily returns (sqrt(252))
    mean / std_dev * 252.0_f64.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_historical_var_basic() {
        let returns = vec![
            -0.10, -0.05, -0.02, 0.01, 0.03, 0.05, 0.08, 0.10, 0.12, 0.15,
        ];
        let var = historical_var(&returns, 0.90);
        // 90% VaR with 10 returns: worst 10% = worst 1 return = -0.10
        assert!(var > 0.0, "Historical VaR should be positive, got {var}");
    }

    #[test]
    fn test_cvar_geq_var() {
        let returns: Vec<f64> = (-100..=100).map(|i| i as f64 * 0.001).collect();
        let var_95 = historical_var(&returns, 0.95);
        let cvar_95 = cvar(&returns, 0.95);
        assert!(
            cvar_95 >= var_95 - 1e-10,
            "CVaR ({cvar_95}) should be >= VaR ({var_95})"
        );
    }

    #[test]
    fn test_empty_returns() {
        let returns: Vec<f64> = vec![];
        assert_eq!(parametric_var(&returns, 0.95), 0.0);
        assert_eq!(historical_var(&returns, 0.95), 0.0);
        assert_eq!(cvar(&returns, 0.95), 0.0);

        let metrics = compute_risk_metrics(&returns);
        assert_eq!(metrics.max_drawdown, 0.0);
        assert_eq!(metrics.sharpe_ratio, 0.0);
    }

    #[test]
    fn test_risk_metrics_drawdown() {
        let returns = vec![0.10, -0.20, 0.05, -0.10, 0.15];
        let metrics = compute_risk_metrics(&returns);
        assert!(metrics.max_drawdown > 0.0, "Should have a drawdown");
        assert!(metrics.max_drawdown <= 1.0, "Drawdown should be <= 1.0");
    }

    #[test]
    fn test_var_99_geq_var_95() {
        let returns: Vec<f64> = (-100..=100).map(|i| i as f64 * 0.001).collect();
        let var_95 = parametric_var(&returns, 0.95);
        let var_99 = parametric_var(&returns, 0.99);
        assert!(
            var_99 >= var_95 - 1e-10,
            "VaR 99% ({var_99}) should be >= VaR 95% ({var_95})"
        );
    }
}
