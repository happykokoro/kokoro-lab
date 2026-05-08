use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
struct GammaScalpingConfig {
    /// Minimum gamma (per dollar of underlying) to qualify as "high gamma near expiry".
    #[serde(default = "default_min_gamma")]
    min_gamma: f64,
    /// Maximum DTE (days to expiration) to qualify as "near expiry".
    #[serde(default = "default_max_dte")]
    max_dte: f64,
    /// Lookback window for realized vol computation (number of price observations).
    #[serde(default = "default_rv_lookback")]
    rv_lookback: usize,
    /// Threshold: realized vol must exceed implied vol by this fraction to signal.
    /// E.g. 0.05 means RV > IV + 5% of IV.
    #[serde(default = "default_rv_iv_edge")]
    rv_iv_edge: f64,
}

fn default_min_gamma() -> f64 {
    0.01
}
fn default_max_dte() -> f64 {
    21.0
}
fn default_rv_lookback() -> usize {
    20
}
fn default_rv_iv_edge() -> f64 {
    0.05
}

impl Default for GammaScalpingConfig {
    fn default() -> Self {
        Self {
            min_gamma: default_min_gamma(),
            max_dte: default_max_dte(),
            rv_lookback: default_rv_lookback(),
            rv_iv_edge: default_rv_iv_edge(),
        }
    }
}

/// Gamma scalping factor.
///
/// Detects long-gamma opportunities: positions where high realized vol exceeds
/// implied vol near expiry, creating a profitable dynamic delta-hedging edge.
///
/// Signal logic:
/// - Extract ATM gamma, ATM IV, and nearest-expiry DTE from the options chain payload.
/// - Accumulate underlying prices to compute rolling realized volatility (annualized).
/// - Buy signal when: DTE <= max_dte AND gamma >= min_gamma AND RV > IV + rv_iv_edge.
/// - Higher confidence when RV/IV ratio is larger.
pub struct GammaScalpingFactor {
    config: GammaScalpingConfig,
    /// Rolling underlying prices for realized vol computation.
    price_history: VecDeque<f64>,
    tick_count: usize,
}

impl GammaScalpingFactor {
    fn new(config: GammaScalpingConfig) -> Self {
        Self {
            config,
            price_history: VecDeque::new(),
            tick_count: 0,
        }
    }

    pub fn from_params(params: &serde_json::Value) -> Self {
        let config: GammaScalpingConfig =
            serde_json::from_value(params.clone()).unwrap_or_default();
        Self::new(config)
    }

    /// Compute annualized realized volatility from log returns.
    fn realized_vol(&self) -> Option<f64> {
        if self.price_history.len() < 2 {
            return None;
        }
        let prices: Vec<f64> = self.price_history.iter().copied().collect();
        let returns: Vec<f64> = prices.windows(2).map(|w| (w[1] / w[0]).ln()).collect();

        let n = returns.len() as f64;
        let mean = returns.iter().sum::<f64>() / n;
        let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n;

        // Annualize: assume daily observations, 252 trading days
        let rv = variance.sqrt() * 252.0_f64.sqrt();
        Some(rv)
    }
}

impl AlphaFactor for GammaScalpingFactor {
    fn name(&self) -> &str {
        "options-gamma-scalping"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::OptionsChain {
            return None;
        }

        // Extract required fields from the options chain payload
        let underlying_price = input.payload.get("underlying_price")?.as_f64()?;
        let atm_iv = input.payload.get("atm_iv")?.as_f64()?;
        let atm_gamma = input.payload.get("atm_gamma")?.as_f64()?;
        let dte = input.payload.get("dte")?.as_f64()?;

        // Accumulate price history for realized vol
        self.tick_count += 1;
        self.price_history.push_back(underlying_price);
        if self.price_history.len() > self.config.rv_lookback {
            self.price_history.pop_front();
        }

        if !self.warmup_complete() {
            return None;
        }

        // Only consider near-expiry contracts
        if dte > self.config.max_dte {
            return None;
        }

        // Only consider high-gamma contracts
        if atm_gamma < self.config.min_gamma {
            return None;
        }

        let rv = self.realized_vol()?;

        // Long gamma when realized vol exceeds implied vol
        if rv > atm_iv * (1.0 + self.config.rv_iv_edge) {
            let rv_iv_ratio = rv / atm_iv;
            // Confidence scales with RV/IV ratio, capped at 1.0
            let confidence = ((rv_iv_ratio - 1.0) / 0.5).clamp(0.0, 1.0);

            let signal = AlphaSignal::new(
                self.name(),
                &input.token_mint,
                Direction::Buy,
                confidence,
                3600, // 1 hour TTL for options signals
            )
            .with_chain("alpaca")
            .with_metadata(serde_json::json!({
                "atm_iv": atm_iv,
                "realized_vol": rv,
                "rv_iv_ratio": rv_iv_ratio,
                "atm_gamma": atm_gamma,
                "dte": dte,
                "signal_type": "long_gamma",
            }));

            return Some(signal);
        }

        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.rv_lookback
    }

    fn reset(&mut self) {
        self.price_history.clear();
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_input(symbol: &str, price: f64, atm_iv: f64, atm_gamma: f64, dte: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::OptionsChain,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "underlying_price": price,
                "atm_iv": atm_iv,
                "atm_gamma": atm_gamma,
                "dte": dte,
            }),
            chain: Some("alpaca".to_string()),
        }
    }

    #[test]
    fn test_ignores_non_options_input() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({}));
        let input = FactorInput {
            input_type: FactorInputType::EquityBar,
            token_mint: "SPY".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({}),
            chain: None,
        };
        let signal = factor.process(&input);
        assert!(signal.is_none());
    }

    #[test]
    fn test_no_signal_before_warmup() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({
            "rv_lookback": 5,
        }));
        for _ in 0..4 {
            let signal = factor.process(&make_input("SPY", 500.0, 0.15, 0.05, 10.0));
            assert!(signal.is_none());
        }
    }

    #[test]
    fn test_long_gamma_signal_when_rv_exceeds_iv() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({
            "rv_lookback": 10,
            "min_gamma": 0.01,
            "max_dte": 21.0,
            "rv_iv_edge": 0.05,
        }));

        // Build price history with large moves to create high realized vol
        let prices = [
            500.0, 510.0, 495.0, 515.0, 490.0, 520.0, 485.0, 525.0, 480.0, 530.0, 475.0,
        ];
        for &p in &prices {
            factor.process(&make_input("SPY", p, 0.10, 0.05, 7.0));
        }

        // RV from these swings should be much higher than IV=0.10
        let signal = factor.process(&make_input("SPY", 480.0, 0.10, 0.05, 7.0));
        assert!(signal.is_some(), "should generate long gamma signal");
        let sig = signal.unwrap();
        assert_eq!(sig.direction, Direction::Buy);
    }

    #[test]
    fn test_no_signal_when_dte_too_high() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({
            "rv_lookback": 5,
            "max_dte": 21.0,
        }));
        let prices = [500.0, 510.0, 495.0, 515.0, 490.0, 520.0];
        for &p in &prices {
            let signal = factor.process(&make_input("SPY", p, 0.10, 0.05, 60.0)); // DTE=60, too far out
            assert!(signal.is_none());
        }
    }

    #[test]
    fn test_no_signal_when_gamma_too_low() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({
            "rv_lookback": 5,
            "min_gamma": 0.05,
        }));
        let prices = [500.0, 510.0, 495.0, 515.0, 490.0, 520.0];
        for &p in &prices {
            let signal = factor.process(&make_input("SPY", p, 0.10, 0.001, 7.0)); // gamma=0.001, too low
            assert!(signal.is_none());
        }
    }

    #[test]
    fn test_reset_clears_state() {
        let mut factor = GammaScalpingFactor::from_params(&serde_json::json!({
            "rv_lookback": 3,
        }));
        for &p in &[500.0, 510.0, 495.0, 515.0] {
            factor.process(&make_input("SPY", p, 0.15, 0.05, 7.0));
        }
        assert!(factor.warmup_complete());

        factor.reset();
        assert!(!factor.warmup_complete());
    }
}
