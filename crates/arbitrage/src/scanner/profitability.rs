use super::config::ProfitabilityConfig;
use super::dex_clients::QuoteResult;
use super::jito_tip::JitoTipCalculator;
use std::sync::Arc;
use tracing::debug;

pub struct ProfitabilityResult {
    pub net_profit_bps: i32,
    pub optimal_trade_size_sol: f64,
    pub estimated_profit_sol: f64,
    pub confidence: f64,
}

pub struct ProfitabilityCalculator {
    config: ProfitabilityConfig,
    jito_tip: Arc<JitoTipCalculator>,
}

impl ProfitabilityCalculator {
    pub fn new(config: ProfitabilityConfig, jito_tip: Arc<JitoTipCalculator>) -> Self {
        Self { config, jito_tip }
    }

    /// Evaluate profitability of an arbitrage opportunity.
    /// Returns None if unprofitable at all trade sizes.
    pub fn evaluate(
        &self,
        buy_dex: &str,
        sell_dex: &str,
        buy_price: f64,
        sell_price: f64,
        spread_bps: u32,
    ) -> Option<ProfitabilityResult> {
        let buy_fee_bps = self.fee_for_dex(buy_dex);
        let sell_fee_bps = self.fee_for_dex(sell_dex);

        let mut best_result: Option<ProfitabilityResult> = None;

        for &trade_size_sol in &self.config.trade_sizes_sol {
            // Estimate slippage (simple model: larger trades = more slippage)
            let buy_slippage_bps = self.estimate_slippage_bps(trade_size_sol);
            let sell_slippage_bps = self.estimate_slippage_bps(trade_size_sol);

            // Calculate gross profit in SOL
            let spread_pct = (sell_price - buy_price) / buy_price;
            let gross_profit_sol = trade_size_sol * spread_pct;

            // Calculate costs in SOL
            let buy_fee_sol = trade_size_sol * (buy_fee_bps as f64 / 10_000.0);
            let sell_fee_sol = trade_size_sol * (sell_fee_bps as f64 / 10_000.0);
            let buy_slippage_sol = trade_size_sol * (buy_slippage_bps as f64 / 10_000.0);
            let sell_slippage_sol = trade_size_sol * (sell_slippage_bps as f64 / 10_000.0);
            let buffer_sol = trade_size_sol * (self.config.slippage_buffer_bps as f64 / 10_000.0);

            // Jito tip based on expected profit
            let expected_net_before_tip = gross_profit_sol
                - buy_fee_sol
                - sell_fee_sol
                - buy_slippage_sol
                - sell_slippage_sol
                - buffer_sol;
            let jito_tip_sol = if expected_net_before_tip > 0.0 {
                self.jito_tip.suggest_tip(expected_net_before_tip) as f64 / 1_000_000_000.0
            } else {
                0.0
            };

            let net_profit_sol = expected_net_before_tip - jito_tip_sol;
            let net_profit_bps = if trade_size_sol > 0.0 {
                (net_profit_sol / trade_size_sol * 10_000.0) as i32
            } else {
                0
            };

            if net_profit_bps < self.config.min_net_profit_bps as i32 {
                continue;
            }

            // Check if this is the best trade size
            let is_better = best_result
                .as_ref()
                .map(|r| net_profit_sol > r.estimated_profit_sol)
                .unwrap_or(true);

            if is_better {
                let confidence = self.compute_confidence(spread_bps, net_profit_bps);
                best_result = Some(ProfitabilityResult {
                    net_profit_bps,
                    optimal_trade_size_sol: trade_size_sol,
                    estimated_profit_sol: net_profit_sol,
                    confidence,
                });
            }
        }

        if let Some(ref result) = best_result {
            debug!(
                "Profitable arb: {}->{} spread={}bps net={}bps size={:.1}SOL profit={:.6}SOL",
                buy_dex,
                sell_dex,
                spread_bps,
                result.net_profit_bps,
                result.optimal_trade_size_sol,
                result.estimated_profit_sol
            );
        }

        best_result
    }

    fn fee_for_dex(&self, dex: &str) -> u32 {
        match dex {
            "Jupiter" => self.config.jupiter_fee_bps + 25,
            "Raydium" => self.config.raydium_fee_bps,
            "Orca" => self.config.orca_fee_bps,
            _ => 30,
        }
    }

    fn estimate_slippage_bps(&self, trade_size_sol: f64) -> u32 {
        let pool_liquidity_sol = self.config.fallback_pool_liquidity_sol;
        let slippage_fraction = trade_size_sol / (pool_liquidity_sol + trade_size_sol);
        let slippage_bps = (slippage_fraction * 10_000.0).ceil() as u32;
        slippage_bps.min(500)
    }

    /// Estimate slippage using concentrated liquidity tick data when available.
    /// Falls back to `estimate_slippage_bps` if tick data is empty.
    pub fn estimate_slippage_with_ticks(
        &self,
        trade_size_sol: f64,
        tick_data: &[(i32, f64)],
        current_tick: i32,
        fee_rate: f64,
    ) -> u32 {
        if tick_data.is_empty() {
            return self.estimate_slippage_bps(trade_size_sol);
        }
        let result =
            amm_math::concentrated_slippage(trade_size_sol, tick_data, current_tick, fee_rate);
        (result.slippage_bps as u32).min(500)
    }

    /// Estimate LVR (Loss-Versus-Rebalancing) for a pool.
    /// Returns estimated LVR cost in SOL per unit time.
    pub fn estimate_pool_lvr(&self, volatility: f64, liquidity: f64, dt: f64) -> f64 {
        amm_math::estimate_lvr(volatility, liquidity, dt)
    }

    /// Validate profitability using actual Jupiter quotes.
    /// Quote amounts already include fees and price impact from Jupiter's routing engine,
    /// so we only need to account for slippage buffer and Jito tip.
    pub fn evaluate_from_quotes(
        &self,
        buy_quote: &QuoteResult,
        sell_quote: &QuoteResult,
        spread_bps: u32,
    ) -> Option<ProfitabilityResult> {
        let trade_size_sol = buy_quote.in_amount as f64 / 1_000_000_000.0;
        let gross_profit_sol =
            (sell_quote.out_amount as f64 - buy_quote.in_amount as f64) / 1_000_000_000.0;

        let buffer_sol = trade_size_sol * (self.config.slippage_buffer_bps as f64 / 10_000.0);
        let net_before_tip = gross_profit_sol - buffer_sol;

        if net_before_tip <= 0.0 {
            return None;
        }

        let jito_tip_sol = self.jito_tip.suggest_tip(net_before_tip) as f64 / 1_000_000_000.0;
        let net_profit_sol = net_before_tip - jito_tip_sol;
        let net_profit_bps = if trade_size_sol > 0.0 {
            (net_profit_sol / trade_size_sol * 10_000.0) as i32
        } else {
            0
        };

        if net_profit_bps < self.config.min_net_profit_bps as i32 {
            return None;
        }

        let confidence = self.compute_confidence(spread_bps, net_profit_bps);

        debug!(
            "Quote-validated arb: gross={:.6} net={:.6} ({}bps) impact_buy={:.4}% impact_sell={:.4}%",
            gross_profit_sol, net_profit_sol, net_profit_bps,
            buy_quote.price_impact_pct, sell_quote.price_impact_pct,
        );

        Some(ProfitabilityResult {
            net_profit_bps,
            optimal_trade_size_sol: trade_size_sol,
            estimated_profit_sol: net_profit_sol,
            confidence,
        })
    }

    fn compute_confidence(&self, spread_bps: u32, net_profit_bps: i32) -> f64 {
        let spread_factor = (spread_bps as f64 / 200.0).min(1.0);
        let profit_factor = (net_profit_bps as f64 / 50.0).min(1.0);
        let confidence = (spread_factor * 0.4 + profit_factor * 0.6).min(1.0);
        (confidence * 100.0).round() / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::JitoConfig;
    use super::*;

    fn test_jito() -> Arc<JitoTipCalculator> {
        Arc::new(JitoTipCalculator::new(&JitoConfig {
            min_tip_lamports: 10_000,
            max_tip_lamports: 10_000_000,
            tip_profit_pct: 0.50,
            tip_ema_alpha: 0.1,
        }))
    }

    fn test_config() -> ProfitabilityConfig {
        ProfitabilityConfig {
            min_net_profit_bps: 10,
            default_trade_size_sol: 1.0,
            trade_sizes_sol: vec![0.5, 1.0, 2.0, 5.0],
            jupiter_fee_bps: 4,
            raydium_fee_bps: 25,
            orca_fee_bps: 30,
            slippage_buffer_bps: 10,
            jupiter_quote_url: "https://quote-api.jup.ag/v6".into(),
            slippage_refresh_secs: 30,
            quote_slippage_bps: 50,
            fallback_pool_liquidity_sol: 500.0,
        }
    }

    fn make_calculator() -> ProfitabilityCalculator {
        ProfitabilityCalculator::new(test_config(), test_jito())
    }

    #[test]
    fn fee_for_dex_known_dexes() {
        let calc = make_calculator();
        assert_eq!(calc.fee_for_dex("Jupiter"), 29);
        assert_eq!(calc.fee_for_dex("Raydium"), 25);
        assert_eq!(calc.fee_for_dex("Orca"), 30);
        // Unknown DEXes fall back to default
        assert_eq!(calc.fee_for_dex("Unknown"), 30);
    }

    #[test]
    fn test_estimate_slippage() {
        let calc = make_calculator();
        // Small trade
        assert_eq!(calc.estimate_slippage_bps(0.5), 10);
        // Medium trade
        assert_eq!(calc.estimate_slippage_bps(2.0), 40);
        // Large trade caps at 500
        assert_eq!(calc.estimate_slippage_bps(100.0), 500);
        // Scales nonlinearly
        let small = calc.estimate_slippage_bps(1.0);
        let large = calc.estimate_slippage_bps(10.0);
        assert!(
            large > small,
            "larger trades should have higher slippage bps"
        );
    }

    #[test]
    fn compute_confidence_low_spread_low_profit() {
        let calc = make_calculator();
        let conf = calc.compute_confidence(50, 10);
        assert!((conf - 0.22).abs() < 0.01);
    }

    #[test]
    fn compute_confidence_high_spread_high_profit() {
        let calc = make_calculator();
        let conf = calc.compute_confidence(300, 80);
        assert!((conf - 1.0).abs() < 0.01);
    }

    #[test]
    fn evaluate_unprofitable_returns_none() {
        let calc = make_calculator();
        let result = calc.evaluate("Jupiter", "Raydium", 100.0, 100.01, 1);
        assert!(result.is_none());
    }

    #[test]
    fn evaluate_profitable_returns_some() {
        let calc = make_calculator();
        let result = calc.evaluate("Jupiter", "Raydium", 100.0, 103.0, 300);
        assert!(result.is_some());
        let r = result.unwrap();
        assert!(r.net_profit_bps > 0);
        assert!(r.estimated_profit_sol > 0.0);
        assert!(r.confidence > 0.0);
        assert!(r.optimal_trade_size_sol > 0.0);
    }

    #[test]
    fn evaluate_picks_best_trade_size() {
        let calc = make_calculator();
        let result = calc.evaluate("Jupiter", "Jupiter", 100.0, 105.0, 500);
        assert!(result.is_some());
        let r = result.unwrap();
        assert!(r.optimal_trade_size_sol >= 1.0);
    }

    #[test]
    fn evaluate_from_quotes_profitable() {
        let calc = make_calculator();
        // Buy 1 SOL worth, get back 1.01 SOL (1% gross profit)
        let buy = QuoteResult {
            in_amount: 1_000_000_000,
            out_amount: 150_000_000,
            price_impact_pct: 0.01,
        };
        let sell = QuoteResult {
            in_amount: 150_000_000,
            out_amount: 1_010_000_000,
            price_impact_pct: 0.01,
        };
        let result = calc.evaluate_from_quotes(&buy, &sell, 100);
        assert!(result.is_some());
        let r = result.unwrap();
        assert!(r.net_profit_bps > 0);
        assert!(r.estimated_profit_sol > 0.0);
    }

    #[test]
    fn evaluate_from_quotes_unprofitable() {
        let calc = make_calculator();
        // Buy 1 SOL, get back 0.999 SOL (losing trade)
        let buy = QuoteResult {
            in_amount: 1_000_000_000,
            out_amount: 150_000_000,
            price_impact_pct: 0.5,
        };
        let sell = QuoteResult {
            in_amount: 150_000_000,
            out_amount: 999_000_000,
            price_impact_pct: 0.5,
        };
        let result = calc.evaluate_from_quotes(&buy, &sell, 10);
        assert!(result.is_none());
    }
}
