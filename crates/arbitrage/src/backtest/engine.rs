use std::collections::HashMap;

use super::config::BacktestConfig;
use super::dataset::{PriceSnapshot, TimestepData};
use super::simulator::ExecutionSimulator;

#[derive(Debug, Clone)]
pub struct SimulatedTrade {
    pub timestamp: i64,
    pub token_symbol: String,
    pub buy_dex: String,
    pub sell_dex: String,
    pub buy_price: f64,
    pub sell_price: f64,
    pub spread_bps: u32,
    pub trade_size_sol: f64,
    pub gross_profit_sol: f64,
    pub fees_sol: f64,
    pub slippage_sol: f64,
    pub tip_sol: f64,
    pub net_profit_sol: f64,
    pub executed: bool,
    pub execution_success: bool,
}

pub struct BacktestEngine {
    config: BacktestConfig,
    simulator: ExecutionSimulator,
}

impl BacktestEngine {
    pub fn new(config: BacktestConfig) -> Self {
        let simulator = ExecutionSimulator::new(
            config.costs.clone(),
            config.simulation.clone(),
            config.strategy.clone(),
        );
        Self { config, simulator }
    }

    pub fn run(&self, data: &TimestepData) -> Vec<SimulatedTrade> {
        let mut trades = Vec::new();
        let mut dedup: HashMap<String, i64> = HashMap::new();

        for (timestamp, snapshots) in data {
            let mut by_token: HashMap<&str, Vec<&PriceSnapshot>> = HashMap::new();
            for s in snapshots {
                by_token.entry(&s.token_symbol).or_default().push(s);
            }

            for quotes in by_token.values() {
                if quotes.len() < 2 {
                    continue;
                }

                for i in 0..quotes.len() {
                    for j in 0..quotes.len() {
                        if i == j {
                            continue;
                        }

                        let buy = quotes[i];
                        let sell = quotes[j];
                        if sell.price <= buy.price {
                            continue;
                        }

                        let spread_bps = ((sell.price - buy.price) / buy.price * 10_000.0) as u32;
                        if spread_bps < self.config.strategy.min_spread_threshold_bps {
                            continue;
                        }

                        let dedup_key = format!("{}-{}-{}", buy.token_mint, buy.dex, sell.dex);
                        if let Some(&last_ts) = dedup.get(&dedup_key) {
                            if timestamp - last_ts < self.config.strategy.dedup_cooldown_secs {
                                continue;
                            }
                        }

                        let profit_result = self
                            .simulator
                            .evaluate_profitability(&buy.dex, &sell.dex, buy.price, sell.price);

                        let is_profitable = profit_result.is_some();
                        let (executed, success) = self.simulator.simulate_execution(is_profitable);

                        if let Some(pr) = profit_result {
                            dedup.insert(dedup_key, *timestamp);

                            trades.push(SimulatedTrade {
                                timestamp: *timestamp,
                                token_symbol: buy.token_symbol.clone(),
                                buy_dex: buy.dex.clone(),
                                sell_dex: sell.dex.clone(),
                                buy_price: buy.price,
                                sell_price: sell.price,
                                spread_bps,
                                trade_size_sol: pr.trade_size_sol,
                                gross_profit_sol: pr.gross_profit_sol,
                                fees_sol: pr.fees_sol,
                                slippage_sol: pr.slippage_sol,
                                tip_sol: pr.tip_sol,
                                net_profit_sol: pr.net_profit_sol,
                                executed,
                                execution_success: success,
                            });
                        }
                    }
                }
            }
        }

        trades
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::*;
    use super::super::dataset::PriceSnapshot;
    use super::*;

    fn test_config() -> BacktestConfig {
        BacktestConfig {
            strategy: StrategyConfig {
                min_spread_threshold_bps: 7,
                min_net_profit_bps: 5,
                min_net_profit_sol: 0.001,
                trade_sizes_sol: vec![0.5, 1.0, 2.0, 5.0],
                dedup_cooldown_secs: 30,
            },
            costs: CostsConfig {
                jupiter_fee_bps: 4,
                raydium_fee_bps: 25,
                orca_fee_bps: 30,
                slippage_buffer_bps: 10,
                tx_fee_lamports: 15000,
                tip_profit_pct: 0.50,
            },
            simulation: SimulationConfig {
                execution_success_rate: 1.0,
                bundle_land_rate: 1.0,
                latency_ms: 500,
            },
            data: DataConfig {
                mode: "synthetic".into(),
                csv_path: String::new(),
                synthetic_tokens: 3,
                synthetic_steps: 100,
                synthetic_interval_secs: 5,
                synthetic_base_spread_bps: 15,
                synthetic_volatility: 0.02,
            },
        }
    }

    fn make_snapshot(ts: i64, symbol: &str, mint: &str, dex: &str, price: f64) -> PriceSnapshot {
        PriceSnapshot {
            timestamp: ts,
            token_mint: mint.to_string(),
            token_symbol: symbol.to_string(),
            dex: dex.to_string(),
            price,
        }
    }

    #[test]
    fn detects_arbitrage_opportunity() {
        let config = test_config();
        let engine = BacktestEngine::new(config);

        let data: TimestepData = vec![(
            1000,
            vec![
                make_snapshot(1000, "SOL", "mint1", "Jupiter", 100.0),
                make_snapshot(1000, "SOL", "mint1", "Raydium", 103.0),
                make_snapshot(1000, "SOL", "mint1", "Orca", 101.0),
            ],
        )];

        let trades = engine.run(&data);
        assert!(!trades.is_empty(), "Should detect arbitrage opportunities");

        let best = trades
            .iter()
            .find(|t| t.buy_dex == "Jupiter" && t.sell_dex == "Raydium")
            .expect("Should find Jupiter->Raydium arb");
        assert_eq!(best.spread_bps, 300);
        assert!(best.net_profit_sol > 0.0);
    }

    #[test]
    fn no_arbitrage_on_equal_prices() {
        let config = test_config();
        let engine = BacktestEngine::new(config);

        let data: TimestepData = vec![(
            1000,
            vec![
                make_snapshot(1000, "SOL", "mint1", "Jupiter", 100.0),
                make_snapshot(1000, "SOL", "mint1", "Raydium", 100.0),
                make_snapshot(1000, "SOL", "mint1", "Orca", 100.0),
            ],
        )];

        let trades = engine.run(&data);
        assert!(trades.is_empty(), "No arbitrage on equal prices");
    }

    #[test]
    fn dedup_suppresses_repeated_opportunities() {
        let mut config = test_config();
        config.strategy.dedup_cooldown_secs = 60;
        let engine = BacktestEngine::new(config);

        let data: TimestepData = vec![
            (
                1000,
                vec![
                    make_snapshot(1000, "SOL", "mint1", "Jupiter", 100.0),
                    make_snapshot(1000, "SOL", "mint1", "Raydium", 103.0),
                ],
            ),
            (
                1010,
                vec![
                    make_snapshot(1010, "SOL", "mint1", "Jupiter", 100.0),
                    make_snapshot(1010, "SOL", "mint1", "Raydium", 103.0),
                ],
            ),
        ];

        let trades = engine.run(&data);
        let jup_ray_count = trades
            .iter()
            .filter(|t| t.buy_dex == "Jupiter" && t.sell_dex == "Raydium")
            .count();
        assert_eq!(jup_ray_count, 1, "Dedup should suppress second trade");
    }

    #[test]
    fn higher_threshold_reduces_opportunities() {
        let mut config_low = test_config();
        config_low.strategy.min_spread_threshold_bps = 5;
        config_low.strategy.dedup_cooldown_secs = 0;

        let mut config_high = test_config();
        config_high.strategy.min_spread_threshold_bps = 200;
        config_high.strategy.dedup_cooldown_secs = 0;

        let data: TimestepData = vec![
            (
                1000,
                vec![
                    make_snapshot(1000, "SOL", "mint1", "Jupiter", 100.0),
                    make_snapshot(1000, "SOL", "mint1", "Raydium", 100.5),
                ],
            ),
            (
                1060,
                vec![
                    make_snapshot(1060, "SOL", "mint1", "Jupiter", 100.0),
                    make_snapshot(1060, "SOL", "mint1", "Raydium", 103.0),
                ],
            ),
        ];

        let trades_low = BacktestEngine::new(config_low).run(&data);
        let trades_high = BacktestEngine::new(config_high).run(&data);

        assert!(
            trades_low.len() >= trades_high.len(),
            "Lower threshold should find >= opportunities"
        );
    }
}
