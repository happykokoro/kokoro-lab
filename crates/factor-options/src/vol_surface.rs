use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
struct VolSurfaceConfig {
    #[serde(default = "default_iv_lookback")]
    iv_lookback: usize,
    #[serde(default = "default_deviation_threshold")]
    deviation_threshold: f64,
}

fn default_iv_lookback() -> usize {
    20
}
fn default_deviation_threshold() -> f64 {
    0.1
}

impl Default for VolSurfaceConfig {
    fn default() -> Self {
        Self {
            iv_lookback: default_iv_lookback(),
            deviation_threshold: default_deviation_threshold(),
        }
    }
}

/// Volatility surface factor for options.
/// Tracks ATM implied volatility and signals when it deviates from historical mean.
/// Buy when IV is underpriced (below mean - threshold), sell when IV is overpriced.
pub struct VolSurfaceFactor {
    config: VolSurfaceConfig,
    iv_history: VecDeque<f64>,
    tick_count: usize,
}

impl VolSurfaceFactor {
    fn new(config: VolSurfaceConfig) -> Self {
        Self {
            config,
            iv_history: VecDeque::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: VolSurfaceConfig = serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    fn mean_iv(&self) -> f64 {
        if self.iv_history.is_empty() {
            return 0.0;
        }
        self.iv_history.iter().sum::<f64>() / self.iv_history.len() as f64
    }
}

impl AlphaFactor for VolSurfaceFactor {
    fn name(&self) -> &str {
        "options-vol-surface"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::OptionsChain {
            return None;
        }

        // Extract ATM IV from payload
        let atm_iv = input.payload.get("atm_iv")?.as_f64()?;

        self.tick_count += 1;
        self.iv_history.push_back(atm_iv);
        if self.iv_history.len() > self.config.iv_lookback {
            self.iv_history.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        let mean = self.mean_iv();
        if mean < f64::EPSILON {
            return None;
        }

        let deviation = (atm_iv - mean) / mean;

        if deviation < -self.config.deviation_threshold {
            // IV underpriced — buy vol
            let confidence = (deviation.abs() / self.config.deviation_threshold).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "atm_iv": atm_iv,
                "mean_iv": mean,
                "deviation": deviation,
            }));
            return Some(signal);
        }

        if deviation > self.config.deviation_threshold {
            // IV overpriced — sell vol
            let confidence = (deviation.abs() / self.config.deviation_threshold).min(1.0);
            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Sell,
                confidence,
                120,
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "atm_iv": atm_iv,
                "mean_iv": mean,
                "deviation": deviation,
            }));
            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.iv_lookback
    }

    fn reset(&mut self) {
        self.iv_history.clear();
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_options_input(symbol: &str, atm_iv: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::OptionsChain,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "atm_iv": atm_iv,
                "underlying_price": 100.0,
                "expiry": "2026-04-18",
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_buy_signal_underpriced_vol() {
        let mut factor = VolSurfaceFactor::from_params(&serde_json::json!({
            "iv_lookback": 10,
            "deviation_threshold": 0.1,
        }));

        // Build history at IV = 0.25
        for _ in 0..10 {
            factor.process(&make_options_input("SPY", 0.25));
        }

        // IV drops to 0.20 (deviation = -0.20, below -0.10 threshold)
        let signal = factor.process(&make_options_input("SPY", 0.20));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_overpriced_vol() {
        let mut factor = VolSurfaceFactor::from_params(&serde_json::json!({
            "iv_lookback": 10,
            "deviation_threshold": 0.1,
        }));

        // Build history at IV = 0.20
        for _ in 0..10 {
            factor.process(&make_options_input("SPY", 0.20));
        }

        // IV spikes to 0.30 (deviation = 0.50, above 0.10 threshold)
        let signal = factor.process(&make_options_input("SPY", 0.30));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }
}
