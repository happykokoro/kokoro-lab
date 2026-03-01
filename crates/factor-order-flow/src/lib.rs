use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use shared_types::OFISummary;
use tracing::debug;

/// Order flow factor: processes OFISummary -> AlphaSignal.
/// normalized_ofi > 2.0 -> Buy high confidence
/// normalized_ofi > 0.5 -> Buy low confidence
/// normalized_ofi < -2.0 -> Sell high confidence
/// normalized_ofi < -0.5 -> Sell low confidence
/// else -> Hold
pub struct OrderFlowFactor {
    tick_count: usize,
    warmup_ticks: usize,
}

impl OrderFlowFactor {
    pub fn new(warmup_ticks: usize) -> Self {
        Self {
            tick_count: 0,
            warmup_ticks,
        }
    }
}

impl AlphaFactor for OrderFlowFactor {
    fn name(&self) -> &str {
        "order-flow"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::OfiUpdate {
            return None;
        }

        let summary: OFISummary = serde_json::from_value(input.payload.clone()).ok()?;
        self.tick_count += 1;

        let ofi = summary.normalized_ofi;

        let (direction, confidence) = if ofi > 2.0 {
            (Direction::Buy, 0.85)
        } else if ofi > 0.5 {
            (Direction::Buy, 0.5)
        } else if ofi < -2.0 {
            (Direction::Sell, 0.85)
        } else if ofi < -0.5 {
            (Direction::Sell, 0.5)
        } else {
            (Direction::Hold, 0.3)
        };

        if direction == Direction::Hold {
            return None;
        }

        debug!(
            "OrderFlow: {:?} ofi={:.2} conf={:.2} token={}",
            direction,
            ofi,
            confidence,
            &input.token_mint[..input.token_mint.len().min(8)],
        );

        let signal = AlphaSignal::new(self.name(), &input.token_mint, direction, confidence, 60)
            .with_metadata(serde_json::json!({
                "normalized_ofi": ofi,
                "ofi_1m": summary.ofi_1m,
                "ofi_5m": summary.ofi_5m,
                "pressure": format!("{:?}", summary.pressure),
            }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

/// Create an OrderFlowFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    Some(Box::new(OrderFlowFactor::new(3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::{OFITrend, OrderPressure};

    fn make_ofi_input(normalized_ofi: f64) -> FactorInput {
        let summary = OFISummary {
            token_mint: "TestToken123456789012345678901234567".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            ofi_1m: normalized_ofi * 100.0,
            ofi_5m: normalized_ofi * 80.0,
            ofi_15m: normalized_ofi * 50.0,
            normalized_ofi,
            ofi_trend: OFITrend::Steady,
            pressure: if normalized_ofi > 2.0 {
                OrderPressure::StrongBuy
            } else if normalized_ofi > 0.5 {
                OrderPressure::MildBuy
            } else if normalized_ofi < -2.0 {
                OrderPressure::StrongSell
            } else if normalized_ofi < -0.5 {
                OrderPressure::MildSell
            } else {
                OrderPressure::Neutral
            },
        };

        FactorInput {
            input_type: FactorInputType::OfiUpdate,
            token_mint: "TestToken123456789012345678901234567".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(&summary).unwrap(),
            chain: None,
        }
    }

    #[test]
    fn test_strong_buy_signal() {
        let mut factor = OrderFlowFactor::new(0);
        let input = make_ofi_input(3.0);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert!((s.confidence - 0.85).abs() < 0.01);
    }

    #[test]
    fn test_mild_buy_signal() {
        let mut factor = OrderFlowFactor::new(0);
        let input = make_ofi_input(1.0);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert!((s.confidence - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_strong_sell_signal() {
        let mut factor = OrderFlowFactor::new(0);
        let input = make_ofi_input(-3.0);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Sell);
        assert!((s.confidence - 0.85).abs() < 0.01);
    }

    #[test]
    fn test_neutral_produces_none() {
        let mut factor = OrderFlowFactor::new(0);
        let input = make_ofi_input(0.1);
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_warmup() {
        let mut factor = OrderFlowFactor::new(3);
        assert!(!factor.warmup_complete());
        for _ in 0..3 {
            let input = make_ofi_input(3.0);
            factor.process(&input);
        }
        assert!(factor.warmup_complete());
    }
}
