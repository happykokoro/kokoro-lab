use crate::types::{BacktestResult, BacktestTrade, PriceBar, TradeDirection};
use serde::{Deserialize, Serialize};

/// Configuration for a backtest run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestConfig {
    /// Initial portfolio equity in SOL.
    pub initial_equity: f64,
    /// Simulated slippage in basis points.
    pub slippage_bps: u32,
    /// Trading fee in basis points.
    pub fee_bps: u32,
    /// Position size as fraction of equity (0.0-1.0).
    pub position_size_pct: f64,
    /// Stop-loss percentage (negative, e.g., -0.05 for 5%).
    pub stop_loss_pct: Option<f64>,
    /// Take-profit percentage (positive, e.g., 0.10 for 10%).
    pub take_profit_pct: Option<f64>,
}

impl Default for BacktestConfig {
    fn default() -> Self {
        Self {
            initial_equity: 10.0,
            slippage_bps: 30,
            fee_bps: 25,
            position_size_pct: 0.10,
            stop_loss_pct: Some(-0.05),
            take_profit_pct: Some(0.10),
        }
    }
}

/// Signal produced by a strategy for the backtest runner.
#[derive(Debug, Clone)]
pub struct BacktestSignal {
    pub bar_index: usize,
    pub direction: TradeDirection,
    pub confidence: f64,
    pub factor_name: Option<String>,
}

/// Callback type for signal generation.
/// Given the price bars up to the current index, produce zero or more signals.
pub type SignalGenerator = Box<dyn Fn(&[PriceBar], usize) -> Vec<BacktestSignal> + Send>;

/// Runs a backtest over a series of price bars.
pub struct BacktestRunner {
    config: BacktestConfig,
}

impl BacktestRunner {
    pub fn new(config: BacktestConfig) -> Self {
        Self { config }
    }

    /// Run a backtest with a custom signal generator.
    pub fn run(&self, bars: &[PriceBar], generate_signals: &SignalGenerator) -> BacktestResult {
        let mut trades = Vec::new();
        let mut equity = self.config.initial_equity;
        let mut position: Option<OpenPosition> = None;

        let cost_bps = self.config.slippage_bps + self.config.fee_bps;

        for i in 1..bars.len() {
            let bar = &bars[i];

            // Check existing position for stop-loss / take-profit
            if let Some(ref pos) = position {
                let pnl_pct = match pos.direction {
                    TradeDirection::Buy => (bar.close - pos.entry_price) / pos.entry_price,
                    TradeDirection::Sell => (pos.entry_price - bar.close) / pos.entry_price,
                };

                let should_close = self.config.stop_loss_pct.is_some_and(|sl| pnl_pct <= sl)
                    || self.config.take_profit_pct.is_some_and(|tp| pnl_pct >= tp);

                if should_close {
                    let exit_cost = pos.size_sol * (cost_bps as f64 / 10000.0);
                    let raw_pnl = pos.size_sol * pnl_pct;
                    let net_pnl = raw_pnl - exit_cost;

                    trades.push(BacktestTrade {
                        entry_time: pos.entry_time,
                        exit_time: bar.timestamp,
                        direction: pos.direction,
                        entry_price: pos.entry_price,
                        exit_price: bar.close,
                        size_sol: pos.size_sol,
                        pnl: net_pnl,
                        pnl_pct: if pos.size_sol > 0.0 {
                            net_pnl / pos.size_sol
                        } else {
                            0.0
                        },
                        factor_name: pos.factor_name.clone(),
                    });
                    equity += net_pnl;
                    position = None;
                }
            }

            // Generate new signals if no position open
            if position.is_none() {
                let signals = generate_signals(bars, i);
                if let Some(signal) = signals.into_iter().max_by(|a, b| {
                    a.confidence
                        .partial_cmp(&b.confidence)
                        .unwrap_or(std::cmp::Ordering::Equal)
                }) {
                    let size_sol = equity * self.config.position_size_pct;
                    if size_sol > 0.001 {
                        let entry_cost = size_sol * (cost_bps as f64 / 10000.0);
                        equity -= entry_cost;
                        position = Some(OpenPosition {
                            direction: signal.direction,
                            entry_price: bar.close,
                            entry_time: bar.timestamp,
                            size_sol,
                            factor_name: signal.factor_name,
                        });
                    }
                }
            }
        }

        // Close any remaining position at last bar
        if let Some(pos) = position {
            if let Some(last_bar) = bars.last() {
                let pnl_pct = match pos.direction {
                    TradeDirection::Buy => (last_bar.close - pos.entry_price) / pos.entry_price,
                    TradeDirection::Sell => (pos.entry_price - last_bar.close) / pos.entry_price,
                };
                let exit_cost = pos.size_sol * (cost_bps as f64 / 10000.0);
                let net_pnl = pos.size_sol * pnl_pct - exit_cost;
                trades.push(BacktestTrade {
                    entry_time: pos.entry_time,
                    exit_time: last_bar.timestamp,
                    direction: pos.direction,
                    entry_price: pos.entry_price,
                    exit_price: last_bar.close,
                    size_sol: pos.size_sol,
                    pnl: net_pnl,
                    pnl_pct: if pos.size_sol > 0.0 {
                        net_pnl / pos.size_sol
                    } else {
                        0.0
                    },
                    factor_name: pos.factor_name,
                });
            }
        }

        BacktestResult::from_trades(trades, self.config.initial_equity)
    }
}

struct OpenPosition {
    direction: TradeDirection,
    entry_price: f64,
    entry_time: i64,
    size_sol: f64,
    factor_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bars(n: usize, trend: f64) -> Vec<PriceBar> {
        let mut bars = Vec::with_capacity(n);
        let mut price = 100.0;
        for i in 0..n {
            let noise = ((i as f64 * 0.7).sin()) * 2.0;
            price += trend + noise;
            bars.push(PriceBar {
                timestamp: 1000 + i as i64 * 60,
                open: price - 0.5,
                high: price + 1.0,
                low: price - 1.0,
                close: price,
                volume: 1000.0,
            });
        }
        bars
    }

    #[test]
    fn test_runner_uptrend() {
        let bars = sample_bars(100, 0.5);
        let config = BacktestConfig {
            initial_equity: 10.0,
            slippage_bps: 10,
            fee_bps: 10,
            position_size_pct: 0.10,
            stop_loss_pct: Some(-0.05),
            take_profit_pct: Some(0.03),
        };
        let runner = BacktestRunner::new(config);
        let gen: SignalGenerator = Box::new(|_bars, i| {
            if i % 10 == 0 {
                vec![BacktestSignal {
                    bar_index: i,
                    direction: TradeDirection::Buy,
                    confidence: 0.8,
                    factor_name: Some("trend".into()),
                }]
            } else {
                vec![]
            }
        });
        let result = runner.run(&bars, &gen);
        assert!(result.total_trades > 0);
        assert!(result.total_pnl > 0.0, "uptrend should be profitable");
    }

    #[test]
    fn test_runner_no_signals() {
        let bars = sample_bars(50, 0.0);
        let runner = BacktestRunner::new(BacktestConfig::default());
        let gen: SignalGenerator = Box::new(|_, _| vec![]);
        let result = runner.run(&bars, &gen);
        assert_eq!(result.total_trades, 0);
    }
}
