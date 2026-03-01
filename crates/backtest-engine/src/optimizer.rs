use crate::runner::{BacktestConfig, BacktestRunner, SignalGenerator};
use crate::types::{BacktestResult, PriceBar};
use rand::Rng;
use serde::{Deserialize, Serialize};

/// A parameter range for optimization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterRange {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl ParameterRange {
    pub fn values(&self) -> Vec<f64> {
        let mut vals = vec![];
        let mut v = self.min;
        while v <= self.max + 1e-10 {
            vals.push(v);
            v += self.step;
        }
        vals
    }
}

/// Search strategy for optimization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SearchStrategy {
    Grid,
    Random { iterations: usize },
}

/// Result of a parameter optimization run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationResult {
    pub best_params: Vec<(String, f64)>,
    pub best_sharpe: f64,
    pub best_result: BacktestResult,
    pub all_results: Vec<OptimizationEntry>,
    pub total_combinations: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationEntry {
    pub params: Vec<(String, f64)>,
    pub sharpe: f64,
    pub total_pnl: f64,
    pub max_drawdown: f64,
    pub win_rate: f64,
}

/// Parameter optimizer using grid or random search.
pub struct ParameterOptimizer {
    ranges: Vec<ParameterRange>,
    strategy: SearchStrategy,
}

impl ParameterOptimizer {
    pub fn new(ranges: Vec<ParameterRange>, strategy: SearchStrategy) -> Self {
        Self { ranges, strategy }
    }

    /// Run optimization. The `build_config` callback maps parameter values to a BacktestConfig,
    /// and `build_generator` creates a signal generator for those parameters.
    pub fn optimize<F, G>(
        &self,
        bars: &[PriceBar],
        build_config: F,
        build_generator: G,
    ) -> OptimizationResult
    where
        F: Fn(&[(String, f64)]) -> BacktestConfig,
        G: Fn(&[(String, f64)]) -> SignalGenerator,
    {
        let param_sets = match &self.strategy {
            SearchStrategy::Grid => self.grid_params(),
            SearchStrategy::Random { iterations } => self.random_params(*iterations),
        };

        let total_combinations = param_sets.len();
        let mut all_results = Vec::with_capacity(total_combinations);
        let mut best_sharpe = f64::NEG_INFINITY;
        let mut best_params = vec![];
        let mut best_result = BacktestResult::from_trades(vec![], 10.0);

        for params in &param_sets {
            let config = build_config(params);
            let gen = build_generator(params);
            let runner = BacktestRunner::new(config);
            let result = runner.run(bars, &gen);

            let entry = OptimizationEntry {
                params: params.clone(),
                sharpe: result.sharpe_ratio,
                total_pnl: result.total_pnl,
                max_drawdown: result.max_drawdown,
                win_rate: result.win_rate,
            };

            if result.sharpe_ratio > best_sharpe {
                best_sharpe = result.sharpe_ratio;
                best_params = params.clone();
                best_result = result;
            }

            all_results.push(entry);
        }

        OptimizationResult {
            best_params,
            best_sharpe,
            best_result,
            all_results,
            total_combinations,
        }
    }

    fn grid_params(&self) -> Vec<Vec<(String, f64)>> {
        let value_sets: Vec<Vec<f64>> = self.ranges.iter().map(|r| r.values()).collect();
        let mut combinations = vec![vec![]];

        for (i, values) in value_sets.iter().enumerate() {
            let mut new_combinations = vec![];
            for combo in &combinations {
                for &val in values {
                    let mut new_combo = combo.clone();
                    new_combo.push((self.ranges[i].name.clone(), val));
                    new_combinations.push(new_combo);
                }
            }
            combinations = new_combinations;
        }

        combinations
    }

    fn random_params(&self, iterations: usize) -> Vec<Vec<(String, f64)>> {
        let mut rng = rand::thread_rng();
        (0..iterations)
            .map(|_| {
                self.ranges
                    .iter()
                    .map(|r| {
                        let steps = ((r.max - r.min) / r.step).round() as usize;
                        let step_idx = rng.gen_range(0..=steps);
                        let val = r.min + step_idx as f64 * r.step;
                        (r.name.clone(), val.min(r.max))
                    })
                    .collect()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parameter_range_values() {
        let range = ParameterRange {
            name: "threshold".into(),
            min: 0.5,
            max: 0.9,
            step: 0.1,
        };
        let vals = range.values();
        assert_eq!(vals.len(), 5);
        assert!((vals[0] - 0.5).abs() < 1e-10);
        assert!((vals[4] - 0.9).abs() < 1e-10);
    }

    #[test]
    fn test_grid_combinations() {
        let ranges = vec![
            ParameterRange {
                name: "a".into(),
                min: 1.0,
                max: 2.0,
                step: 1.0,
            },
            ParameterRange {
                name: "b".into(),
                min: 10.0,
                max: 20.0,
                step: 10.0,
            },
        ];
        let opt = ParameterOptimizer::new(ranges, SearchStrategy::Grid);
        let params = opt.grid_params();
        assert_eq!(params.len(), 4); // 2 * 2
    }

    #[test]
    fn test_random_params_count() {
        let ranges = vec![ParameterRange {
            name: "x".into(),
            min: 0.0,
            max: 1.0,
            step: 0.1,
        }];
        let opt = ParameterOptimizer::new(ranges, SearchStrategy::Random { iterations: 50 });
        let params = opt.random_params(50);
        assert_eq!(params.len(), 50);
    }
}
