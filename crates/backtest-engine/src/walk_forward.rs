use crate::runner::{BacktestConfig, BacktestRunner, SignalGenerator};
use crate::types::{BacktestResult, PriceBar};
use serde::{Deserialize, Serialize};

/// Configuration for walk-forward analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalkForwardConfig {
    /// Total bars in each training window.
    pub train_bars: usize,
    /// Total bars in each test window.
    pub test_bars: usize,
    /// Step size (how many bars to advance between windows).
    pub step_bars: usize,
}

impl Default for WalkForwardConfig {
    fn default() -> Self {
        Self {
            train_bars: 200,
            test_bars: 50,
            step_bars: 50,
        }
    }
}

/// Result of a single walk-forward window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowResult {
    pub window_index: usize,
    pub train_start: i64,
    pub train_end: i64,
    pub test_start: i64,
    pub test_end: i64,
    pub train_result: BacktestResult,
    pub test_result: BacktestResult,
}

/// Aggregated walk-forward analysis result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalkForwardResult {
    pub windows: Vec<WindowResult>,
    pub aggregate_sharpe: f64,
    pub aggregate_pnl: f64,
    pub aggregate_win_rate: f64,
    pub aggregate_max_drawdown: f64,
    pub walk_forward_efficiency: f64,
    pub total_windows: usize,
}

/// Walk-forward analyzer that tests out-of-sample performance.
pub struct WalkForwardAnalyzer {
    config: WalkForwardConfig,
}

impl WalkForwardAnalyzer {
    pub fn new(config: WalkForwardConfig) -> Self {
        Self { config }
    }

    /// Run walk-forward analysis.
    /// `build_generator` takes the training bars and returns a signal generator optimized on them.
    pub fn analyze<F>(
        &self,
        bars: &[PriceBar],
        backtest_config: &BacktestConfig,
        build_generator: F,
    ) -> WalkForwardResult
    where
        F: Fn(&[PriceBar]) -> SignalGenerator,
    {
        let total_needed = self.config.train_bars + self.config.test_bars;
        if bars.len() < total_needed {
            return WalkForwardResult {
                windows: vec![],
                aggregate_sharpe: 0.0,
                aggregate_pnl: 0.0,
                aggregate_win_rate: 0.0,
                aggregate_max_drawdown: 0.0,
                walk_forward_efficiency: 0.0,
                total_windows: 0,
            };
        }

        let mut windows = Vec::new();
        let mut start = 0;
        let mut window_index = 0;

        while start + total_needed <= bars.len() {
            let train_end = start + self.config.train_bars;
            let test_end = (train_end + self.config.test_bars).min(bars.len());

            let train_bars = &bars[start..train_end];
            let test_bars = &bars[train_end..test_end];

            // Train: optimize on training data
            let generator = build_generator(train_bars);

            // Run backtest on both train and test sets
            let train_runner = BacktestRunner::new(backtest_config.clone());
            let test_runner = BacktestRunner::new(backtest_config.clone());

            let train_result = train_runner.run(train_bars, &generator);
            let test_result = test_runner.run(test_bars, &generator);

            windows.push(WindowResult {
                window_index,
                train_start: train_bars.first().map(|b| b.timestamp).unwrap_or(0),
                train_end: train_bars.last().map(|b| b.timestamp).unwrap_or(0),
                test_start: test_bars.first().map(|b| b.timestamp).unwrap_or(0),
                test_end: test_bars.last().map(|b| b.timestamp).unwrap_or(0),
                train_result,
                test_result,
            });

            start += self.config.step_bars;
            window_index += 1;
        }

        // Aggregate statistics
        let total_windows = windows.len();
        if total_windows == 0 {
            return WalkForwardResult {
                windows,
                aggregate_sharpe: 0.0,
                aggregate_pnl: 0.0,
                aggregate_win_rate: 0.0,
                aggregate_max_drawdown: 0.0,
                walk_forward_efficiency: 0.0,
                total_windows: 0,
            };
        }

        let aggregate_pnl: f64 = windows.iter().map(|w| w.test_result.total_pnl).sum();
        let aggregate_sharpe = windows
            .iter()
            .map(|w| w.test_result.sharpe_ratio)
            .sum::<f64>()
            / total_windows as f64;

        let total_test_trades: usize = windows.iter().map(|w| w.test_result.total_trades).sum();
        let total_test_wins: usize = windows.iter().map(|w| w.test_result.winning_trades).sum();
        let aggregate_win_rate = if total_test_trades > 0 {
            total_test_wins as f64 / total_test_trades as f64
        } else {
            0.0
        };

        let aggregate_max_drawdown = windows
            .iter()
            .map(|w| w.test_result.max_drawdown)
            .fold(0.0_f64, f64::max);

        // Walk-forward efficiency: ratio of out-of-sample to in-sample performance
        let train_sharpe_avg = windows
            .iter()
            .map(|w| w.train_result.sharpe_ratio)
            .sum::<f64>()
            / total_windows as f64;
        let walk_forward_efficiency = if train_sharpe_avg.abs() > 1e-10 {
            aggregate_sharpe / train_sharpe_avg
        } else {
            0.0
        };

        WalkForwardResult {
            windows,
            aggregate_sharpe,
            aggregate_pnl,
            aggregate_win_rate,
            aggregate_max_drawdown,
            walk_forward_efficiency,
            total_windows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_bars(n: usize) -> Vec<PriceBar> {
        (0..n)
            .map(|i| {
                let price = 100.0 + (i as f64 * 0.1).sin() * 5.0;
                PriceBar {
                    timestamp: 1000 + i as i64 * 60,
                    open: price,
                    high: price + 1.0,
                    low: price - 1.0,
                    close: price,
                    volume: 1000.0,
                }
            })
            .collect()
    }

    #[test]
    fn test_walk_forward_basic() {
        let bars = make_bars(500);
        let config = WalkForwardConfig {
            train_bars: 100,
            test_bars: 50,
            step_bars: 50,
        };
        let analyzer = WalkForwardAnalyzer::new(config);
        let bt_config = BacktestConfig::default();

        let result = analyzer.analyze(&bars, &bt_config, |_train_bars| {
            Box::new(|_bars: &[PriceBar], i: usize| {
                use crate::runner::BacktestSignal;
                use crate::types::TradeDirection;
                if i.is_multiple_of(20) {
                    vec![BacktestSignal {
                        bar_index: i,
                        direction: TradeDirection::Buy,
                        confidence: 0.7,
                        factor_name: None,
                    }]
                } else {
                    vec![]
                }
            })
        });

        assert!(result.total_windows > 0);
        assert_eq!(result.windows.len(), result.total_windows);
    }

    #[test]
    fn test_walk_forward_insufficient_data() {
        let bars = make_bars(10);
        let config = WalkForwardConfig {
            train_bars: 100,
            test_bars: 50,
            step_bars: 50,
        };
        let analyzer = WalkForwardAnalyzer::new(config);
        let bt_config = BacktestConfig::default();

        let result = analyzer.analyze(&bars, &bt_config, |_| {
            Box::new(|_: &[PriceBar], _: usize| vec![])
        });

        assert_eq!(result.total_windows, 0);
    }
}
