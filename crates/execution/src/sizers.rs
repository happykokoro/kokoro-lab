use crate::traits::OrderSizer;
use crate::types::{Amount, ExecutionContext, SizeResult};
use shared_types::types::TradingSignal;

/// Fixed SOL amount per trade.
pub struct FixedSizer {
    pub amount_sol: f64,
    pub min_trade_sol: f64,
}

impl FixedSizer {
    pub fn new(amount_sol: f64, min_trade_sol: f64) -> Self {
        Self {
            amount_sol,
            min_trade_sol,
        }
    }
}

impl OrderSizer for FixedSizer {
    fn compute_size(&self, _signal: &TradingSignal, _ctx: &ExecutionContext) -> SizeResult {
        let sized = self.amount_sol.max(self.min_trade_sol);
        SizeResult {
            amount: Amount::sol(sized),
            reasoning: format!("fixed={:.4} SOL", sized),
        }
    }
}

/// Size = base_amount * signal confidence.
pub struct ConfidenceScaledSizer {
    pub base_amount_sol: f64,
    pub min_trade_sol: f64,
}

impl ConfidenceScaledSizer {
    pub fn new(base_amount_sol: f64, min_trade_sol: f64) -> Self {
        Self {
            base_amount_sol,
            min_trade_sol,
        }
    }
}

impl OrderSizer for ConfidenceScaledSizer {
    fn compute_size(&self, signal: &TradingSignal, _ctx: &ExecutionContext) -> SizeResult {
        let raw = self.base_amount_sol * signal.confidence;
        let sized = raw.max(self.min_trade_sol);
        SizeResult {
            amount: Amount::sol(sized),
            reasoning: format!(
                "confidence_scaled: {:.4} * {:.3} = {:.4} SOL",
                self.base_amount_sol, signal.confidence, sized
            ),
        }
    }
}

/// Kelly criterion sizing from historical win rate.
pub struct KellySizer {
    pub base_amount_sol: f64,
    pub max_fraction: f64,
    pub min_trade_sol: f64,
    pub win_rate: f64,
    pub avg_win_loss_ratio: f64,
}

impl KellySizer {
    pub fn new(
        base_amount_sol: f64,
        max_fraction: f64,
        min_trade_sol: f64,
        win_rate: f64,
        avg_win_loss_ratio: f64,
    ) -> Self {
        Self {
            base_amount_sol,
            max_fraction,
            min_trade_sol,
            win_rate,
            avg_win_loss_ratio,
        }
    }

    fn kelly_fraction(&self) -> f64 {
        if self.avg_win_loss_ratio <= 0.0 {
            return 0.0;
        }
        // Kelly: f* = (bp - q) / b where b = avg_win/avg_loss, p = win_rate, q = 1-p
        let b = self.avg_win_loss_ratio;
        let p = self.win_rate;
        let q = 1.0 - p;
        let f = (b * p - q) / b;
        f.max(0.0).min(self.max_fraction)
    }
}

impl OrderSizer for KellySizer {
    fn compute_size(&self, signal: &TradingSignal, _ctx: &ExecutionContext) -> SizeResult {
        let kelly_f = self.kelly_fraction();
        let raw = self.base_amount_sol * kelly_f * signal.confidence;
        let sized = raw.max(self.min_trade_sol);
        SizeResult {
            amount: Amount::sol(sized),
            reasoning: format!(
                "kelly: f*={:.3}, conf={:.3}, sized={:.4} SOL",
                kelly_f, signal.confidence, sized
            ),
        }
    }
}

/// Size inversely proportional to recent volatility.
pub struct VolatilityAdjustedSizer {
    pub base_amount_sol: f64,
    pub min_trade_sol: f64,
    pub target_volatility: f64,
}

impl VolatilityAdjustedSizer {
    pub fn new(base_amount_sol: f64, min_trade_sol: f64, target_volatility: f64) -> Self {
        Self {
            base_amount_sol,
            min_trade_sol,
            target_volatility,
        }
    }
}

impl OrderSizer for VolatilityAdjustedSizer {
    fn compute_size(&self, signal: &TradingSignal, ctx: &ExecutionContext) -> SizeResult {
        let vol_ratio = if ctx.volatility > 1e-10 {
            (self.target_volatility / ctx.volatility).min(2.0)
        } else {
            1.0
        };
        let raw = self.base_amount_sol * vol_ratio * signal.confidence;
        let sized = raw.max(self.min_trade_sol);
        SizeResult {
            amount: Amount::sol(sized),
            reasoning: format!(
                "vol_adjusted: vol_ratio={:.3}, conf={:.3}, sized={:.4} SOL",
                vol_ratio, signal.confidence, sized
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::types::{SignalAction, SignalMetadata, TrendDirection};

    fn test_signal(confidence: f64) -> TradingSignal {
        TradingSignal {
            signal_id: "test".into(),
            timestamp: 0,
            action: SignalAction::Buy,
            token_mint: "SOL".into(),
            token_symbol: None,
            amount_sol: 1.0,
            confidence,
            urgency: 0.5,
            source_wallet: "test".into(),
            price_at_signal: 100.0,
            metadata: SignalMetadata {
                dex_used: "test".into(),
                liquidity_usd: 0.0,
                holder_count: None,
                safety_score: 1.0,
                trend_direction: TrendDirection::Neutral,
                volatility: 0.0,
            },
            chain: None,
        }
    }

    fn test_context(volatility: f64) -> ExecutionContext {
        ExecutionContext {
            market_regime: "ranging".into(),
            volatility,
            portfolio_heat: 0.3,
            open_positions: 2,
            max_open_positions: 10,
            cost_model: crate::types::CostModel::default(),
        }
    }

    #[test]
    fn test_fixed_sizer() {
        let sizer = FixedSizer::new(1.0, 0.01);
        let result = sizer.compute_size(&test_signal(0.8), &test_context(0.02));
        assert!((result.amount_sol() - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_fixed_sizer_min() {
        let sizer = FixedSizer::new(0.001, 0.01);
        let result = sizer.compute_size(&test_signal(0.8), &test_context(0.02));
        assert!((result.amount_sol() - 0.01).abs() < 1e-10);
    }

    #[test]
    fn test_confidence_scaled() {
        let sizer = ConfidenceScaledSizer::new(2.0, 0.01);
        let result = sizer.compute_size(&test_signal(0.5), &test_context(0.02));
        assert!((result.amount_sol() - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_kelly_positive_ev() {
        // win_rate=0.6, win/loss=2.0 => kelly = (2*0.6 - 0.4)/2 = 0.4
        let sizer = KellySizer::new(10.0, 0.25, 0.01, 0.6, 2.0);
        let f = sizer.kelly_fraction();
        assert!((f - 0.25).abs() < 1e-10); // capped at max_fraction
    }

    #[test]
    fn test_kelly_negative_ev() {
        // win_rate=0.3, win/loss=1.0 => kelly = (1*0.3 - 0.7)/1 = -0.4, clamped to 0
        let sizer = KellySizer::new(10.0, 0.25, 0.01, 0.3, 1.0);
        let f = sizer.kelly_fraction();
        assert!(f.abs() < 1e-10);
    }

    #[test]
    fn test_volatility_adjusted_low_vol() {
        let sizer = VolatilityAdjustedSizer::new(1.0, 0.01, 0.02);
        let result = sizer.compute_size(&test_signal(1.0), &test_context(0.01));
        // vol_ratio = 0.02/0.01 = 2.0, amount = 1.0 * 2.0 * 1.0 = 2.0
        assert!((result.amount_sol() - 2.0).abs() < 1e-10);
    }

    #[test]
    fn test_volatility_adjusted_high_vol() {
        let sizer = VolatilityAdjustedSizer::new(1.0, 0.01, 0.02);
        let result = sizer.compute_size(&test_signal(1.0), &test_context(0.04));
        // vol_ratio = 0.02/0.04 = 0.5, amount = 1.0 * 0.5 * 1.0 = 0.5
        assert!((result.amount_sol() - 0.5).abs() < 1e-10);
    }
}
