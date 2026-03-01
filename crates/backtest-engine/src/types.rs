use serde::{Deserialize, Serialize};

/// A single price bar used as backtest input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceBar {
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Direction of a trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeDirection {
    Buy,
    Sell,
}

/// A single trade executed during backtest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestTrade {
    pub entry_time: i64,
    pub exit_time: i64,
    pub direction: TradeDirection,
    pub entry_price: f64,
    pub exit_price: f64,
    pub size_sol: f64,
    pub pnl: f64,
    pub pnl_pct: f64,
    pub factor_name: Option<String>,
}

/// Comprehensive backtest result with statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestResult {
    pub total_trades: usize,
    pub winning_trades: usize,
    pub losing_trades: usize,
    pub win_rate: f64,
    pub total_pnl: f64,
    pub max_drawdown: f64,
    pub max_drawdown_duration_secs: i64,
    pub sharpe_ratio: f64,
    pub sortino_ratio: f64,
    pub calmar_ratio: f64,
    pub profit_factor: f64,
    pub avg_trade_pnl: f64,
    pub avg_win: f64,
    pub avg_loss: f64,
    pub largest_win: f64,
    pub largest_loss: f64,
    pub equity_curve: Vec<EquityPoint>,
    pub trades: Vec<BacktestTrade>,
    pub factor_scores: Vec<FactorScore>,
    pub duration_secs: i64,
}

/// A point on the equity curve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquityPoint {
    pub timestamp: i64,
    pub equity: f64,
    pub drawdown: f64,
}

/// Per-factor performance breakdown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorScore {
    pub name: String,
    pub signals: usize,
    pub accuracy: f64,
    pub pnl: f64,
}

impl BacktestResult {
    /// Compute statistics from a list of trades.
    pub fn from_trades(trades: Vec<BacktestTrade>, initial_equity: f64) -> Self {
        let total_trades = trades.len();
        if total_trades == 0 {
            return Self::empty();
        }

        let winning_trades = trades.iter().filter(|t| t.pnl > 0.0).count();
        let losing_trades = trades.iter().filter(|t| t.pnl < 0.0).count();
        let win_rate = winning_trades as f64 / total_trades as f64;

        let total_pnl: f64 = trades.iter().map(|t| t.pnl).sum();
        let avg_trade_pnl = total_pnl / total_trades as f64;

        let wins: Vec<f64> = trades
            .iter()
            .filter(|t| t.pnl > 0.0)
            .map(|t| t.pnl)
            .collect();
        let losses: Vec<f64> = trades
            .iter()
            .filter(|t| t.pnl < 0.0)
            .map(|t| t.pnl)
            .collect();

        let avg_win = if wins.is_empty() {
            0.0
        } else {
            wins.iter().sum::<f64>() / wins.len() as f64
        };
        let avg_loss = if losses.is_empty() {
            0.0
        } else {
            losses.iter().sum::<f64>() / losses.len() as f64
        };

        let largest_win = wins.iter().cloned().fold(0.0_f64, f64::max);
        let largest_loss = losses.iter().cloned().fold(0.0_f64, f64::min);

        let gross_profit: f64 = wins.iter().sum();
        let gross_loss: f64 = losses.iter().map(|l| l.abs()).sum();
        let profit_factor = if gross_loss > 0.0 {
            gross_profit / gross_loss
        } else {
            f64::INFINITY
        };

        // Build equity curve
        let mut equity = initial_equity;
        let mut peak = equity;
        let mut max_drawdown = 0.0_f64;
        let mut max_dd_duration = 0_i64;
        let mut dd_start = trades.first().map(|t| t.entry_time).unwrap_or(0);
        let mut equity_curve = Vec::with_capacity(total_trades + 1);

        equity_curve.push(EquityPoint {
            timestamp: trades.first().map(|t| t.entry_time).unwrap_or(0),
            equity,
            drawdown: 0.0,
        });

        for trade in &trades {
            equity += trade.pnl;
            if equity > peak {
                peak = equity;
                dd_start = trade.exit_time;
            }
            let dd = if peak > 0.0 {
                (peak - equity) / peak
            } else {
                0.0
            };
            if dd > max_drawdown {
                max_drawdown = dd;
                max_dd_duration = trade.exit_time - dd_start;
            }
            equity_curve.push(EquityPoint {
                timestamp: trade.exit_time,
                equity,
                drawdown: dd,
            });
        }

        // Sharpe ratio (annualized, assuming daily returns)
        let returns: Vec<f64> = trades.iter().map(|t| t.pnl_pct).collect();
        let sharpe_ratio = compute_sharpe(&returns);
        let sortino_ratio = compute_sortino(&returns);
        let duration_secs = trades.last().map(|t| t.exit_time).unwrap_or(0)
            - trades.first().map(|t| t.entry_time).unwrap_or(0);
        let annual_return = if duration_secs > 0 {
            (total_pnl / initial_equity) * (365.25 * 86400.0 / duration_secs as f64)
        } else {
            0.0
        };
        let calmar_ratio = if max_drawdown > 0.0 {
            annual_return / max_drawdown
        } else {
            0.0
        };

        // Factor scores
        let mut factor_map: std::collections::HashMap<String, (usize, usize, f64)> =
            std::collections::HashMap::new();
        for trade in &trades {
            let name = trade
                .factor_name
                .clone()
                .unwrap_or_else(|| "unknown".into());
            let entry = factor_map.entry(name).or_insert((0, 0, 0.0));
            entry.0 += 1; // total signals
            if trade.pnl > 0.0 {
                entry.1 += 1;
            } // wins
            entry.2 += trade.pnl; // total pnl
        }
        let factor_scores: Vec<FactorScore> = factor_map
            .into_iter()
            .map(|(name, (signals, wins, pnl))| FactorScore {
                name,
                signals,
                accuracy: if signals > 0 {
                    wins as f64 / signals as f64
                } else {
                    0.0
                },
                pnl,
            })
            .collect();

        Self {
            total_trades,
            winning_trades,
            losing_trades,
            win_rate,
            total_pnl,
            max_drawdown,
            max_drawdown_duration_secs: max_dd_duration,
            sharpe_ratio,
            sortino_ratio,
            calmar_ratio,
            profit_factor,
            avg_trade_pnl,
            avg_win,
            avg_loss,
            largest_win,
            largest_loss,
            equity_curve,
            trades,
            factor_scores,
            duration_secs,
        }
    }

    fn empty() -> Self {
        Self {
            total_trades: 0,
            winning_trades: 0,
            losing_trades: 0,
            win_rate: 0.0,
            total_pnl: 0.0,
            max_drawdown: 0.0,
            max_drawdown_duration_secs: 0,
            sharpe_ratio: 0.0,
            sortino_ratio: 0.0,
            calmar_ratio: 0.0,
            profit_factor: 0.0,
            avg_trade_pnl: 0.0,
            avg_win: 0.0,
            avg_loss: 0.0,
            largest_win: 0.0,
            largest_loss: 0.0,
            equity_curve: vec![],
            trades: vec![],
            factor_scores: vec![],
            duration_secs: 0,
        }
    }
}

fn compute_sharpe(returns: &[f64]) -> f64 {
    if returns.len() < 2 {
        return 0.0;
    }
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let variance =
        returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (returns.len() - 1) as f64;
    let std_dev = variance.sqrt();
    if std_dev < 1e-10 {
        return 0.0;
    }
    // Annualize assuming ~252 trading days
    (mean / std_dev) * (252.0_f64).sqrt()
}

fn compute_sortino(returns: &[f64]) -> f64 {
    if returns.len() < 2 {
        return 0.0;
    }
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let downside_variance = returns
        .iter()
        .filter(|&&r| r < 0.0)
        .map(|r| r.powi(2))
        .sum::<f64>()
        / returns.len() as f64;
    let downside_dev = downside_variance.sqrt();
    if downside_dev < 1e-10 {
        return 0.0;
    }
    (mean / downside_dev) * (252.0_f64).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_result() {
        let result = BacktestResult::from_trades(vec![], 100.0);
        assert_eq!(result.total_trades, 0);
        assert_eq!(result.win_rate, 0.0);
    }

    #[test]
    fn test_single_winning_trade() {
        let trades = vec![BacktestTrade {
            entry_time: 1000,
            exit_time: 2000,
            direction: TradeDirection::Buy,
            entry_price: 100.0,
            exit_price: 110.0,
            size_sol: 1.0,
            pnl: 0.1,
            pnl_pct: 0.10,
            factor_name: Some("momentum".into()),
        }];
        let result = BacktestResult::from_trades(trades, 1.0);
        assert_eq!(result.total_trades, 1);
        assert_eq!(result.winning_trades, 1);
        assert_eq!(result.win_rate, 1.0);
        assert!((result.total_pnl - 0.1).abs() < 1e-6);
    }

    #[test]
    fn test_mixed_trades() {
        let trades = vec![
            BacktestTrade {
                entry_time: 1000,
                exit_time: 2000,
                direction: TradeDirection::Buy,
                entry_price: 100.0,
                exit_price: 110.0,
                size_sol: 1.0,
                pnl: 0.1,
                pnl_pct: 0.10,
                factor_name: Some("alpha".into()),
            },
            BacktestTrade {
                entry_time: 2000,
                exit_time: 3000,
                direction: TradeDirection::Sell,
                entry_price: 110.0,
                exit_price: 115.0,
                size_sol: 1.0,
                pnl: -0.05,
                pnl_pct: -0.045,
                factor_name: Some("alpha".into()),
            },
            BacktestTrade {
                entry_time: 3000,
                exit_time: 4000,
                direction: TradeDirection::Buy,
                entry_price: 115.0,
                exit_price: 125.0,
                size_sol: 1.0,
                pnl: 0.087,
                pnl_pct: 0.087,
                factor_name: Some("beta".into()),
            },
        ];
        let result = BacktestResult::from_trades(trades, 1.0);
        assert_eq!(result.total_trades, 3);
        assert_eq!(result.winning_trades, 2);
        assert_eq!(result.losing_trades, 1);
        assert!((result.win_rate - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(result.factor_scores.len(), 2);
    }

    #[test]
    fn test_sharpe_ratio() {
        let returns = vec![0.01, 0.02, -0.005, 0.015, 0.01, -0.01, 0.02, 0.005];
        let sharpe = compute_sharpe(&returns);
        assert!(
            sharpe > 0.0,
            "sharpe should be positive for net-positive returns"
        );
    }

    #[test]
    fn test_sortino_ratio() {
        let returns = vec![0.01, 0.02, -0.005, 0.015, 0.01];
        let sortino = compute_sortino(&returns);
        assert!(sortino > 0.0);
    }

    #[test]
    fn test_drawdown_calculation() {
        let trades = vec![
            BacktestTrade {
                entry_time: 1000,
                exit_time: 2000,
                direction: TradeDirection::Buy,
                entry_price: 100.0,
                exit_price: 110.0,
                size_sol: 1.0,
                pnl: 0.1,
                pnl_pct: 0.1,
                factor_name: None,
            },
            BacktestTrade {
                entry_time: 2000,
                exit_time: 3000,
                direction: TradeDirection::Buy,
                entry_price: 110.0,
                exit_price: 95.0,
                size_sol: 1.0,
                pnl: -0.2,
                pnl_pct: -0.136,
                factor_name: None,
            },
        ];
        let result = BacktestResult::from_trades(trades, 1.0);
        assert!(result.max_drawdown > 0.0);
        assert!(result.equity_curve.len() == 3); // initial + 2 trades
    }
}
