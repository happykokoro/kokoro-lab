use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

/// A correlation entry between two strategies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorrelationEntry {
    pub strategy_a: String,
    pub strategy_b: String,
    pub correlation: f64,
    pub sample_count: usize,
}

/// Monitors rolling correlation between strategy returns.
pub struct CorrelationMonitor {
    /// Rolling return windows per strategy.
    returns: Mutex<HashMap<String, Vec<f64>>>,
    /// Max window size for correlation calculation.
    window_size: usize,
}

impl CorrelationMonitor {
    pub fn new(window_size: usize) -> Self {
        Self {
            returns: Mutex::new(HashMap::new()),
            window_size,
        }
    }

    /// Push a return observation for a strategy.
    pub fn push(&self, strategy_id: &str, return_pct: f64) {
        let mut returns = self.returns.lock().unwrap_or_else(|p| p.into_inner());
        let window = returns.entry(strategy_id.to_string()).or_default();
        window.push(return_pct);
        if window.len() > self.window_size {
            window.remove(0);
        }
    }

    /// Compute pairwise correlation matrix for given strategy IDs.
    pub fn compute_matrix(&self, strategy_ids: &[String]) -> Vec<CorrelationEntry> {
        let returns = self.returns.lock().unwrap_or_else(|p| p.into_inner());
        let mut entries = Vec::new();

        for i in 0..strategy_ids.len() {
            for j in (i + 1)..strategy_ids.len() {
                let a = &strategy_ids[i];
                let b = &strategy_ids[j];

                let returns_a = returns.get(a);
                let returns_b = returns.get(b);

                if let (Some(ra), Some(rb)) = (returns_a, returns_b) {
                    let n = ra.len().min(rb.len());
                    if n >= 3 {
                        let corr = pearson_correlation(&ra[ra.len() - n..], &rb[rb.len() - n..]);
                        entries.push(CorrelationEntry {
                            strategy_a: a.clone(),
                            strategy_b: b.clone(),
                            correlation: corr,
                            sample_count: n,
                        });
                    }
                }
            }
        }

        entries
    }
}

fn pearson_correlation(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len().min(y.len());
    if n < 2 {
        return 0.0;
    }

    let mean_x = x[..n].iter().sum::<f64>() / n as f64;
    let mean_y = y[..n].iter().sum::<f64>() / n as f64;

    let mut cov = 0.0;
    let mut var_x = 0.0;
    let mut var_y = 0.0;

    for i in 0..n {
        let dx = x[i] - mean_x;
        let dy = y[i] - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }

    let denom = (var_x * var_y).sqrt();
    if denom < 1e-15 {
        0.0
    } else {
        cov / denom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_perfect_positive_correlation() {
        let x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let y = vec![2.0, 4.0, 6.0, 8.0, 10.0];
        let corr = pearson_correlation(&x, &y);
        assert!((corr - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_perfect_negative_correlation() {
        let x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let y = vec![10.0, 8.0, 6.0, 4.0, 2.0];
        let corr = pearson_correlation(&x, &y);
        assert!((corr - (-1.0)).abs() < 1e-10);
    }

    #[test]
    fn test_zero_correlation() {
        let x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let y = vec![1.0, 1.0, 1.0, 1.0, 1.0];
        let corr = pearson_correlation(&x, &y);
        assert!((corr).abs() < 1e-10);
    }

    #[test]
    fn test_monitor_push_and_compute() {
        let monitor = CorrelationMonitor::new(10);
        for i in 0..5 {
            monitor.push("s1", i as f64 * 0.01);
            monitor.push("s2", i as f64 * 0.02);
        }

        let ids = vec!["s1".to_string(), "s2".to_string()];
        let matrix = monitor.compute_matrix(&ids);
        assert_eq!(matrix.len(), 1);
        assert!((matrix[0].correlation - 1.0).abs() < 1e-10); // Perfectly correlated
    }

    #[test]
    fn test_window_rolling() {
        let monitor = CorrelationMonitor::new(3);
        for i in 0..10 {
            monitor.push("s1", i as f64);
        }
        let returns = monitor.returns.lock().unwrap();
        assert_eq!(returns.get("s1").unwrap().len(), 3);
    }
}
