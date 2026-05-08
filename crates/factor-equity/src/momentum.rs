use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct MomentumConfig {
    #[serde(default = "default_fast_period")]
    fast_period: usize,
    #[serde(default = "default_slow_period")]
    slow_period: usize,
    #[serde(default = "default_signal_threshold")]
    signal_threshold: f64,
}

fn default_fast_period() -> usize {
    12
}
fn default_slow_period() -> usize {
    26
}
fn default_signal_threshold() -> f64 {
    0.001
}

impl Default for MomentumConfig {
    fn default() -> Self {
        Self {
            fast_period: default_fast_period(),
            slow_period: default_slow_period(),
            signal_threshold: default_signal_threshold(),
        }
    }
}

/// SMA/EMA crossover momentum factor for equities.
/// Buy when fast EMA crosses above slow EMA, sell on downward crossover.
pub struct MomentumFactor {
    config: MomentumConfig,
    fast_ema: f64,
    slow_ema: f64,
    prev_crossover: f64,
    tick_count: usize,
}

impl MomentumFactor {
    fn new(config: MomentumConfig) -> Self {
        Self {
            config,
            fast_ema: 0.0,
            slow_ema: 0.0,
            prev_crossover: 0.0,
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: MomentumConfig = serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn fast_alpha(&self) -> f64 {
        2.0 / (self.config.fast_period as f64 + 1.0)
    }

    fn slow_alpha(&self) -> f64 {
        2.0 / (self.config.slow_period as f64 + 1.0)
    }
}

impl AlphaFactor for MomentumFactor {
    fn name(&self) -> &str {
        "equity-momentum"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::EquityBar {
            return None;
        }

        let close = input.payload.get("close")?.as_f64()?;

        self.tick_count += 1;

        if self.tick_count == 1 {
            self.fast_ema = close;
            self.slow_ema = close;
            self.prev_crossover = 0.0;
            return None;
        }

        self.fast_ema = self.fast_alpha() * close + (1.0 - self.fast_alpha()) * self.fast_ema;
        self.slow_ema = self.slow_alpha() * close + (1.0 - self.slow_alpha()) * self.slow_ema;

        if !self.warmup_complete() {
            return None;
        }

        let crossover = self.fast_ema - self.slow_ema;
        let prev = self.prev_crossover;
        self.prev_crossover = crossover;

        // Detect crossover event
        if prev <= 0.0 && crossover > self.config.signal_threshold * close {
            let confidence = (crossover.abs() / close).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "fast_ema": self.fast_ema,
                "slow_ema": self.slow_ema,
                "crossover": crossover,
            }));
            return Some(signal);
        }

        if prev >= 0.0 && crossover < -self.config.signal_threshold * close {
            let confidence = (crossover.abs() / close).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "fast_ema": self.fast_ema,
                "slow_ema": self.slow_ema,
                "crossover": crossover,
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.slow_period
    }

    fn reset(&mut self) {
        self.fast_ema = 0.0;
        self.slow_ema = 0.0;
        self.prev_crossover = 0.0;
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_equity_input(symbol: &str, close: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::EquityBar,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "open": close * 0.99,
                "high": close * 1.01,
                "low": close * 0.98,
                "close": close,
                "volume": 1000000.0,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_buy_signal_on_upward_crossover() {
        let mut factor = MomentumFactor::from_params(&serde_json::json!({
            "fast_period": 3,
            "slow_period": 5,
            "signal_threshold": 0.0001,
        }));

        // Feed declining prices to establish downward crossover
        for _ in 0..6 {
            factor.process(&make_equity_input("AAPL", 90.0));
        }

        // Now spike up sharply to cause fast EMA to cross above slow EMA
        let mut signal = None;
        for _ in 0..5 {
            if let Some(s) = factor.process(&make_equity_input("AAPL", 110.0)) {
                signal = Some(s);
                break;
            }
        }
        assert!(signal.is_some(), "Expected buy signal on upward crossover");
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_on_downward_crossover() {
        let mut factor = MomentumFactor::from_params(&serde_json::json!({
            "fast_period": 3,
            "slow_period": 5,
            "signal_threshold": 0.0001,
        }));

        // Feed rising prices
        for _ in 0..6 {
            factor.process(&make_equity_input("AAPL", 110.0));
        }

        // Now drop sharply
        let mut signal = None;
        for _ in 0..5 {
            if let Some(s) = factor.process(&make_equity_input("AAPL", 90.0)) {
                signal = Some(s);
                break;
            }
        }
        assert!(
            signal.is_some(),
            "Expected sell signal on downward crossover"
        );
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }
}
