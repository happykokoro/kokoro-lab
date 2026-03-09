use tracing::debug;
use uuid::Uuid;

use crate::config::ArbConfig;
use crate::types::{MevContext, MevOpportunity, MevOpportunityType, PriceQuote};
use crate::MevStrategy;

/// Cross-DEX arbitrage strategy.
///
/// Scans price quotes across DEXes for the same token and identifies
/// profitable spread opportunities after accounting for fees, slippage, and gas.
pub struct ArbStrategy {
    config: ArbConfig,
}

impl ArbStrategy {
    pub fn new(config: ArbConfig) -> Self {
        Self { config }
    }

    /// Estimate slippage in bps for a given trade size and pool liquidity.
    fn estimate_slippage_bps(&self, trade_size_sol: f64, pool_liquidity_sol: f64) -> u32 {
        if pool_liquidity_sol <= 0.0 {
            return 500;
        }
        let fraction = trade_size_sol / (pool_liquidity_sol + trade_size_sol);
        let bps = (fraction * 10_000.0).ceil() as u32;
        bps.min(500)
    }

    /// Evaluate profitability for a given buy/sell pair at various trade sizes.
    fn evaluate_pair(
        &self,
        buy: &PriceQuote,
        sell: &PriceQuote,
        timestamp: i64,
    ) -> Option<MevOpportunity> {
        let spread_bps = ((sell.price - buy.price) / buy.price * 10_000.0) as u32;
        if spread_bps < self.config.min_spread_bps {
            return None;
        }

        let mut best_net_profit = 0.0_f64;
        let mut best_size = 0.0_f64;

        for &size in &self.config.trade_sizes_sol {
            if size > self.config.max_trade_size_sol {
                continue;
            }

            let spread_pct = (sell.price - buy.price) / buy.price;
            let gross_profit = size * spread_pct;

            // Slippage costs
            let buy_slippage =
                size * (self.estimate_slippage_bps(size, buy.liquidity_sol) as f64 / 10_000.0);
            let sell_slippage =
                size * (self.estimate_slippage_bps(size, sell.liquidity_sol) as f64 / 10_000.0);
            let buffer = size * (self.config.slippage_buffer_bps as f64 / 10_000.0);

            // Gas cost (two legs)
            let gas = self.config.gas_cost_per_leg_sol * 2.0;

            let net_before_tip = gross_profit - buy_slippage - sell_slippage - buffer - gas;
            if net_before_tip <= 0.0 {
                continue;
            }

            let jito_tip = net_before_tip * self.config.jito_tip_pct;
            let net_profit = net_before_tip - jito_tip;

            if net_profit > best_net_profit {
                best_net_profit = net_profit;
                best_size = size;
            }
        }

        if best_net_profit <= 0.0 {
            return None;
        }

        let gross = best_size * ((sell.price - buy.price) / buy.price);
        let cost = gross - best_net_profit;
        let confidence = compute_arb_confidence(spread_bps, best_net_profit, best_size);

        debug!(
            "Arb opportunity: {} buy@{}({:.6}) sell@{}({:.6}) spread={}bps net={:.6}SOL",
            buy.token_symbol, buy.dex, buy.price, sell.dex, sell.price, spread_bps, best_net_profit
        );

        Some(MevOpportunity {
            id: Uuid::new_v4().to_string(),
            strategy: "cross-dex-arb".into(),
            opportunity_type: MevOpportunityType::CrossDexArbitrage,
            expected_profit_sol: gross,
            estimated_cost_sol: cost,
            net_profit_sol: best_net_profit,
            required_capital_sol: best_size,
            urgency: compute_urgency(spread_bps),
            confidence,
            metadata: serde_json::json!({
                "token_mint": buy.token_mint,
                "token_symbol": buy.token_symbol,
                "buy_dex": buy.dex,
                "sell_dex": sell.dex,
                "buy_price": buy.price,
                "sell_price": sell.price,
                "spread_bps": spread_bps,
                "trade_size_sol": best_size,
            }),
            detected_at: timestamp,
        })
    }

    fn is_dex_allowed(&self, dex: &str) -> bool {
        self.config.dex_allowlist.is_empty() || self.config.dex_allowlist.iter().any(|d| d == dex)
    }
}

impl MevStrategy for ArbStrategy {
    fn name(&self) -> &str {
        "cross-dex-arb"
    }

    fn scan(&self, ctx: &MevContext) -> Vec<MevOpportunity> {
        if !self.config.enabled {
            return vec![];
        }

        let mut opportunities = Vec::new();

        // Group prices by token
        let mut by_token: std::collections::HashMap<&str, Vec<&PriceQuote>> =
            std::collections::HashMap::new();
        for q in &ctx.prices {
            if self.is_dex_allowed(&q.dex) {
                by_token.entry(&q.token_mint).or_default().push(q);
            }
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
                    if let Some(opp) = self.evaluate_pair(buy, sell, ctx.timestamp) {
                        opportunities.push(opp);
                    }
                }
            }
        }

        // Sort by net profit descending
        opportunities.sort_by(|a, b| {
            b.net_profit_sol
                .partial_cmp(&a.net_profit_sol)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        opportunities
    }

    fn validate(&self, opp: &MevOpportunity, ctx: &MevContext) -> bool {
        // Re-check that the spread still exists in current context
        let meta = &opp.metadata;
        let buy_dex = meta["buy_dex"].as_str().unwrap_or("");
        let sell_dex = meta["sell_dex"].as_str().unwrap_or("");
        let token_mint = meta["token_mint"].as_str().unwrap_or("");

        let buy_price = ctx
            .prices
            .iter()
            .find(|q| q.token_mint == token_mint && q.dex == buy_dex)
            .map(|q| q.price);
        let sell_price = ctx
            .prices
            .iter()
            .find(|q| q.token_mint == token_mint && q.dex == sell_dex)
            .map(|q| q.price);

        match (buy_price, sell_price) {
            (Some(bp), Some(sp)) => {
                let spread_bps = ((sp - bp) / bp * 10_000.0) as i32;
                spread_bps >= self.config.min_spread_bps as i32
            }
            _ => false,
        }
    }
}

fn compute_arb_confidence(spread_bps: u32, net_profit_sol: f64, trade_size: f64) -> f64 {
    let spread_factor = (spread_bps as f64 / 200.0).min(1.0);
    let profit_factor = if trade_size > 0.0 {
        let net_bps = (net_profit_sol / trade_size * 10_000.0) as i32;
        (net_bps as f64 / 50.0).min(1.0)
    } else {
        0.0
    };
    let confidence = (spread_factor * 0.4 + profit_factor * 0.6).min(1.0);
    (confidence * 100.0).round() / 100.0
}

fn compute_urgency(spread_bps: u32) -> f64 {
    // Higher spread = more urgent (others will see it too)
    let raw = (spread_bps as f64 / 100.0).min(1.0);
    (raw * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MevContext;
    use chrono::Utc;

    fn make_ctx(prices: Vec<PriceQuote>) -> MevContext {
        MevContext {
            prices,
            timestamp: Utc::now().timestamp(),
            ..Default::default()
        }
    }

    fn sol_quotes() -> Vec<PriceQuote> {
        vec![
            PriceQuote {
                token_mint: "SOL".into(),
                token_symbol: "SOL".into(),
                dex: "Jupiter".into(),
                price: 100.0,
                liquidity_sol: 1000.0,
                timestamp: 0,
            },
            PriceQuote {
                token_mint: "SOL".into(),
                token_symbol: "SOL".into(),
                dex: "Raydium".into(),
                price: 101.0,
                liquidity_sol: 800.0,
                timestamp: 0,
            },
        ]
    }

    #[test]
    fn detects_arb_opportunity() {
        let strategy = ArbStrategy::new(ArbConfig {
            min_spread_bps: 50,
            ..Default::default()
        });
        let ctx = make_ctx(sol_quotes());
        let opps = strategy.scan(&ctx);
        assert_eq!(opps.len(), 1);
        assert_eq!(
            opps[0].opportunity_type,
            MevOpportunityType::CrossDexArbitrage
        );
        assert!(opps[0].net_profit_sol > 0.0);
    }

    #[test]
    fn no_opp_when_spread_too_small() {
        let strategy = ArbStrategy::new(ArbConfig {
            min_spread_bps: 200,
            ..Default::default()
        });
        let ctx = make_ctx(sol_quotes()); // 100 bps spread
        let opps = strategy.scan(&ctx);
        assert!(opps.is_empty());
    }

    #[test]
    fn respects_dex_allowlist() {
        let strategy = ArbStrategy::new(ArbConfig {
            dex_allowlist: vec!["Jupiter".into()], // only Jupiter, so no cross-dex pair
            ..Default::default()
        });
        let ctx = make_ctx(sol_quotes());
        assert!(strategy.scan(&ctx).is_empty());
    }

    #[test]
    fn validate_checks_spread_exists() {
        let strategy = ArbStrategy::new(ArbConfig::default());
        let ctx = make_ctx(sol_quotes());
        let opps = strategy.scan(&ctx);
        assert!(!opps.is_empty());
        assert!(strategy.validate(&opps[0], &ctx));
    }

    #[test]
    fn validate_fails_when_spread_gone() {
        let strategy = ArbStrategy::new(ArbConfig::default());
        let ctx = make_ctx(sol_quotes());
        let opps = strategy.scan(&ctx);

        // New context with equal prices
        let new_ctx = make_ctx(vec![
            PriceQuote {
                token_mint: "SOL".into(),
                token_symbol: "SOL".into(),
                dex: "Jupiter".into(),
                price: 100.0,
                liquidity_sol: 1000.0,
                timestamp: 0,
            },
            PriceQuote {
                token_mint: "SOL".into(),
                token_symbol: "SOL".into(),
                dex: "Raydium".into(),
                price: 100.0,
                liquidity_sol: 800.0,
                timestamp: 0,
            },
        ]);
        assert!(!strategy.validate(&opps[0], &new_ctx));
    }

    #[test]
    fn multiple_tokens_detected() {
        let strategy = ArbStrategy::new(ArbConfig {
            min_spread_bps: 50,
            ..Default::default()
        });
        let mut prices = sol_quotes();
        prices.push(PriceQuote {
            token_mint: "BONK".into(),
            token_symbol: "BONK".into(),
            dex: "Jupiter".into(),
            price: 0.0001,
            liquidity_sol: 500.0,
            timestamp: 0,
        });
        prices.push(PriceQuote {
            token_mint: "BONK".into(),
            token_symbol: "BONK".into(),
            dex: "Orca".into(),
            price: 0.00012,
            liquidity_sol: 400.0,
            timestamp: 0,
        });
        let ctx = make_ctx(prices);
        let opps = strategy.scan(&ctx);
        assert!(opps.len() >= 2); // At least one per token pair
    }
}
