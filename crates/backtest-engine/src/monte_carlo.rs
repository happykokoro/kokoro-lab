use crate::types::BacktestTrade;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

/// Configuration for Monte Carlo simulation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonteCarloConfig {
    /// Number of simulation paths.
    pub num_simulations: usize,
    /// Initial equity for each path.
    pub initial_equity: f64,
    /// Confidence levels to report (e.g., [0.05, 0.25, 0.50, 0.75, 0.95]).
    pub percentiles: Vec<f64>,
}

impl Default for MonteCarloConfig {
    fn default() -> Self {
        Self {
            num_simulations: 1000,
            initial_equity: 10.0,
            percentiles: vec![0.05, 0.25, 0.50, 0.75, 0.95],
        }
    }
}

/// Result of Monte Carlo simulation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonteCarloResult {
    pub num_simulations: usize,
    pub num_trades: usize,
    /// Final equity percentiles (key = percentile label, value = equity).
    pub equity_percentiles: Vec<PercentileValue>,
    /// Max drawdown percentiles.
    pub drawdown_percentiles: Vec<PercentileValue>,
    /// Distribution of final P&L across simulations.
    pub pnl_distribution: PnlDistribution,
    /// Probability of profit (final equity > initial).
    pub probability_of_profit: f64,
    /// Probability of ruin (equity drops below threshold).
    pub probability_of_ruin: f64,
    /// Ruin threshold used (fraction of initial equity).
    pub ruin_threshold: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PercentileValue {
    pub percentile: f64,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PnlDistribution {
    pub mean: f64,
    pub median: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
}

/// Monte Carlo simulator using trade resampling (bootstrap).
pub struct MonteCarloSimulator {
    config: MonteCarloConfig,
}

impl MonteCarloSimulator {
    pub fn new(config: MonteCarloConfig) -> Self {
        Self { config }
    }

    /// Run Monte Carlo simulation by resampling from historical trades.
    /// Each simulation path randomly samples `trades.len()` trades with replacement.
    pub fn simulate(&self, trades: &[BacktestTrade]) -> MonteCarloResult {
        if trades.is_empty() {
            return MonteCarloResult {
                num_simulations: self.config.num_simulations,
                num_trades: 0,
                equity_percentiles: vec![],
                drawdown_percentiles: vec![],
                pnl_distribution: PnlDistribution {
                    mean: 0.0,
                    median: 0.0,
                    std_dev: 0.0,
                    min: 0.0,
                    max: 0.0,
                },
                probability_of_profit: 0.0,
                probability_of_ruin: 0.0,
                ruin_threshold: 0.5,
            };
        }

        let mut rng = rand::thread_rng();
        let n_trades = trades.len();
        let initial = self.config.initial_equity;
        let ruin_threshold = 0.5; // Ruin = losing 50% of initial equity

        let mut final_equities = Vec::with_capacity(self.config.num_simulations);
        let mut max_drawdowns = Vec::with_capacity(self.config.num_simulations);
        let mut ruin_count = 0_usize;

        for _ in 0..self.config.num_simulations {
            let mut equity = initial;
            let mut peak = initial;
            let mut max_dd = 0.0_f64;
            let mut ruined = false;

            // Resample trades with replacement
            for _ in 0..n_trades {
                let trade = trades.choose(&mut rng).unwrap();
                equity += trade.pnl;

                if equity > peak {
                    peak = equity;
                }
                let dd = if peak > 0.0 {
                    (peak - equity) / peak
                } else {
                    0.0
                };
                max_dd = max_dd.max(dd);

                if equity < initial * ruin_threshold {
                    ruined = true;
                }
            }

            final_equities.push(equity);
            max_drawdowns.push(max_dd);
            if ruined {
                ruin_count += 1;
            }
        }

        // Sort for percentile calculation
        final_equities.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        max_drawdowns.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let equity_percentiles = self
            .config
            .percentiles
            .iter()
            .map(|&p| PercentileValue {
                percentile: p,
                value: percentile_value(&final_equities, p),
            })
            .collect();

        let drawdown_percentiles = self
            .config
            .percentiles
            .iter()
            .map(|&p| PercentileValue {
                percentile: p,
                value: percentile_value(&max_drawdowns, p),
            })
            .collect();

        let pnl_values: Vec<f64> = final_equities.iter().map(|e| e - initial).collect();
        let mean_pnl = pnl_values.iter().sum::<f64>() / pnl_values.len() as f64;
        let variance = pnl_values
            .iter()
            .map(|p| (p - mean_pnl).powi(2))
            .sum::<f64>()
            / pnl_values.len() as f64;
        let median_pnl = if pnl_values.is_empty() {
            0.0
        } else {
            pnl_values[pnl_values.len() / 2]
        };

        let profitable_count = final_equities.iter().filter(|&&e| e > initial).count();

        MonteCarloResult {
            num_simulations: self.config.num_simulations,
            num_trades: n_trades,
            equity_percentiles,
            drawdown_percentiles,
            pnl_distribution: PnlDistribution {
                mean: mean_pnl,
                median: median_pnl,
                std_dev: variance.sqrt(),
                min: pnl_values.first().copied().unwrap_or(0.0),
                max: pnl_values.last().copied().unwrap_or(0.0),
            },
            probability_of_profit: profitable_count as f64 / self.config.num_simulations as f64,
            probability_of_ruin: ruin_count as f64 / self.config.num_simulations as f64,
            ruin_threshold,
        }
    }
}

fn percentile_value(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (p * (sorted.len() - 1) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TradeDirection;

    fn sample_trades() -> Vec<BacktestTrade> {
        vec![
            BacktestTrade {
                entry_time: 1000,
                exit_time: 2000,
                direction: TradeDirection::Buy,
                entry_price: 100.0,
                exit_price: 105.0,
                size_sol: 1.0,
                pnl: 0.05,
                pnl_pct: 0.05,
                factor_name: None,
            },
            BacktestTrade {
                entry_time: 2000,
                exit_time: 3000,
                direction: TradeDirection::Buy,
                entry_price: 105.0,
                exit_price: 102.0,
                size_sol: 1.0,
                pnl: -0.03,
                pnl_pct: -0.03,
                factor_name: None,
            },
            BacktestTrade {
                entry_time: 3000,
                exit_time: 4000,
                direction: TradeDirection::Buy,
                entry_price: 102.0,
                exit_price: 108.0,
                size_sol: 1.0,
                pnl: 0.06,
                pnl_pct: 0.06,
                factor_name: None,
            },
            BacktestTrade {
                entry_time: 4000,
                exit_time: 5000,
                direction: TradeDirection::Sell,
                entry_price: 108.0,
                exit_price: 110.0,
                size_sol: 1.0,
                pnl: -0.02,
                pnl_pct: -0.02,
                factor_name: None,
            },
        ]
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_monte_carlo_basic() {
        let trades = sample_trades();
        let config = MonteCarloConfig {
            num_simulations: 500,
            initial_equity: 10.0,
            percentiles: vec![0.05, 0.50, 0.95],
        };
        let sim = MonteCarloSimulator::new(config);
        let result = sim.simulate(&trades);

        assert_eq!(result.num_simulations, 500);
        assert_eq!(result.num_trades, 4);
        assert_eq!(result.equity_percentiles.len(), 3);
        assert!(result.probability_of_profit >= 0.0 && result.probability_of_profit <= 1.0);
    }

    #[test]
    fn test_monte_carlo_empty_trades() {
        let sim = MonteCarloSimulator::new(MonteCarloConfig::default());
        let result = sim.simulate(&[]);
        assert_eq!(result.num_trades, 0);
        assert_eq!(result.probability_of_profit, 0.0);
    }

    #[test]
    fn test_percentile_calculation() {
        let sorted = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        let p50 = super::percentile_value(&sorted, 0.5);
        assert!((p50 - 5.5).abs() < 1.1); // Approximate median
    }
}
