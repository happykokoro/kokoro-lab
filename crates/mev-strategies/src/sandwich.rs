use tracing::debug;
use uuid::Uuid;

use crate::config::SandwichConfig;
use crate::types::{MevContext, MevOpportunity, MevOpportunityType, PendingTransaction};
use crate::MevStrategy;

/// Sandwich attack detector (protective, not offensive).
///
/// Detects pending transactions that are vulnerable to sandwich attacks.
/// This is used for PROTECTION — alerting users or automatically adjusting
/// slippage — NOT for executing sandwich attacks.
pub struct SandwichDetector {
    config: SandwichConfig,
}

impl SandwichDetector {
    pub fn new(config: SandwichConfig) -> Self {
        Self { config }
    }

    fn evaluate_vulnerability(
        &self,
        tx: &PendingTransaction,
        ctx: &MevContext,
    ) -> Option<MevOpportunity> {
        let swap = tx.swap_data.as_ref()?;

        // Calculate effective slippage tolerance
        if swap.min_amount_out == 0 || swap.amount_in == 0 {
            return None;
        }

        // Find the pool this swap targets
        let pool = ctx.pools.iter().find(|p| {
            p.pool_address == swap.pool_address
                || ((p.token_a_mint == swap.input_mint && p.token_b_mint == swap.output_mint)
                    || (p.token_a_mint == swap.output_mint && p.token_b_mint == swap.input_mint))
        })?;

        // Estimate expected output at current prices
        let input_price = ctx
            .prices
            .iter()
            .find(|q| q.token_mint == swap.input_mint)?;
        let output_price = ctx
            .prices
            .iter()
            .find(|q| q.token_mint == swap.output_mint)?;

        if output_price.price <= 0.0 {
            return None;
        }

        let input_value = swap.amount_in as f64 / 1_000_000_000.0 * input_price.price;
        let expected_output = input_value / output_price.price * 1_000_000_000.0;
        if expected_output <= 0.0 {
            return None;
        }

        let slippage_bps = ((1.0 - swap.min_amount_out as f64 / expected_output) * 10_000.0) as u32;

        if slippage_bps > self.config.max_victim_slippage_bps {
            return None;
        }

        // Estimate potential sandwich profit
        let swap_value_sol = input_value;
        let pool_liquidity = pool.token_a_reserve + pool.token_b_reserve;
        if pool_liquidity <= 0.0 {
            return None;
        }

        // Price impact of the victim's trade
        let price_impact_pct = swap_value_sol / pool_liquidity;
        let sandwich_profit_sol = swap_value_sol * price_impact_pct * 0.5; // sandwicher captures ~half the impact

        if sandwich_profit_sol < self.config.min_profit_threshold_sol {
            return None;
        }

        let urgency = 0.9; // Sandwich must happen in same block
        let confidence =
            (slippage_bps as f64 / self.config.max_victim_slippage_bps as f64).min(1.0);
        let confidence = (confidence * 100.0).round() / 100.0;

        debug!(
            "Sandwich vulnerability: tx={} slippage={}bps potential_profit={:.6}SOL",
            tx.signature, slippage_bps, sandwich_profit_sol
        );

        Some(MevOpportunity {
            id: Uuid::new_v4().to_string(),
            strategy: "sandwich-detector".into(),
            opportunity_type: MevOpportunityType::SandwichDetection,
            expected_profit_sol: sandwich_profit_sol,
            estimated_cost_sol: 0.0, // Detection, not execution
            net_profit_sol: sandwich_profit_sol,
            required_capital_sol: 0.0,
            urgency,
            confidence,
            metadata: serde_json::json!({
                "vulnerable_tx": tx.signature,
                "from": tx.from,
                "input_mint": swap.input_mint,
                "output_mint": swap.output_mint,
                "swap_amount": swap.amount_in,
                "min_amount_out": swap.min_amount_out,
                "slippage_bps": slippage_bps,
                "pool_address": swap.pool_address,
                "potential_sandwich_profit_sol": sandwich_profit_sol,
            }),
            detected_at: ctx.timestamp,
        })
    }
}

impl MevStrategy for SandwichDetector {
    fn name(&self) -> &str {
        "sandwich-detector"
    }

    fn scan(&self, ctx: &MevContext) -> Vec<MevOpportunity> {
        if !self.config.enabled {
            return vec![];
        }

        let mut detections: Vec<MevOpportunity> = ctx
            .pending_txs
            .iter()
            .filter(|tx| tx.swap_data.is_some())
            .filter_map(|tx| self.evaluate_vulnerability(tx, ctx))
            .collect();

        detections.sort_by(|a, b| {
            b.net_profit_sol
                .partial_cmp(&a.net_profit_sol)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        detections
    }

    fn validate(&self, opp: &MevOpportunity, ctx: &MevContext) -> bool {
        let vulnerable_tx = opp.metadata["vulnerable_tx"].as_str().unwrap_or("");
        ctx.pending_txs
            .iter()
            .any(|tx| tx.signature == vulnerable_tx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MevContext, PendingTransaction, PoolState, PriceQuote, SwapInstruction};

    fn make_sandwich_ctx() -> MevContext {
        MevContext {
            prices: vec![
                PriceQuote {
                    token_mint: "SOL".into(),
                    token_symbol: "SOL".into(),
                    dex: "Jupiter".into(),
                    price: 1.0, // 1 SOL = 1 SOL
                    liquidity_sol: 5000.0,
                    timestamp: 0,
                },
                PriceQuote {
                    token_mint: "USDC".into(),
                    token_symbol: "USDC".into(),
                    dex: "Jupiter".into(),
                    price: 0.01, // 1 USDC = 0.01 SOL
                    liquidity_sol: 5000.0,
                    timestamp: 0,
                },
            ],
            pools: vec![PoolState {
                pool_address: "Pool1".into(),
                dex: "Raydium".into(),
                token_a_mint: "SOL".into(),
                token_b_mint: "USDC".into(),
                token_a_reserve: 500.0,
                token_b_reserve: 50_000.0,
                fee_rate_bps: 25,
                tick_data: vec![],
                current_tick: 0,
                timestamp: 0,
            }],
            pending_txs: vec![PendingTransaction {
                signature: "victim_tx".into(),
                from: "victim_user".into(),
                program_id: "RaydiumSwap".into(),
                swap_data: Some(SwapInstruction {
                    input_mint: "SOL".into(),
                    output_mint: "USDC".into(),
                    amount_in: 100_000_000_000,        // 100 SOL
                    min_amount_out: 9_000_000_000_000, // 10% slippage tolerance
                    dex: "Raydium".into(),
                    pool_address: "Pool1".into(),
                }),
                priority_fee_lamports: 5_000,
                timestamp: 0,
            }],
            timestamp: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn detects_sandwich_vulnerability() {
        let strategy = SandwichDetector::new(SandwichConfig {
            enabled: true,
            min_profit_threshold_sol: 0.001,
            max_victim_slippage_bps: 1000,
        });
        let ctx = make_sandwich_ctx();
        let opps = strategy.scan(&ctx);
        assert_eq!(opps.len(), 1);
        assert_eq!(
            opps[0].opportunity_type,
            MevOpportunityType::SandwichDetection
        );
    }

    #[test]
    fn validate_checks_tx_exists() {
        let strategy = SandwichDetector::new(SandwichConfig {
            enabled: true,
            min_profit_threshold_sol: 0.001,
            max_victim_slippage_bps: 1000,
        });
        let ctx = make_sandwich_ctx();
        let opps = strategy.scan(&ctx);
        if !opps.is_empty() {
            assert!(strategy.validate(&opps[0], &ctx));
            let empty_ctx = MevContext::default();
            assert!(!strategy.validate(&opps[0], &empty_ctx));
        }
    }
}
