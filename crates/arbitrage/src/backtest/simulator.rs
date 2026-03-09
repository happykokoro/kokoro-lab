use rand::Rng;

use super::config::{CostsConfig, SimulationConfig, StrategyConfig};

pub struct ProfitResult {
    pub trade_size_sol: f64,
    pub gross_profit_sol: f64,
    pub fees_sol: f64,
    pub slippage_sol: f64,
    pub tip_sol: f64,
    pub net_profit_sol: f64,
    pub net_profit_bps: i32,
}

pub struct ExecutionSimulator {
    costs: CostsConfig,
    simulation: SimulationConfig,
    strategy: StrategyConfig,
}

impl ExecutionSimulator {
    pub fn new(costs: CostsConfig, simulation: SimulationConfig, strategy: StrategyConfig) -> Self {
        Self {
            costs,
            simulation,
            strategy,
        }
    }

    pub fn fee_for_dex(&self, dex: &str) -> u32 {
        match dex {
            "Jupiter" => self.costs.jupiter_fee_bps + 25,
            "Raydium" => self.costs.raydium_fee_bps,
            "Orca" => self.costs.orca_fee_bps,
            _ => 30,
        }
    }

    fn estimate_slippage_bps(&self, trade_size_sol: f64) -> u32 {
        let pool_liquidity_sol = 500.0;
        let slippage_fraction = trade_size_sol / (pool_liquidity_sol + trade_size_sol);
        let slippage_bps = (slippage_fraction * 10_000.0).ceil() as u32;
        slippage_bps.min(500)
    }

    pub fn evaluate_profitability(
        &self,
        buy_dex: &str,
        sell_dex: &str,
        buy_price: f64,
        sell_price: f64,
    ) -> Option<ProfitResult> {
        let buy_fee_bps = self.fee_for_dex(buy_dex);
        let sell_fee_bps = self.fee_for_dex(sell_dex);
        let spread_pct = (sell_price - buy_price) / buy_price;

        let mut best: Option<ProfitResult> = None;

        for &trade_size_sol in &self.strategy.trade_sizes_sol {
            let gross_profit_sol = trade_size_sol * spread_pct;

            let buy_fee_sol = trade_size_sol * (buy_fee_bps as f64 / 10_000.0);
            let sell_fee_sol = trade_size_sol * (sell_fee_bps as f64 / 10_000.0);
            let fees_sol = buy_fee_sol + sell_fee_sol;

            let buy_slip =
                trade_size_sol * (self.estimate_slippage_bps(trade_size_sol) as f64 / 10_000.0);
            let sell_slip =
                trade_size_sol * (self.estimate_slippage_bps(trade_size_sol) as f64 / 10_000.0);
            let slippage_sol = buy_slip + sell_slip;

            let buffer_sol = trade_size_sol * (self.costs.slippage_buffer_bps as f64 / 10_000.0);
            let tx_fee_sol = self.costs.tx_fee_lamports as f64 / 1_000_000_000.0;

            let net_before_tip =
                gross_profit_sol - fees_sol - slippage_sol - buffer_sol - tx_fee_sol;
            let tip_sol = if net_before_tip > 0.0 {
                net_before_tip * self.costs.tip_profit_pct
            } else {
                0.0
            };

            let net_profit_sol = net_before_tip - tip_sol;
            let net_profit_bps = if trade_size_sol > 0.0 {
                (net_profit_sol / trade_size_sol * 10_000.0) as i32
            } else {
                0
            };

            if net_profit_bps < self.strategy.min_net_profit_bps {
                continue;
            }
            if net_profit_sol < self.strategy.min_net_profit_sol {
                continue;
            }

            let is_better = best
                .as_ref()
                .map(|b| net_profit_sol > b.net_profit_sol)
                .unwrap_or(true);

            if is_better {
                best = Some(ProfitResult {
                    trade_size_sol,
                    gross_profit_sol,
                    fees_sol,
                    slippage_sol: slippage_sol + buffer_sol,
                    tip_sol,
                    net_profit_sol,
                    net_profit_bps,
                });
            }
        }

        best
    }

    pub fn simulate_execution(&self, is_profitable: bool) -> (bool, bool) {
        if !is_profitable {
            return (false, false);
        }

        let mut rng = rand::thread_rng();
        let executed = rng.gen_bool(self.simulation.execution_success_rate);
        if !executed {
            return (true, false);
        }

        let landed = rng.gen_bool(self.simulation.bundle_land_rate);
        (true, landed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::{CostsConfig, SimulationConfig, StrategyConfig};
    use super::*;

    fn test_costs() -> CostsConfig {
        CostsConfig {
            jupiter_fee_bps: 4,
            raydium_fee_bps: 25,
            orca_fee_bps: 30,
            slippage_buffer_bps: 10,
            tx_fee_lamports: 15000,
            tip_profit_pct: 0.50,
        }
    }

    fn test_simulation() -> SimulationConfig {
        SimulationConfig {
            execution_success_rate: 1.0,
            bundle_land_rate: 1.0,
            latency_ms: 500,
        }
    }

    fn test_strategy() -> StrategyConfig {
        StrategyConfig {
            min_spread_threshold_bps: 7,
            min_net_profit_bps: 5,
            min_net_profit_sol: 0.001,
            trade_sizes_sol: vec![0.5, 1.0, 2.0, 5.0],
            dedup_cooldown_secs: 30,
        }
    }

    fn make_simulator() -> ExecutionSimulator {
        ExecutionSimulator::new(test_costs(), test_simulation(), test_strategy())
    }

    #[test]
    fn fee_for_known_dexes() {
        let sim = make_simulator();
        assert_eq!(sim.fee_for_dex("Jupiter"), 29);
        assert_eq!(sim.fee_for_dex("Raydium"), 25);
        assert_eq!(sim.fee_for_dex("Orca"), 30);
        assert_eq!(sim.fee_for_dex("Unknown"), 30);
    }

    #[test]
    fn unprofitable_spread_returns_none() {
        let sim = make_simulator();
        let result = sim.evaluate_profitability("Jupiter", "Raydium", 100.0, 100.01);
        assert!(result.is_none());
    }

    #[test]
    fn profitable_spread_returns_some() {
        let sim = make_simulator();
        let result = sim.evaluate_profitability("Jupiter", "Raydium", 100.0, 103.0);
        assert!(result.is_some());
        let r = result.unwrap();
        assert!(r.net_profit_sol > 0.0);
        assert!(r.net_profit_bps > 0);
    }

    #[test]
    fn execution_sim_unprofitable_not_executed() {
        let sim = make_simulator();
        let (executed, success) = sim.simulate_execution(false);
        assert!(!executed);
        assert!(!success);
    }

    #[test]
    fn execution_sim_profitable_deterministic() {
        let sim = make_simulator();
        let (executed, success) = sim.simulate_execution(true);
        assert!(executed);
        assert!(success);
    }
}
