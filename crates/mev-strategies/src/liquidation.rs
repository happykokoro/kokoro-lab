use tracing::debug;
use uuid::Uuid;

use crate::config::LiquidationConfig;
use crate::types::{LendingPosition, MevContext, MevOpportunity, MevOpportunityType};
use crate::MevStrategy;

/// Lending protocol liquidation strategy.
///
/// Monitors lending positions for health factor drops below threshold.
/// When a position becomes liquidatable, calculates the profitability
/// of liquidating (collateral bonus - gas costs).
pub struct LiquidationStrategy {
    config: LiquidationConfig,
}

impl LiquidationStrategy {
    pub fn new(config: LiquidationConfig) -> Self {
        Self { config }
    }

    fn evaluate_position(
        &self,
        pos: &LendingPosition,
        timestamp: i64,
        sol_price_usd: f64,
    ) -> Option<MevOpportunity> {
        if pos.health_factor >= self.config.health_factor_threshold {
            return None;
        }

        if !self.config.protocols.is_empty()
            && !self.config.protocols.iter().any(|p| p == &pos.protocol)
        {
            return None;
        }

        // Calculate liquidation profit
        let liquidatable_debt = pos.debt_amount * pos.close_factor;
        let liquidatable_debt_value = pos.debt_value_usd * pos.close_factor;
        let bonus_pct = pos.liquidation_bonus_bps as f64 / 10_000.0;
        let collateral_received_value = liquidatable_debt_value * (1.0 + bonus_pct);
        let gross_profit_usd = collateral_received_value - liquidatable_debt_value;

        let gross_profit_sol = gross_profit_usd / sol_price_usd;
        let required_capital_sol = liquidatable_debt_value / sol_price_usd;

        let net_profit_sol = gross_profit_sol - self.config.gas_cost_sol;
        if net_profit_sol < self.config.min_profit_sol {
            return None;
        }

        // Urgency increases as health factor approaches 0
        let urgency = (1.0 - pos.health_factor).clamp(0.0, 1.0);
        let confidence = compute_liquidation_confidence(pos.health_factor, gross_profit_sol);

        debug!(
            "Liquidation opportunity: {} on {} HF={:.3} profit={:.4}SOL",
            pos.borrower, pos.protocol, pos.health_factor, net_profit_sol
        );

        Some(MevOpportunity {
            id: Uuid::new_v4().to_string(),
            strategy: "liquidation".into(),
            opportunity_type: MevOpportunityType::Liquidation,
            expected_profit_sol: gross_profit_sol,
            estimated_cost_sol: self.config.gas_cost_sol,
            net_profit_sol,
            required_capital_sol,
            urgency,
            confidence,
            metadata: serde_json::json!({
                "protocol": pos.protocol,
                "borrower": pos.borrower,
                "health_factor": pos.health_factor,
                "collateral_mint": pos.collateral_mint,
                "debt_mint": pos.debt_mint,
                "liquidatable_debt": liquidatable_debt,
                "liquidation_bonus_bps": pos.liquidation_bonus_bps,
                "close_factor": pos.close_factor,
            }),
            detected_at: timestamp,
        })
    }
}

impl MevStrategy for LiquidationStrategy {
    fn name(&self) -> &str {
        "liquidation"
    }

    fn scan(&self, ctx: &MevContext) -> Vec<MevOpportunity> {
        if !self.config.enabled {
            return vec![];
        }

        let mut opportunities: Vec<MevOpportunity> = ctx
            .lending_positions
            .iter()
            .filter_map(|pos| self.evaluate_position(pos, ctx.timestamp, ctx.sol_price_usd))
            .collect();

        // Sort by urgency descending (lowest health factor first)
        opportunities.sort_by(|a, b| {
            b.urgency
                .partial_cmp(&a.urgency)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        opportunities
    }

    fn validate(&self, opp: &MevOpportunity, ctx: &MevContext) -> bool {
        let borrower = opp.metadata["borrower"].as_str().unwrap_or("");
        let protocol = opp.metadata["protocol"].as_str().unwrap_or("");

        ctx.lending_positions.iter().any(|pos| {
            pos.borrower == borrower
                && pos.protocol == protocol
                && pos.health_factor < self.config.health_factor_threshold
        })
    }
}

fn compute_liquidation_confidence(health_factor: f64, profit_sol: f64) -> f64 {
    // Lower health factor = higher confidence (more certain it's liquidatable)
    let hf_factor = (1.0 - health_factor).clamp(0.0, 1.0);
    let profit_factor = (profit_sol / 0.1).min(1.0);
    let confidence = (hf_factor * 0.6 + profit_factor * 0.4).min(1.0);
    (confidence * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn make_position(health_factor: f64) -> LendingPosition {
        LendingPosition {
            protocol: "Solend".into(),
            borrower: "BorrowerAbc123".into(),
            collateral_mint: "SOL".into(),
            collateral_amount: 100.0,
            collateral_value_usd: 10_000.0,
            debt_mint: "USDC".into(),
            debt_amount: 8_000.0,
            debt_value_usd: 8_000.0,
            health_factor,
            liquidation_bonus_bps: 500,
            close_factor: 0.5,
            timestamp: 0,
        }
    }

    fn make_ctx(positions: Vec<LendingPosition>) -> MevContext {
        MevContext {
            lending_positions: positions,
            timestamp: Utc::now().timestamp(),
            ..Default::default()
        }
    }

    #[test]
    fn detects_liquidatable_position() {
        let strategy = LiquidationStrategy::new(LiquidationConfig::default());
        let ctx = make_ctx(vec![make_position(0.8)]);
        let opps = strategy.scan(&ctx);
        assert_eq!(opps.len(), 1);
        assert_eq!(opps[0].opportunity_type, MevOpportunityType::Liquidation);
        assert!(opps[0].net_profit_sol > 0.0);
    }

    #[test]
    fn skips_healthy_position() {
        let strategy = LiquidationStrategy::new(LiquidationConfig::default());
        let ctx = make_ctx(vec![make_position(1.5)]);
        assert!(strategy.scan(&ctx).is_empty());
    }

    #[test]
    fn skips_when_disabled() {
        let strategy = LiquidationStrategy::new(LiquidationConfig {
            enabled: false,
            ..Default::default()
        });
        let ctx = make_ctx(vec![make_position(0.5)]);
        assert!(strategy.scan(&ctx).is_empty());
    }

    #[test]
    fn respects_protocol_filter() {
        let strategy = LiquidationStrategy::new(LiquidationConfig {
            protocols: vec!["MarginFi".into()],
            ..Default::default()
        });
        let ctx = make_ctx(vec![make_position(0.5)]); // protocol = "Solend"
        assert!(strategy.scan(&ctx).is_empty());
    }

    #[test]
    fn sorts_by_urgency() {
        let strategy = LiquidationStrategy::new(LiquidationConfig::default());
        let ctx = make_ctx(vec![
            make_position(0.9),
            make_position(0.3),
            make_position(0.6),
        ]);
        let opps = strategy.scan(&ctx);
        assert_eq!(opps.len(), 3);
        assert!(opps[0].urgency >= opps[1].urgency);
        assert!(opps[1].urgency >= opps[2].urgency);
    }

    #[test]
    fn validate_checks_position_still_liquidatable() {
        let strategy = LiquidationStrategy::new(LiquidationConfig::default());
        let ctx = make_ctx(vec![make_position(0.8)]);
        let opps = strategy.scan(&ctx);

        assert!(strategy.validate(&opps[0], &ctx));

        // Position now healthy
        let healthy_ctx = make_ctx(vec![make_position(1.5)]);
        assert!(!strategy.validate(&opps[0], &healthy_ctx));
    }
}
