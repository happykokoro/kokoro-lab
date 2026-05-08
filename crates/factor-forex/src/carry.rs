use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct CarryConfig {
    #[serde(default = "default_rate_differential_threshold")]
    rate_differential_threshold: f64,
}

fn default_rate_differential_threshold() -> f64 {
    0.01
}

impl Default for CarryConfig {
    fn default() -> Self {
        Self {
            rate_differential_threshold: default_rate_differential_threshold(),
        }
    }
}

/// Carry trade factor for forex.
/// Buy when rate differential (base - quote) exceeds threshold (positive carry),
/// sell when rate differential is below -threshold (negative carry).
pub struct CarryFactor {
    config: CarryConfig,
    tick_count: usize,
}

impl CarryFactor {
    fn new(config: CarryConfig) -> Self {
        Self {
            config,
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: CarryConfig = serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }
}

impl AlphaFactor for CarryFactor {
    fn name(&self) -> &str {
        "forex-carry"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::ForexTick {
            return None;
        }

        let base_rate = input.payload.get("base_rate")?.as_f64()?;
        let quote_rate = input.payload.get("quote_rate")?.as_f64()?;

        self.tick_count += 1;

        if !self.warmup_complete() {
            return None;
        }

        let rate_diff = base_rate - quote_rate;

        if rate_diff > self.config.rate_differential_threshold {
            // Positive carry — buy base currency
            let confidence = (rate_diff / (self.config.rate_differential_threshold * 5.0)).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("forex")
            .with_metadata(serde_json::json!({
                "base_rate": base_rate,
                "quote_rate": quote_rate,
                "rate_differential": rate_diff,
            }));
            return Some(signal);
        }

        if rate_diff < -self.config.rate_differential_threshold {
            // Negative carry — sell base currency
            let confidence =
                (rate_diff.abs() / (self.config.rate_differential_threshold * 5.0)).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("forex")
            .with_metadata(serde_json::json!({
                "base_rate": base_rate,
                "quote_rate": quote_rate,
                "rate_differential": rate_diff,
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= 1
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_forex_input(pair: &str, base_rate: f64, quote_rate: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::ForexTick,
            token_mint: pair.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "bid": 1.0850,
                "ask": 1.0852,
                "base_rate": base_rate,
                "quote_rate": quote_rate,
            }),
            chain: None,
        }
    }

    #[test]
    fn test_buy_signal_positive_carry() {
        let mut factor = CarryFactor::from_params(&serde_json::json!({
            "rate_differential_threshold": 0.01,
        }));

        // base_rate 5% - quote_rate 1% = 4% differential, well above 1% threshold
        let signal = factor.process(&make_forex_input("USDJPY", 0.05, 0.01));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_negative_carry() {
        let mut factor = CarryFactor::from_params(&serde_json::json!({
            "rate_differential_threshold": 0.01,
        }));

        // base_rate 1% - quote_rate 5% = -4% differential
        let signal = factor.process(&make_forex_input("USDJPY", 0.01, 0.05));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }

    #[test]
    fn test_no_signal_within_threshold() {
        let mut factor = CarryFactor::from_params(&serde_json::json!({
            "rate_differential_threshold": 0.01,
        }));

        // rate diff = 0.005, below threshold
        let signal = factor.process(&make_forex_input("EURUSD", 0.035, 0.03));
        assert!(signal.is_none());
    }
}
