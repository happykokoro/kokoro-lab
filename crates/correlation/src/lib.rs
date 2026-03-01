use dashmap::DashMap;
use factor_core::{AlphaSignal, Direction};
use rustfft::{num_complex::Complex, FftPlanner};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

// ══════════════════════════════════════════════════════════════════
//  Correlation Monitor — detects over-coupled factors
// ══════════════════════════════════════════════════════════════════

const DEFAULT_WINDOW_SIZE: usize = 100;

/// Tracks pairwise factor signal correlation per token.
/// When correlation exceeds a threshold, signals a warning.
pub struct CorrelationMonitor {
    /// (token, factor) → recent signal directions
    histories: DashMap<(String, String), VecDeque<f64>>,
    window_size: usize,
    threshold: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorrelationEntry {
    pub factor_a: String,
    pub factor_b: String,
    pub token_mint: String,
    pub correlation: f64,
    pub warning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorrelationMatrix {
    pub entries: Vec<CorrelationEntry>,
    pub timestamp: i64,
}

impl CorrelationMonitor {
    pub fn new(threshold: f64) -> Self {
        Self {
            histories: DashMap::new(),
            window_size: DEFAULT_WINDOW_SIZE,
            threshold,
        }
    }

    pub fn with_window_size(mut self, size: usize) -> Self {
        self.window_size = size;
        self
    }

    /// Record a signal for correlation tracking.
    pub fn record(&self, signal: &AlphaSignal) {
        let key = (signal.token_mint.clone(), signal.factor_name.clone());
        let value = direction_to_f64(signal.direction);

        let mut entry = self.histories.entry(key).or_default();
        entry.push_back(value);
        if entry.len() > self.window_size {
            entry.pop_front();
        }
    }

    /// Compute the full correlation matrix for a given token.
    /// Uses FFT-based cross-correlation: precomputes FFT per factor,
    /// then derives pairwise correlations via conjugate multiplication.
    pub fn matrix(&self, token_mint: &str) -> CorrelationMatrix {
        let factor_names: Vec<String> = self
            .histories
            .iter()
            .filter(|e| e.key().0 == token_mint)
            .map(|e| e.key().1.clone())
            .collect();

        // Precompute per-factor stats and FFT
        struct FactorData {
            fft: Vec<Complex<f64>>,
            variance: f64,
            mean: f64,
        }

        let mut planner = FftPlanner::<f64>::new();
        let mut factor_data: Vec<Option<FactorData>> = Vec::new();

        for name in &factor_names {
            let key = (token_mint.to_string(), name.clone());
            let data = self.histories.get(&key).and_then(|history| {
                let n = history.len().min(self.window_size);
                if n < 3 {
                    return None;
                }
                let slice: Vec<f64> = history.iter().rev().take(n).copied().collect();
                let mean = slice.iter().sum::<f64>() / n as f64;
                let variance: f64 = slice.iter().map(|x| (x - mean).powi(2)).sum();

                let padded_len = n.next_power_of_two();
                let mut buffer: Vec<Complex<f64>> =
                    slice.iter().map(|&x| Complex::new(x - mean, 0.0)).collect();
                buffer.resize(padded_len, Complex::new(0.0, 0.0));

                let fft = planner.plan_fft_forward(padded_len);
                fft.process(&mut buffer);
                Some(FactorData {
                    fft: buffer,
                    variance,
                    mean,
                })
            });
            factor_data.push(data);
        }

        // Pairwise correlation via FFT cross-correlation
        let mut entries = Vec::new();
        for i in 0..factor_names.len() {
            for j in (i + 1)..factor_names.len() {
                let corr = match (&factor_data[i], &factor_data[j]) {
                    (Some(a), Some(b)) => {
                        if a.variance == 0.0 && b.variance == 0.0 {
                            // Both constant: correlated if same value
                            if (a.mean - b.mean).abs() < f64::EPSILON {
                                1.0
                            } else {
                                0.0
                            }
                        } else if a.variance == 0.0 || b.variance == 0.0 {
                            0.0
                        } else {
                            let mut cross: Vec<Complex<f64>> = a
                                .fft
                                .iter()
                                .zip(b.fft.iter())
                                .map(|(fa, fb)| fa * fb.conj())
                                .collect();
                            let ifft = planner.plan_fft_inverse(cross.len());
                            ifft.process(&mut cross);
                            let cross_corr_zero = cross[0].re / cross.len() as f64;
                            cross_corr_zero / (a.variance.sqrt() * b.variance.sqrt())
                        }
                    }
                    _ => 0.0,
                };

                entries.push(CorrelationEntry {
                    factor_a: factor_names[i].clone(),
                    factor_b: factor_names[j].clone(),
                    token_mint: token_mint.to_string(),
                    correlation: corr,
                    warning: corr.abs() > self.threshold,
                });
            }
        }

        CorrelationMatrix {
            entries,
            timestamp: chrono::Utc::now().timestamp(),
        }
    }

    /// Check if two factors are highly correlated for a token.
    pub fn are_correlated(&self, token_mint: &str, factor_a: &str, factor_b: &str) -> bool {
        let key_a = (token_mint.to_string(), factor_a.to_string());
        let key_b = (token_mint.to_string(), factor_b.to_string());

        match (self.histories.get(&key_a), self.histories.get(&key_b)) {
            (Some(a), Some(b)) => pearson_correlation(a.value(), b.value()).abs() > self.threshold,
            _ => false,
        }
    }

    /// Get weight reduction factor for correlated signals.
    /// Returns 1.0 (no reduction) if uncorrelated, or a value < 1.0 if correlated.
    pub fn weight_adjustment(
        &self,
        token_mint: &str,
        factor_name: &str,
        other_factors: &[&str],
    ) -> f64 {
        let mut max_corr = 0.0f64;

        for other in other_factors {
            if *other == factor_name {
                continue;
            }
            let key_a = (token_mint.to_string(), factor_name.to_string());
            let key_b = (token_mint.to_string(), other.to_string());

            if let (Some(a), Some(b)) = (self.histories.get(&key_a), self.histories.get(&key_b)) {
                let corr = pearson_correlation(a.value(), b.value()).abs();
                max_corr = max_corr.max(corr);
            }
        }

        if max_corr > self.threshold {
            // Reduce weight proportional to correlation above threshold
            1.0 - (max_corr - self.threshold) / (1.0 - self.threshold)
        } else {
            1.0
        }
    }
}

fn direction_to_f64(dir: Direction) -> f64 {
    match dir {
        Direction::Buy => 1.0,
        Direction::Sell => -1.0,
        Direction::Hold => 0.0,
    }
}

fn pearson_correlation(a: &VecDeque<f64>, b: &VecDeque<f64>) -> f64 {
    let n = a.len().min(b.len());
    if n < 3 {
        return 0.0;
    }

    let a_slice: Vec<f64> = a.iter().rev().take(n).copied().collect();
    let b_slice: Vec<f64> = b.iter().rev().take(n).copied().collect();

    let mean_a: f64 = a_slice.iter().sum::<f64>() / n as f64;
    let mean_b: f64 = b_slice.iter().sum::<f64>() / n as f64;

    let mut cov = 0.0;
    let mut var_a = 0.0;
    let mut var_b = 0.0;

    for i in 0..n {
        let da = a_slice[i] - mean_a;
        let db = b_slice[i] - mean_b;
        cov += da * db;
        var_a += da * da;
        var_b += db * db;
    }

    if var_a == 0.0 || var_b == 0.0 {
        // Both constant and equal → perfectly correlated
        // Both constant but different → uncorrelated
        if var_a == 0.0 && var_b == 0.0 {
            return if (mean_a - mean_b).abs() < f64::EPSILON {
                1.0
            } else {
                0.0
            };
        }
        return 0.0;
    }

    cov / (var_a.sqrt() * var_b.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use factor_core::AlphaSignal;

    fn make_signal(factor: &str, token: &str, dir: Direction) -> AlphaSignal {
        AlphaSignal::new(factor, token, dir, 0.8, 120)
    }

    #[test]
    fn test_perfectly_correlated_factors() {
        let monitor = CorrelationMonitor::new(0.7).with_window_size(10);

        // Both factors always agree
        for _ in 0..10 {
            monitor.record(&make_signal("f1", "SOL", Direction::Buy));
            monitor.record(&make_signal("f2", "SOL", Direction::Buy));
        }

        assert!(monitor.are_correlated("SOL", "f1", "f2"));

        let matrix = monitor.matrix("SOL");
        assert_eq!(matrix.entries.len(), 1);
        assert!(matrix.entries[0].correlation > 0.9);
        assert!(matrix.entries[0].warning);
    }

    #[test]
    fn test_uncorrelated_factors() {
        let monitor = CorrelationMonitor::new(0.7).with_window_size(20);

        // f1: Buy,Sell,Buy,Sell,...  f2: Buy,Buy,Sell,Sell,Buy,Buy,...
        // These patterns have low correlation
        let f1_dirs = [Direction::Buy, Direction::Sell];
        let f2_dirs = [
            Direction::Buy,
            Direction::Buy,
            Direction::Sell,
            Direction::Sell,
        ];
        for i in 0..20 {
            monitor.record(&make_signal("f1", "SOL", f1_dirs[i % 2]));
            monitor.record(&make_signal("f2", "SOL", f2_dirs[i % 4]));
        }

        assert!(!monitor.are_correlated("SOL", "f1", "f2"));
    }

    #[test]
    fn test_weight_adjustment() {
        let monitor = CorrelationMonitor::new(0.7).with_window_size(20);

        // Both factors agree: varying Buy/Sell/Buy/Sell pattern, same for both
        let dirs = [Direction::Buy, Direction::Sell];
        for i in 0..20 {
            monitor.record(&make_signal("f1", "SOL", dirs[i % 2]));
            monitor.record(&make_signal("f2", "SOL", dirs[i % 2]));
        }

        let adj = monitor.weight_adjustment("SOL", "f1", &["f2"]);
        assert!(adj < 1.0, "correlated factor should have reduced weight");
    }

    #[test]
    fn test_independent_tokens() {
        let monitor = CorrelationMonitor::new(0.7).with_window_size(10);

        for _ in 0..10 {
            monitor.record(&make_signal("f1", "SOL", Direction::Buy));
            monitor.record(&make_signal("f1", "ETH", Direction::Sell));
        }

        // Different tokens shouldn't cross-correlate
        let matrix = monitor.matrix("SOL");
        assert!(matrix.entries.is_empty()); // only 1 factor for SOL
    }

    #[test]
    fn test_empty_correlation() {
        let monitor = CorrelationMonitor::new(0.7);
        assert!(!monitor.are_correlated("SOL", "f1", "f2"));
        let matrix = monitor.matrix("SOL");
        assert!(matrix.entries.is_empty());
    }
}
