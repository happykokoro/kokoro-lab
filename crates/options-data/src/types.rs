use serde::{Deserialize, Serialize};

/// A single option contract with market data and Greeks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionContract {
    pub strike: f64,
    pub expiration: String,
    pub bid: f64,
    pub ask: f64,
    pub last: f64,
    pub volume: u64,
    pub open_interest: u64,
    pub implied_vol: f64,
    pub delta: f64,
    pub gamma: f64,
    pub theta: f64,
    pub vega: f64,
}

/// A full options chain for an underlying at a given snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionsChain {
    pub underlying: String,
    pub underlying_price: f64,
    pub timestamp: String,
    pub expirations: Vec<ExpirationSlice>,
}

/// Options data for a single expiration date.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpirationSlice {
    pub expiration: String,
    /// Days to expiration (calendar days).
    pub dte: f64,
    pub calls: Vec<OptionContract>,
    pub puts: Vec<OptionContract>,
    /// ATM implied volatility for this expiration.
    pub atm_iv: f64,
    /// 25-delta risk reversal (call25d_iv - put25d_iv).
    pub skew_25d: f64,
}

/// Config for the options data adapter.
#[derive(Debug, Clone)]
pub struct OptionsDataConfig {
    /// Underlying symbols to track (e.g. "AAPL", "SPY").
    pub symbols: Vec<String>,
    /// Risk-free rate (annualized) for Black-Scholes.
    pub risk_free_rate: f64,
    /// Expirations to simulate: days out (e.g. [7, 14, 30, 60]).
    pub dte_targets: Vec<u32>,
    /// Poll interval in seconds (paper mode).
    pub poll_interval_secs: u64,
}

impl Default for OptionsDataConfig {
    fn default() -> Self {
        Self {
            symbols: vec!["SPY".to_string(), "QQQ".to_string()],
            risk_free_rate: 0.05,
            dte_targets: vec![7, 14, 30, 60],
            poll_interval_secs: 60,
        }
    }
}

impl OptionsDataConfig {
    pub fn from_env() -> Self {
        let symbols = std::env::var("OPTIONS_SYMBOLS")
            .unwrap_or_else(|_| "SPY,QQQ".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        let risk_free_rate = std::env::var("OPTIONS_RISK_FREE_RATE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.05);
        let poll_interval_secs = std::env::var("OPTIONS_POLL_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60);
        Self {
            symbols,
            risk_free_rate,
            dte_targets: vec![7, 14, 30, 60],
            poll_interval_secs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let cfg = OptionsDataConfig::default();
        assert!(!cfg.symbols.is_empty());
        assert!(cfg.risk_free_rate > 0.0);
        assert!(!cfg.dte_targets.is_empty());
    }

    #[test]
    fn test_options_chain_serde_roundtrip() {
        let chain = OptionsChain {
            underlying: "SPY".to_string(),
            underlying_price: 500.0,
            timestamp: "2026-03-06T10:00:00Z".to_string(),
            expirations: vec![ExpirationSlice {
                expiration: "2026-03-13".to_string(),
                dte: 7.0,
                calls: vec![],
                puts: vec![],
                atm_iv: 0.18,
                skew_25d: -0.03,
            }],
        };
        let json = serde_json::to_string(&chain).unwrap();
        let back: OptionsChain = serde_json::from_str(&json).unwrap();
        assert_eq!(back.underlying, "SPY");
        assert!((back.expirations[0].atm_iv - 0.18).abs() < f64::EPSILON);
    }
}
