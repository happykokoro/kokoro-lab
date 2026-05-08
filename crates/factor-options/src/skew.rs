use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
struct SkewConfig {
    #[serde(default = "default_skew_threshold")]
    skew_threshold: f64,
    #[serde(default = "default_lookback")]
    lookback: usize,
}

fn default_skew_threshold() -> f64 {
    0.05
}
fn default_lookback() -> usize {
    20
}

impl Default for SkewConfig {
    fn default() -> Self {
        Self {
            skew_threshold: default_skew_threshold(),
            lookback: default_lookback(),
        }
    }
}

/// Put-call skew factor (25-delta risk reversal).
/// Contrarian signal on extreme skew: buy when skew is extremely negative (puts overpriced),
/// sell when skew is extremely positive (calls overpriced).
pub struct SkewFactor {
    config: SkewConfig,
    skew_history: VecDeque<f64>,
    tick_count: usize,
}

impl SkewFactor {
    fn new(config: SkewConfig) -> Self {
        Self {
            config,
            skew_history: VecDeque::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: SkewConfig = serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn mean_skew(&self) -> f64 {
        if self.skew_history.is_empty() {
            return 0.0;
        }
        self.skew_history.iter().sum::<f64>() / self.skew_history.len() as f64
    }

    fn std_skew(&self, mean: f64) -> f64 {
        if self.skew_history.len() < 2 {
            return 0.0;
        }
        let n = self.skew_history.len() as f64;
        let variance = self
            .skew_history
            .iter()
            .map(|s| (s - mean).powi(2))
            .sum::<f64>()
            / n;
        variance.sqrt()
    }
}

impl AlphaFactor for SkewFactor {
    fn name(&self) -> &str {
        "options-skew"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::OptionsChain {
            return None;
        }

        // Extract 25-delta risk reversal skew from payload
        let skew = input.payload.get("skew_25d")?.as_f64()?;

        self.tick_count += 1;
        self.skew_history.push_back(skew);
        if self.skew_history.len() > self.config.lookback {
            self.skew_history.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        let mean = self.mean_skew();
        let std = self.std_skew(mean);

        // Use absolute threshold — if skew is extremely negative, puts are overpriced (contrarian buy)
        if skew < -self.config.skew_threshold {
            let confidence = if std > f64::EPSILON {
                ((mean - skew) / std / 3.0).min(1.0) // Normalize by historical vol
            } else {
                (skew.abs() / self.config.skew_threshold).min(1.0)
            };
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "skew_25d": skew,
                "mean_skew": mean,
                "std_skew": std,
                "signal_type": "contrarian_buy_puts_overpriced",
            }));
            return Some(signal);
        }

        if skew > self.config.skew_threshold {
            let confidence = if std > f64::EPSILON {
                ((skew - mean) / std / 3.0).min(1.0)
            } else {
                (skew.abs() / self.config.skew_threshold).min(1.0)
            };
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "skew_25d": skew,
                "mean_skew": mean,
                "std_skew": std,
                "signal_type": "contrarian_sell_calls_overpriced",
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.lookback
    }

    fn reset(&mut self) {
        self.skew_history.clear();
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_options_input(symbol: &str, skew: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::OptionsChain,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "atm_iv": 0.25,
                "skew_25d": skew,
                "underlying_price": 100.0,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_buy_signal_extreme_negative_skew() {
        let mut factor = SkewFactor::from_params(&serde_json::json!({
            "skew_threshold": 0.05,
            "lookback": 5,
        }));

        // Build history with mild skew
        for _ in 0..5 {
            factor.process(&make_options_input("SPY", -0.02));
        }

        // Extreme negative skew — puts overpriced, contrarian buy
        let signal = factor.process(&make_options_input("SPY", -0.10));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_extreme_positive_skew() {
        let mut factor = SkewFactor::from_params(&serde_json::json!({
            "skew_threshold": 0.05,
            "lookback": 5,
        }));

        for _ in 0..5 {
            factor.process(&make_options_input("SPY", 0.02));
        }

        let signal = factor.process(&make_options_input("SPY", 0.10));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }
}
