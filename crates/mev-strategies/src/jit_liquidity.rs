use tracing::debug;
use uuid::Uuid;

use crate::config::JitLiquidityConfig;
use crate::types::{MevContext, MevOpportunity, MevOpportunityType, PendingTransaction};
use crate::MevStrategy;

/// Just-In-Time liquidity provision strategy.
///
/// Detects large pending swaps and evaluates the profitability of providing
/// concentrated liquidity right before the swap executes, capturing fees
/// from the trade, then withdrawing immediately after.
pub struct JitLiquidityStrategy {
    config: JitLiquidityConfig,
}

impl JitLiquidityStrategy {
    pub fn new(config: JitLiquidityConfig) -> Self {
        Self { config }
    }

    fn evaluate_pending_swap(
        &self,
        tx: &PendingTransaction,
        ctx: &MevContext,
    ) -> Option<MevOpportunity> {
        let swap = tx.swap_data.as_ref()?;

        // Estimate swap value in SOL
        let swap_value_sol = estimate_swap_value_sol(swap.amount_in, &swap.input_mint, &ctx.prices);
        if swap_value_sol < self.config.min_swap_size_sol {
            return None;
        }

        // Find the pool for this swap
        let pool = ctx.pools.iter().find(|p| {
            p.pool_address == swap.pool_address
                || ((p.token_a_mint == swap.input_mint && p.token_b_mint == swap.output_mint)
                    || (p.token_a_mint == swap.output_mint && p.token_b_mint == swap.input_mint))
        })?;

        // Estimate fee capture from providing liquidity for this trade
        let fee_rate = pool.fee_rate_bps as f64 / 10_000.0;
        let fee_capture_sol = swap_value_sol * fee_rate;

        if fee_capture_sol < self.config.min_fee_capture_sol {
            return None;
        }

        // Capital required = deploy concentrated liquidity around current price
        let required_capital = swap_value_sol.min(self.config.max_capital_sol);

        // Costs: gas for add_liquidity + remove_liquidity (2 txs)
        let gas_cost = 0.00002; // ~2 txs worth
        let net_profit = fee_capture_sol - gas_cost;

        if net_profit <= 0.0 {
            return None;
        }

        let urgency = 0.95; // JIT must happen in same block
        let confidence = compute_jit_confidence(swap_value_sol, fee_capture_sol, pool.fee_rate_bps);

        debug!(
            "JIT opportunity: pool={} swap_value={:.2}SOL fee_capture={:.6}SOL",
            pool.pool_address, swap_value_sol, fee_capture_sol
        );

        Some(MevOpportunity {
            id: Uuid::new_v4().to_string(),
            strategy: "jit-liquidity".into(),
            opportunity_type: MevOpportunityType::JitLiquidity,
            expected_profit_sol: fee_capture_sol,
            estimated_cost_sol: gas_cost,
            net_profit_sol: net_profit,
            required_capital_sol: required_capital,
            urgency,
            confidence,
            metadata: serde_json::json!({
                "pool_address": pool.pool_address,
                "dex": pool.dex,
                "swap_tx": tx.signature,
                "swap_input_mint": swap.input_mint,
                "swap_output_mint": swap.output_mint,
                "swap_amount_in": swap.amount_in,
                "swap_value_sol": swap_value_sol,
                "fee_rate_bps": pool.fee_rate_bps,
                "tick_range": self.config.tick_range,
            }),
            detected_at: ctx.timestamp,
        })
    }
}

impl MevStrategy for JitLiquidityStrategy {
    fn name(&self) -> &str {
        "jit-liquidity"
    }

    fn scan(&self, ctx: &MevContext) -> Vec<MevOpportunity> {
        if !self.config.enabled {
            return vec![];
        }

        let mut opportunities: Vec<MevOpportunity> = ctx
            .pending_txs
            .iter()
            .filter(|tx| tx.swap_data.is_some())
            .filter_map(|tx| self.evaluate_pending_swap(tx, ctx))
            .collect();

        opportunities.sort_by(|a, b| {
            b.net_profit_sol
                .partial_cmp(&a.net_profit_sol)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        opportunities
    }

    fn validate(&self, opp: &MevOpportunity, ctx: &MevContext) -> bool {
        // Check that the pending tx still exists
        let swap_tx = opp.metadata["swap_tx"].as_str().unwrap_or("");
        ctx.pending_txs.iter().any(|tx| tx.signature == swap_tx)
    }
}

/// Estimate the SOL value of a swap amount given price quotes.
fn estimate_swap_value_sol(amount: u64, mint: &str, prices: &[crate::types::PriceQuote]) -> f64 {
    // Try to find a price for this mint in SOL terms
    if let Some(quote) = prices.iter().find(|q| q.token_mint == mint) {
        // price is in SOL/token, amount is in smallest units
        // Assume 9 decimal places for SPL tokens (common for Solana)
        let token_amount = amount as f64 / 1_000_000_000.0;
        token_amount * quote.price
    } else {
        // Fallback: assume 1:1 SOL ratio (conservative)
        amount as f64 / 1_000_000_000.0
    }
}

fn compute_jit_confidence(swap_value_sol: f64, fee_capture: f64, fee_bps: u32) -> f64 {
    let size_factor = (swap_value_sol / 100.0).min(1.0);
    let fee_factor = (fee_bps as f64 / 30.0).min(1.0);
    let profit_factor = (fee_capture / 0.01).min(1.0);
    let confidence = (size_factor * 0.3 + fee_factor * 0.3 + profit_factor * 0.4).min(1.0);
    (confidence * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MevContext, PendingTransaction, PoolState, PriceQuote, SwapInstruction};

    fn make_jit_ctx() -> MevContext {
        MevContext {
            prices: vec![PriceQuote {
                token_mint: "TokenA".into(),
                token_symbol: "TOKA".into(),
                dex: "Raydium".into(),
                price: 1.0,
                liquidity_sol: 1000.0,
                timestamp: 0,
            }],
            pools: vec![PoolState {
                pool_address: "Pool1".into(),
                dex: "Raydium".into(),
                token_a_mint: "SOL".into(),
                token_b_mint: "TokenA".into(),
                token_a_reserve: 500.0,
                token_b_reserve: 500.0,
                fee_rate_bps: 30,
                tick_data: vec![],
                current_tick: 0,
                timestamp: 0,
            }],
            pending_txs: vec![PendingTransaction {
                signature: "tx123".into(),
                from: "user1".into(),
                program_id: "RaydiumSwap".into(),
                swap_data: Some(SwapInstruction {
                    input_mint: "SOL".into(),
                    output_mint: "TokenA".into(),
                    amount_in: 50_000_000_000, // 50 SOL
                    min_amount_out: 45_000_000_000,
                    dex: "Raydium".into(),
                    pool_address: "Pool1".into(),
                }),
                priority_fee_lamports: 10_000,
                timestamp: 0,
            }],
            timestamp: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn detects_jit_opportunity() {
        let strategy = JitLiquidityStrategy::new(JitLiquidityConfig {
            enabled: true,
            min_swap_size_sol: 10.0,
            ..Default::default()
        });
        let ctx = make_jit_ctx();
        let opps = strategy.scan(&ctx);
        assert_eq!(opps.len(), 1);
        assert_eq!(opps[0].opportunity_type, MevOpportunityType::JitLiquidity);
        assert!(opps[0].net_profit_sol > 0.0);
    }

    #[test]
    fn skips_small_swaps() {
        let strategy = JitLiquidityStrategy::new(JitLiquidityConfig {
            enabled: true,
            min_swap_size_sol: 100.0,
            ..Default::default()
        });
        let ctx = make_jit_ctx();
        assert!(strategy.scan(&ctx).is_empty());
    }

    #[test]
    fn validate_checks_pending_tx_exists() {
        let strategy = JitLiquidityStrategy::new(JitLiquidityConfig {
            enabled: true,
            min_swap_size_sol: 10.0,
            ..Default::default()
        });
        let ctx = make_jit_ctx();
        let opps = strategy.scan(&ctx);
        assert!(strategy.validate(&opps[0], &ctx));

        let empty_ctx = MevContext::default();
        assert!(!strategy.validate(&opps[0], &empty_ctx));
    }
}
