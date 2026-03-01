pub mod regime_classifier;

use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use regime_classifier::RegimeClassifier;
use tracing::debug;

/// Regime detection factor. Outputs Direction::Hold with metadata containing
/// regime classification info. This factor does not directly generate trade
/// signals; it provides context for composition.
pub struct RegimeFactor {
    classifiers: std::collections::HashMap<String, RegimeState>,
    volatility_window: usize,
    trend_window: usize,
    tick_count: usize,
    warmup_ticks: usize,
}

struct RegimeState {
    classifier: RegimeClassifier,
    price_history: Vec<f64>,
}

impl RegimeFactor {
    pub fn new(volatility_window: usize, trend_window: usize, warmup_ticks: usize) -> Self {
        Self {
            classifiers: std::collections::HashMap::new(),
            volatility_window,
            trend_window,
            tick_count: 0,
            warmup_ticks,
        }
    }
}

impl AlphaFactor for RegimeFactor {
    fn name(&self) -> &str {
        "regime-detection"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::PriceUpdate {
            return None;
        }

        let price = input.payload.get("price")?.as_f64()?;
        let token_mint = &input.token_mint;

        let state = self
            .classifiers
            .entry(token_mint.clone())
            .or_insert_with(|| RegimeState {
                classifier: RegimeClassifier::new(self.volatility_window, self.trend_window),
                price_history: Vec::new(),
            });

        state.price_history.push(price);
        if state.price_history.len() > 500 {
            state.price_history.remove(0);
        }

        self.tick_count += 1;

        let classification = state.classifier.classify(&state.price_history);

        debug!(
            "Regime {}: {:?} conf={:.2} vol={:.4} trend={:.4}",
            &token_mint[..token_mint.len().min(8)],
            classification.regime,
            classification.confidence,
            classification.volatility,
            classification.trend_score,
        );

        // Regime factor outputs Hold — it provides context, not trade direction
        let signal = AlphaSignal::new(
            self.name(),
            token_mint,
            Direction::Hold,
            classification.confidence,
            60,
        )
        .with_metadata(serde_json::json!({
            "regime": format!("{:?}", classification.regime),
            "volatility": classification.volatility,
            "trend_score": classification.trend_score,
            "mean_reversion_score": classification.mean_reversion_score,
        }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.classifiers.clear();
        self.tick_count = 0;
    }
}

/// Create a RegimeFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    Some(Box::new(RegimeFactor::new(20, 50, 10)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_price_input(mint: &str, price: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: mint.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({ "price": price }),
            chain: None,
        }
    }

    #[test]
    fn test_regime_outputs_hold() {
        let mut factor = RegimeFactor::new(20, 50, 5);

        // Feed enough data for classification
        for i in 0..100 {
            let input = make_price_input("TestToken", 100.0 + i as f64 * 0.5);
            if let Some(signal) = factor.process(&input) {
                assert_eq!(signal.direction, Direction::Hold);
                assert!(signal.metadata.get("regime").is_some());
            }
        }

        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_ignores_non_price_input() {
        let mut factor = RegimeFactor::new(20, 50, 5);
        let input = FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "test".to_string(),
            timestamp: 0,
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_reset() {
        let mut factor = RegimeFactor::new(20, 50, 5);
        let input = make_price_input("T1", 100.0);
        factor.process(&input);

        factor.reset();
        assert_eq!(factor.tick_count, 0);
        assert!(factor.classifiers.is_empty());
    }
}
