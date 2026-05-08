use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
struct CalendarSpreadConfig {
    /// Lookback for term structure slope history.
    #[serde(default = "default_lookback")]
    lookback: usize,
    /// Front/back vol ratio threshold for signaling.
    /// Ratio > threshold → front vol expensive → sell calendar (sell front, buy back).
    /// Ratio < (1 / threshold) → front vol cheap → buy calendar (buy front, sell back).
    #[serde(default = "default_ratio_threshold")]
    ratio_threshold: f64,
}

fn default_lookback() -> usize {
    20
}
fn default_ratio_threshold() -> f64 {
    1.15
}

impl Default for CalendarSpreadConfig {
    fn default() -> Self {
        Self {
            lookback: default_lookback(),
            ratio_threshold: default_ratio_threshold(),
        }
    }
}

/// Calendar spread factor.
///
/// Detects anomalies in the implied volatility term structure:
/// - **Sell signal**: front-month IV >> back-month IV (ratio > threshold).
///   Front month is overpriced; sell calendar (sell front, buy back).
/// - **Buy signal**: back-month IV >> front-month IV (ratio < 1/threshold).
///   Front month is underpriced; buy calendar (buy front, sell back).
///
/// The factor expects the payload to contain `front_iv` and `back_iv` fields,
/// where `front_iv` is the ATM IV of the nearest expiration and `back_iv` is
/// a further-dated expiration.
pub struct CalendarSpreadFactor {
    config: CalendarSpreadConfig,
    /// Rolling history of front/back IV ratios.
    ratio_history: VecDeque<f64>,
    tick_count: usize,
}

impl CalendarSpreadFactor {
    fn new(config: CalendarSpreadConfig) -> Self {
        Self {
            config,
            ratio_history: VecDeque::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: CalendarSpreadConfig =
            serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn mean_ratio(&self) -> f64 {
        if self.ratio_history.is_empty() {
            return 1.0;
        }
        self.ratio_history.iter().sum::<f64>() / self.ratio_history.len() as f64
    }

    fn std_ratio(&self, mean: f64) -> f64 {
        if self.ratio_history.len() < 2 {
            return 0.0;
        }
        let n = self.ratio_history.len() as f64;
        let variance = self
            .ratio_history
            .iter()
            .map(|r| (r - mean).powi(2))
            .sum::<f64>()
            / n;
        variance.sqrt()
    }

    /// Compute the term structure slope as (back_iv - front_iv) / front_iv.
    /// Positive slope = normal (back more expensive), negative = inverted.
    fn term_slope(front_iv: f64, back_iv: f64) -> f64 {
        if front_iv < f64::EPSILON {
            return 0.0;
        }
        (back_iv - front_iv) / front_iv
    }
}

impl AlphaFactor for CalendarSpreadFactor {
    fn name(&self) -> &str {
        "options-calendar-spread"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::OptionsChain {
            return None;
        }

        let front_iv = input.payload.get("front_iv")?.as_f64()?;
        let back_iv = input.payload.get("back_iv")?.as_f64()?;

        if front_iv < f64::EPSILON || back_iv < f64::EPSILON {
            return None;
        }

        let ratio = front_iv / back_iv;
        let slope = Self::term_slope(front_iv, back_iv);

        self.tick_count += 1;
        self.ratio_history.push_back(ratio);
        if self.ratio_history.len() > self.config.lookback {
            self.ratio_history.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        let mean = self.mean_ratio();
        let std = self.std_ratio(mean);

        // Front month IV is much higher than back month — contango inversion
        // Sell calendar: sell overpriced front vol, buy cheap back vol
        if ratio > self.config.ratio_threshold {
            let confidence = if std > f64::EPSILON {
                ((ratio - mean) / std / 3.0).clamp(0.0, 1.0)
            } else {
                ((ratio - self.config.ratio_threshold) / self.config.ratio_threshold).min(1.0)
            };

            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                3600,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "front_iv": front_iv,
                "back_iv": back_iv,
                "ratio": ratio,
                "mean_ratio": mean,
                "term_slope": slope,
                "signal_type": "sell_calendar_front_overpriced",
            }));
            return Some(signal);
        }

        // Front month IV is much lower than back month — steep contango
        // Buy calendar: buy cheap front vol, sell expensive back vol
        let inverse_threshold = 1.0 / self.config.ratio_threshold;
        if ratio < inverse_threshold {
            let confidence = if std > f64::EPSILON {
                ((mean - ratio) / std / 3.0).clamp(0.0, 1.0)
            } else {
                ((inverse_threshold - ratio) / inverse_threshold).min(1.0)
            };

            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                3600,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "front_iv": front_iv,
                "back_iv": back_iv,
                "ratio": ratio,
                "mean_ratio": mean,
                "term_slope": slope,
                "signal_type": "buy_calendar_front_underpriced",
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.lookback
    }

    fn reset(&mut self) {
        self.ratio_history.clear();
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_input(symbol: &str, front_iv: f64, back_iv: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::OptionsChain,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "front_iv": front_iv,
                "back_iv": back_iv,
                "atm_iv": front_iv,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_ignores_non_options_input() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({}));
        let input = FactorInput {
            input_type: FactorInputType::EquityBar,
            token_mint: "SPY".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({}),
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_no_signal_before_warmup() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({
            "lookback": 5,
        }));
        for _ in 0..4 {
            let signal = factor.process(&make_input("SPY", 0.20, 0.18));
            assert!(signal.is_none());
        }
    }

    #[test]
    fn test_sell_signal_when_front_overpriced() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({
            "lookback": 5,
            "ratio_threshold": 1.15,
        }));

        // Normal market: front/back ~1.0
        for _ in 0..5 {
            factor.process(&make_input("SPY", 0.20, 0.20));
        }

        // Spike: front IV >> back IV (ratio=1.5, well above threshold 1.15)
        let signal = factor.process(&make_input("SPY", 0.30, 0.20));
        assert!(signal.is_some(), "should generate sell calendar signal");
        let sig = signal.unwrap();
        assert_eq!(sig.direction, Direction::Sell);
        let meta = &sig.metadata;
        assert_eq!(
            meta["signal_type"].as_str().unwrap(),
            "sell_calendar_front_overpriced"
        );
    }

    #[test]
    fn test_buy_signal_when_front_underpriced() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({
            "lookback": 5,
            "ratio_threshold": 1.15,
        }));

        // Normal market: front/back ~1.0
        for _ in 0..5 {
            factor.process(&make_input("SPY", 0.20, 0.20));
        }

        // Steep contango: back IV >> front IV (ratio ~0.67, below 1/1.15 ~0.87)
        let signal = factor.process(&make_input("SPY", 0.20, 0.30));
        assert!(signal.is_some(), "should generate buy calendar signal");
        let sig = signal.unwrap();
        assert_eq!(sig.direction, Direction::Buy);
        let meta = &sig.metadata;
        assert_eq!(
            meta["signal_type"].as_str().unwrap(),
            "buy_calendar_front_underpriced"
        );
    }

    #[test]
    fn test_no_signal_in_normal_conditions() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({
            "lookback": 5,
            "ratio_threshold": 1.15,
        }));

        // Front/back ratio ~1.05, within threshold
        for _ in 0..6 {
            let signal = factor.process(&make_input("SPY", 0.21, 0.20));
            // After warmup, this should produce no signal (ratio ~1.05 < 1.15 threshold)
            if factor.warmup_complete() {
                assert!(signal.is_none());
            }
        }
    }

    #[test]
    fn test_term_slope_positive_contango() {
        // back > front → positive slope
        let slope = CalendarSpreadFactor::term_slope(0.20, 0.25);
        assert!(slope > 0.0);
    }

    #[test]
    fn test_term_slope_negative_inversion() {
        // front > back → negative slope
        let slope = CalendarSpreadFactor::term_slope(0.30, 0.20);
        assert!(slope < 0.0);
    }

    #[test]
    fn test_reset_clears_history() {
        let mut factor = CalendarSpreadFactor::from_params(&serde_json::json!({
            "lookback": 3,
        }));
        for _ in 0..4 {
            factor.process(&make_input("SPY", 0.20, 0.20));
        }
        assert!(factor.warmup_complete());
        factor.reset();
        assert!(!factor.warmup_complete());
    }
}
