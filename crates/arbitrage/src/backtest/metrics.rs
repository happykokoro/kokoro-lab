use std::collections::HashMap;

use super::engine::SimulatedTrade;

#[derive(Debug, Clone)]
pub struct TokenMetrics {
    pub opportunities: usize,
    pub executed_trades: usize,
    pub successful_trades: usize,
    pub total_profit_sol: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone)]
pub struct DexPairMetrics {
    pub count: usize,
    pub total_profit_sol: f64,
    pub avg_spread_bps: f64,
}

#[derive(Debug, Clone)]
pub struct BacktestMetrics {
    pub total_snapshots: usize,
    pub total_opportunities: usize,
    pub profitable_opportunities: usize,
    pub executed_trades: usize,
    pub successful_trades: usize,
    pub total_gross_profit_sol: f64,
    pub total_costs_sol: f64,
    pub total_net_profit_sol: f64,
    pub max_drawdown_sol: f64,
    pub sharpe_ratio: f64,
    pub win_rate: f64,
    pub avg_profit_per_trade_sol: f64,
    pub avg_spread_bps: f64,
    pub per_token: HashMap<String, TokenMetrics>,
    pub per_dex_pair: HashMap<String, DexPairMetrics>,
}

impl BacktestMetrics {
    pub fn compute(trades: &[SimulatedTrade], total_snapshots: usize) -> Self {
        let total_opportunities = trades.len();
        let profitable_opportunities = trades.iter().filter(|t| t.net_profit_sol > 0.0).count();
        let executed_trades = trades.iter().filter(|t| t.executed).count();
        let successful_trades = trades
            .iter()
            .filter(|t| t.executed && t.execution_success)
            .count();

        let total_gross_profit_sol: f64 = trades
            .iter()
            .filter(|t| t.executed && t.execution_success)
            .map(|t| t.gross_profit_sol)
            .sum();

        let total_costs_sol: f64 = trades
            .iter()
            .filter(|t| t.executed && t.execution_success)
            .map(|t| t.fees_sol + t.slippage_sol + t.tip_sol)
            .sum();

        let total_net_profit_sol: f64 = trades
            .iter()
            .filter(|t| t.executed && t.execution_success)
            .map(|t| t.net_profit_sol)
            .sum();

        let max_drawdown_sol = compute_max_drawdown(trades);
        let sharpe_ratio = compute_sharpe(trades);

        let win_rate = if executed_trades > 0 {
            successful_trades as f64 / executed_trades as f64
        } else {
            0.0
        };

        let avg_profit_per_trade_sol = if successful_trades > 0 {
            total_net_profit_sol / successful_trades as f64
        } else {
            0.0
        };

        let avg_spread_bps = if total_opportunities > 0 {
            trades.iter().map(|t| t.spread_bps as f64).sum::<f64>() / total_opportunities as f64
        } else {
            0.0
        };

        let per_token = compute_per_token(trades);
        let per_dex_pair = compute_per_dex_pair(trades);

        Self {
            total_snapshots,
            total_opportunities,
            profitable_opportunities,
            executed_trades,
            successful_trades,
            total_gross_profit_sol,
            total_costs_sol,
            total_net_profit_sol,
            max_drawdown_sol,
            sharpe_ratio,
            win_rate,
            avg_profit_per_trade_sol,
            avg_spread_bps,
            per_token,
            per_dex_pair,
        }
    }
}

fn compute_max_drawdown(trades: &[SimulatedTrade]) -> f64 {
    let mut cumulative = 0.0_f64;
    let mut peak = 0.0_f64;
    let mut max_dd = 0.0_f64;

    for trade in trades {
        if trade.executed && trade.execution_success {
            cumulative += trade.net_profit_sol;
        }
        if cumulative > peak {
            peak = cumulative;
        }
        let drawdown = peak - cumulative;
        if drawdown > max_dd {
            max_dd = drawdown;
        }
    }

    max_dd
}

fn compute_sharpe(trades: &[SimulatedTrade]) -> f64 {
    let successful: Vec<&SimulatedTrade> = trades
        .iter()
        .filter(|t| t.executed && t.execution_success)
        .collect();

    if successful.len() < 2 {
        return 0.0;
    }

    let returns: Vec<f64> = successful.iter().map(|t| t.net_profit_sol).collect();
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let variance =
        returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (returns.len() - 1) as f64;
    let stddev = variance.sqrt();

    if stddev < 1e-12 {
        return 0.0;
    }

    let first_ts = trades.first().map(|t| t.timestamp).unwrap_or(0);
    let last_ts = trades.last().map(|t| t.timestamp).unwrap_or(0);
    let duration_secs = (last_ts - first_ts).max(1) as f64;
    let seconds_per_year = 365.25 * 86_400.0;
    let trades_per_year = successful.len() as f64 * seconds_per_year / duration_secs;
    let annualization = trades_per_year.sqrt();

    (mean / stddev) * annualization
}

fn compute_per_token(trades: &[SimulatedTrade]) -> HashMap<String, TokenMetrics> {
    let mut map: HashMap<String, (usize, usize, usize, f64)> = HashMap::new();

    for trade in trades {
        let entry = map
            .entry(trade.token_symbol.clone())
            .or_insert((0, 0, 0, 0.0));
        entry.0 += 1;
        if trade.executed {
            entry.1 += 1;
        }
        if trade.executed && trade.execution_success {
            entry.2 += 1;
            entry.3 += trade.net_profit_sol;
        }
    }

    map.into_iter()
        .map(|(symbol, (opps, exec, success, profit))| {
            (
                symbol,
                TokenMetrics {
                    opportunities: opps,
                    executed_trades: exec,
                    successful_trades: success,
                    total_profit_sol: profit,
                    win_rate: if exec > 0 {
                        success as f64 / exec as f64
                    } else {
                        0.0
                    },
                },
            )
        })
        .collect()
}

fn compute_per_dex_pair(trades: &[SimulatedTrade]) -> HashMap<String, DexPairMetrics> {
    let mut map: HashMap<String, (usize, f64, f64)> = HashMap::new();

    for trade in trades {
        if trade.executed && trade.execution_success {
            let key = format!("{} -> {}", trade.buy_dex, trade.sell_dex);
            let entry = map.entry(key).or_insert((0, 0.0, 0.0));
            entry.0 += 1;
            entry.1 += trade.net_profit_sol;
            entry.2 += trade.spread_bps as f64;
        }
    }

    map.into_iter()
        .map(|(pair, (count, profit, spread_sum))| {
            (
                pair,
                DexPairMetrics {
                    count,
                    total_profit_sol: profit,
                    avg_spread_bps: if count > 0 {
                        spread_sum / count as f64
                    } else {
                        0.0
                    },
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::engine::SimulatedTrade;
    use super::*;

    fn make_trade(
        symbol: &str,
        buy_dex: &str,
        sell_dex: &str,
        spread_bps: u32,
        net_profit: f64,
        executed: bool,
        success: bool,
    ) -> SimulatedTrade {
        SimulatedTrade {
            timestamp: 1000,
            token_symbol: symbol.to_string(),
            buy_dex: buy_dex.to_string(),
            sell_dex: sell_dex.to_string(),
            buy_price: 100.0,
            sell_price: 100.0 * (1.0 + spread_bps as f64 / 10_000.0),
            spread_bps,
            trade_size_sol: 1.0,
            gross_profit_sol: net_profit * 2.0,
            fees_sol: net_profit * 0.3,
            slippage_sol: net_profit * 0.1,
            tip_sol: net_profit * 0.1,
            net_profit_sol: net_profit,
            executed,
            execution_success: success,
        }
    }

    #[test]
    fn compute_basic_metrics() {
        let trades = vec![
            make_trade("SOL", "Jupiter", "Raydium", 300, 0.05, true, true),
            make_trade("SOL", "Jupiter", "Orca", 200, 0.03, true, true),
            make_trade("BONK", "Raydium", "Jupiter", 150, 0.02, true, false),
        ];

        let metrics = BacktestMetrics::compute(&trades, 1000);
        assert_eq!(metrics.total_opportunities, 3);
        assert_eq!(metrics.executed_trades, 3);
        assert_eq!(metrics.successful_trades, 2);
        assert!((metrics.total_net_profit_sol - 0.08).abs() < 0.001);
        assert!((metrics.win_rate - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn drawdown_computation() {
        let trades = vec![
            make_trade("SOL", "Jupiter", "Raydium", 300, 0.10, true, true),
            make_trade("SOL", "Jupiter", "Raydium", 300, -0.05, true, true),
            make_trade("SOL", "Jupiter", "Raydium", 300, -0.03, true, true),
            make_trade("SOL", "Jupiter", "Raydium", 300, 0.10, true, true),
        ];

        let dd = compute_max_drawdown(&trades);
        assert!((dd - 0.08).abs() < 0.001);
    }

    #[test]
    fn per_token_metrics() {
        let trades = vec![
            make_trade("SOL", "Jupiter", "Raydium", 300, 0.05, true, true),
            make_trade("SOL", "Jupiter", "Orca", 200, 0.03, true, true),
            make_trade("BONK", "Jupiter", "Raydium", 150, 0.02, true, true),
        ];

        let pt = compute_per_token(&trades);
        assert_eq!(pt["SOL"].opportunities, 2);
        assert_eq!(pt["SOL"].successful_trades, 2);
        assert!((pt["SOL"].total_profit_sol - 0.08).abs() < 0.001);
        assert_eq!(pt["BONK"].opportunities, 1);
    }

    #[test]
    fn per_dex_pair_metrics() {
        let trades = vec![
            make_trade("SOL", "Jupiter", "Raydium", 300, 0.05, true, true),
            make_trade("SOL", "Jupiter", "Raydium", 200, 0.03, true, true),
            make_trade("SOL", "Jupiter", "Orca", 150, 0.02, true, true),
        ];

        let dp = compute_per_dex_pair(&trades);
        let jr = &dp["Jupiter -> Raydium"];
        assert_eq!(jr.count, 2);
        assert!((jr.total_profit_sol - 0.08).abs() < 0.001);
        assert!((jr.avg_spread_bps - 250.0).abs() < 0.01);
    }

    #[test]
    fn empty_trades_no_panic() {
        let metrics = BacktestMetrics::compute(&[], 0);
        assert_eq!(metrics.total_opportunities, 0);
        assert_eq!(metrics.win_rate, 0.0);
        assert_eq!(metrics.sharpe_ratio, 0.0);
        assert_eq!(metrics.max_drawdown_sol, 0.0);
    }
}
