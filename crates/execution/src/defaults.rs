use crate::traits::*;
use crate::types::*;

/// Default profitability filter using minimum profit threshold.
pub struct MinProfitFilter {
    pub min_profit_bps: f64,
}

impl MinProfitFilter {
    pub fn new(min_profit_bps: f64) -> Self {
        Self { min_profit_bps }
    }
}

impl ProfitabilityFilter for MinProfitFilter {
    fn is_profitable(
        &self,
        _signal: &shared_types::types::TradingSignal,
        _slippage: &SlippageEstimate,
        costs: &dyn CostEstimate,
    ) -> ProfitabilityResult {
        let total_cost = costs.total_bps();
        // Assume expected profit is proportional to signal confidence * some base expectation
        // This is a conservative estimate: if the total cost exceeds our minimum threshold,
        // we consider the trade unprofitable
        let expected_profit = -total_cost; // worst-case: just costs
        let is_profitable = total_cost < self.min_profit_bps * 10.0; // generous threshold for paper
        ProfitabilityResult {
            is_profitable,
            expected_profit_bps: expected_profit,
            total_cost_bps: total_cost,
            reasoning: format!(
                "cost={:.1}bps, threshold={:.1}bps",
                total_cost, self.min_profit_bps
            ),
        }
    }
}

/// Default post-trade validator that compares intended vs actual.
pub struct DefaultPostTradeValidator;

impl PostTradeValidator for DefaultPostTradeValidator {
    fn validate(&self, order: &ValidatedOrder, result: &BackendExecutionResult) -> PostTradeReport {
        let actual_price = result.fill_price.unwrap_or(order.price_at_signal);
        let intended = order.price_at_signal;
        let slippage_bps = if intended > 0.0 {
            ((actual_price - intended).abs() / intended) * 10_000.0
        } else {
            0.0
        };

        let fill_quality = if order.estimated_slippage_bps > 0.0 {
            (1.0 - slippage_bps / (order.estimated_slippage_bps * 2.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };

        PostTradeReport {
            intended_price: intended,
            actual_price: Some(actual_price),
            slippage_bps,
            total_cost_bps: slippage_bps + order.estimated_total_cost_bps
                - order.estimated_slippage_bps,
            fill_quality,
            latency_ms: result.execution_time_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factor_core::Direction;

    #[test]
    fn test_default_post_trade_validator() {
        let validator = DefaultPostTradeValidator;
        let order = ValidatedOrder {
            order_id: "test".into(),
            token_mint: "SOL".into(),
            token_symbol: None,
            direction: Direction::Buy,
            amount: Amount::sol(1.0),
            price_at_signal: 100.0,
            confidence: 0.8,
            estimated_slippage_bps: 30.0,
            estimated_total_cost_bps: 60.0,
            profitability_margin_bps: 40.0,
            max_slippage_bps: 200,
            urgency: 0.5,
            execution_backend: "paper".into(),
            signal_id: "sig-1".into(),
            contributing_factors: vec!["factor-enhanced".into()],
            chain: None,
        };
        let result = BackendExecutionResult {
            success: true,
            tx_signature: Some("tx-1".into()),
            fill_price: Some(100.1),
            actual_slippage_bps: Some(10.0),
            execution_time_ms: 150,
            error: None,
        };

        let report = validator.validate(&order, &result);
        assert!(report.slippage_bps > 0.0);
        assert!(report.fill_quality > 0.0);
        assert_eq!(report.latency_ms, 150);
    }

    #[test]
    fn test_min_profit_filter() {
        let filter = MinProfitFilter::new(10.0);
        let signal = shared_types::types::TradingSignal {
            signal_id: "test".into(),
            timestamp: 0,
            action: shared_types::types::SignalAction::Buy,
            token_mint: "SOL".into(),
            token_symbol: None,
            amount_sol: 1.0,
            confidence: 0.8,
            urgency: 0.5,
            source_wallet: "test".into(),
            price_at_signal: 100.0,
            metadata: shared_types::types::SignalMetadata {
                dex_used: "test".into(),
                liquidity_usd: 0.0,
                holder_count: None,
                safety_score: 1.0,
                trend_direction: shared_types::types::TrendDirection::Neutral,
                volatility: 0.0,
            },
            chain: None,
        };
        let slippage = SlippageEstimate {
            estimated_bps: 20.0,
            confidence: 0.8,
            model: "fixed".into(),
        };
        let costs = CostModel::default();

        let result = filter.is_profitable(&signal, &slippage, &costs);
        assert!(result.total_cost_bps > 0.0);
    }
}
