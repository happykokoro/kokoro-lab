use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
struct MeanReversionConfig {
    #[serde(default = "default_window_size")]
    window_size: usize,
    #[serde(default = "default_num_std_devs")]
    num_std_devs: f64,
}

fn default_window_size() -> usize {
    20
}
fn default_num_std_devs() -> f64 {
    2.0
}

impl Default for MeanReversionConfig {
    fn default() -> Self {
        Self {
            window_size: default_window_size(),
            num_std_devs: default_num_std_devs(),
        }
    }
}

/// Bollinger Bands mean reversion factor.
/// Buy when price dips below lower band, sell when it rises above upper band.
pub struct MeanReversionFactor {
    config: MeanReversionConfig,
    prices: VecDeque<f64>,
    tick_count: usize,
}

impl MeanReversionFactor {
    fn new(config: MeanReversionConfig) -> Self {
        Self {
            config,
            prices: VecDeque::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: MeanReversionConfig =
            serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn sma(&self) -> f64 {
        if self.prices.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.prices.iter().sum();
        sum / self.prices.len() as f64
    }

    fn std_dev(&self, mean: f64) -> f64 {
        if self.prices.len() < 2 {
            return 0.0;
        }
        let variance =
            self.prices.iter().map(|p| (p - mean).powi(2)).sum::<f64>() / self.prices.len() as f64;
        variance.sqrt()
    }
}

impl AlphaFactor for MeanReversionFactor {
    fn name(&self) -> &str {
        "equity-mean-reversion"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::EquityBar {
            return None;
        }

        let close = input.payload.get("close")?.as_f64()?;

        self.tick_count += 1;
        self.prices.push_back(close);
        if self.prices.len() > self.config.window_size {
            self.prices.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        let mean = self.sma();
        let std = self.std_dev(mean);
        if std < f64::EPSILON {
            return None;
        }

        let upper = mean + self.config.num_std_devs * std;
        let lower = mean - self.config.num_std_devs * std;
        let band_width = upper - lower;

        if close < lower {
            let distance = lower - close;
            let confidence = (distance / band_width).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "sma": mean,
                "upper_band": upper,
                "lower_band": lower,
                "std_dev": std,
            }));
            return Some(signal);
        }

        if close > upper {
            let distance = close - upper;
            let confidence = (distance / band_width).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "sma": mean,
                "upper_band": upper,
                "lower_band": lower,
                "std_dev": std,
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.window_size
    }

    fn reset(&mut self) {
        self.prices.clear();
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
                "open": close,
                "high": close,
                "low": close,
                "close": close,
                "volume": 1000000.0,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_buy_signal_below_lower_band() {
        let mut factor = MeanReversionFactor::from_params(&serde_json::json!({
            "window_size": 10,
            "num_std_devs": 2.0,
        }));

        // Fill with stable prices
        for _ in 0..10 {
            factor.process(&make_equity_input("AAPL", 100.0));
        }
        // Add some variance
        for &p in &[
            101.0, 99.0, 102.0, 98.0, 101.0, 99.0, 100.0, 101.0, 99.0, 100.0,
        ] {
            factor.process(&make_equity_input("AAPL", p));
        }

        // Price drops far below
        let signal = factor.process(&make_equity_input("AAPL", 90.0));
        assert!(signal.is_some(), "Expected buy signal below lower band");
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_above_upper_band() {
        let mut factor = MeanReversionFactor::from_params(&serde_json::json!({
            "window_size": 10,
            "num_std_devs": 2.0,
        }));

        // Fill with varying prices to get meaningful std dev
        for &p in &[
            99.0, 101.0, 98.0, 102.0, 99.0, 101.0, 100.0, 99.0, 101.0, 100.0,
        ] {
            factor.process(&make_equity_input("AAPL", p));
        }

        // Price spikes far above
        let signal = factor.process(&make_equity_input("AAPL", 115.0));
        assert!(signal.is_some(), "Expected sell signal above upper band");
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }
}
