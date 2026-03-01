pub mod warmup;

use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  AlphaFactor trait — the core abstraction for all signal sources
// ══════════════════════════════════════════════════════════════════

/// Every signal source (swap momentum, order flow, regime, AI, etc.)
/// implements this trait. Factors are independent, composable units
/// that produce alpha signals.
pub trait AlphaFactor: Send + Sync {
    /// Unique name of this factor (e.g. "swap-momentum", "order-flow").
    fn name(&self) -> &str;

    /// Process a single input and optionally produce a signal.
    /// Reads shared state from the blackboard (read-only during processing).
    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal>;

    /// True once the factor has accumulated enough data to produce reliable signals.
    fn warmup_complete(&self) -> bool;

    /// Reset internal state (e.g. between backtest runs).
    fn reset(&mut self);

    /// Feed prediction error back to internal calibration (e.g. conformal wrappers).
    /// Default: no-op. Factors with per-horizon calibration override this.
    fn record_prediction_error(
        &mut self,
        _token_mint: &str,
        _horizon_secs: u64,
        _predicted: f64,
        _actual: f64,
    ) {
    }

    /// Enable per-tick detail event collection (opt-in for diagnostics).
    fn enable_details(&mut self) {}

    /// Drain collected detail events since last call.
    fn take_detail_events(&mut self) -> Vec<serde_json::Value> {
        Vec::new()
    }
}

// ══════════════════════════════════════════════════════════════════
//  AlphaSignal — the output of every factor
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonPrediction {
    pub horizon_secs: u64,
    pub predicted_price: f64,
    pub prediction_bounds: (f64, f64),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlphaSignal {
    pub factor_name: String,
    pub token_mint: String,
    pub direction: Direction,
    pub confidence: f64,
    pub metadata: serde_json::Value,
    pub timestamp: i64,
    pub ttl_seconds: u64,
    /// Chain identifier (e.g., "solana", "ethereum", "base"). None = default chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<String>,
    #[serde(default)]
    pub predicted_price: Option<f64>,
    #[serde(default)]
    pub prediction_horizon_secs: Option<u64>,
    #[serde(default)]
    pub prediction_bounds: Option<(f64, f64)>,
    #[serde(default)]
    pub predictions: Vec<HorizonPrediction>,
}

impl AlphaSignal {
    pub fn new(
        factor_name: &str,
        token_mint: &str,
        direction: Direction,
        confidence: f64,
        ttl_seconds: u64,
    ) -> Self {
        Self {
            factor_name: factor_name.to_string(),
            token_mint: token_mint.to_string(),
            direction,
            confidence: confidence.clamp(0.0, 1.0),
            metadata: serde_json::Value::Null,
            timestamp: chrono::Utc::now().timestamp(),
            ttl_seconds,
            predicted_price: None,
            prediction_horizon_secs: None,
            prediction_bounds: None,
            predictions: Vec::new(),
            chain: None,
        }
    }

    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = metadata;
        self
    }

    pub fn with_chain(mut self, chain: &str) -> Self {
        self.chain = Some(chain.to_string());
        self
    }

    pub fn with_prediction(mut self, price: f64, horizon_secs: u64, bounds: (f64, f64)) -> Self {
        self.predicted_price = Some(price);
        self.prediction_horizon_secs = Some(horizon_secs);
        self.prediction_bounds = Some(bounds);
        self.predictions.push(HorizonPrediction {
            horizon_secs,
            predicted_price: price,
            prediction_bounds: bounds,
        });
        self
    }

    pub fn with_predictions(mut self, predictions: Vec<HorizonPrediction>) -> Self {
        self.predictions = predictions;
        if let Some(first) = self.predictions.first() {
            self.predicted_price = Some(first.predicted_price);
            self.prediction_horizon_secs = Some(first.horizon_secs);
            self.prediction_bounds = Some(first.prediction_bounds);
        }
        self
    }

    pub fn is_expired(&self) -> bool {
        let now = chrono::Utc::now().timestamp();
        now - self.timestamp > self.ttl_seconds as i64
    }

    /// Decay confidence linearly toward 0 as the signal ages.
    pub fn decayed_confidence(&self) -> f64 {
        let now = chrono::Utc::now().timestamp();
        let age = (now - self.timestamp).max(0) as f64;
        let ttl = self.ttl_seconds as f64;
        if age >= ttl {
            return 0.0;
        }
        self.confidence * (1.0 - age / ttl)
    }
}

// ══════════════════════════════════════════════════════════════════
//  Direction enum
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Buy,
    Sell,
    Hold,
}

// ══════════════════════════════════════════════════════════════════
//  FactorRole — how a factor participates in composition
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FactorRole {
    /// Can initiate a trade. At least one primary signal required.
    Primary,
    /// Can boost a primary signal's confidence. Cannot initiate alone.
    Confirmation,
    /// Veto power only. Can reject, cannot create or boost.
    Filter,
    /// Paper-testing. Runs and records, zero trading impact.
    Observer,
}

// ══════════════════════════════════════════════════════════════════
//  FactorInput — unified input envelope for all factors
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorInput {
    pub input_type: FactorInputType,
    pub token_mint: String,
    pub timestamp: i64,
    pub payload: serde_json::Value,
    /// Chain identifier (e.g., "solana", "ethereum", "base"). None = default chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactorInputType {
    Swap,
    PriceUpdate,
    OfiUpdate,
    ClusterEvent,
    TokenDiscovery,
    DepthUpdate,
    // Multi-asset support
    CexTrade,
    Orderbook,
    PredictionMarket,
    EquityBar,
    OptionsChain,
    ForexTick,
    // Social / sentiment data
    SocialSentiment,
    #[serde(other)]
    Custom,
}

// ══════════════════════════════════════════════════════════════════
//  FactorConfig — per-factor configuration from strategy.toml
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorConfig {
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub scope: Vec<String>,
    pub role: FactorRole,
    #[serde(default = "default_weight")]
    pub weight: f64,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: u64,
    #[serde(default)]
    pub circuit_breaker_consecutive_losses: Option<u32>,
    #[serde(default)]
    pub risk_budget_pct: Option<f64>,
    #[serde(default = "default_params")]
    pub params: serde_json::Value,
}

fn default_params() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

fn default_weight() -> f64 {
    1.0
}

fn default_ttl() -> u64 {
    120
}

impl FactorConfig {
    /// Check if this factor's scope matches the given token pair.
    /// Empty scope means "all tokens".
    /// Scope entries like "SOL/*" match any pair starting with "SOL/".
    pub fn matches_scope(&self, token_pair: &str) -> bool {
        if self.scope.is_empty() {
            return true;
        }
        self.scope.iter().any(|pattern| {
            if pattern.ends_with("/*") {
                let prefix = &pattern[..pattern.len() - 2];
                token_pair.starts_with(prefix)
            } else {
                pattern == token_pair
            }
        })
    }
}

// ══════════════════════════════════════════════════════════════════
//  CompositionConfig — global composition settings
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompositionConfig {
    #[serde(default = "default_true")]
    pub require_primary: bool,
    #[serde(default = "default_amplification_cap")]
    pub amplification_cap: f64,
    #[serde(default = "default_correlation_threshold")]
    pub correlation_warning_threshold: f64,
}

fn default_true() -> bool {
    true
}

fn default_amplification_cap() -> f64 {
    1.2
}

fn default_correlation_threshold() -> f64 {
    0.7
}

impl Default for CompositionConfig {
    fn default() -> Self {
        Self {
            require_primary: true,
            amplification_cap: 1.2,
            correlation_warning_threshold: 0.7,
        }
    }
}

// ══════════════════════════════════════════════════════════════════
//  CompositionDiagnostics — intermediate values from composition
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CompositionDiagnostics {
    pub buy_weight: f64,
    pub sell_weight: f64,
    pub hold_weight: f64,
    pub accuracy_multiplier: f64,
    pub prediction_alignment: f64,
    pub confirmation_boost: f64,
    pub filter_certainty: Option<f64>,
    pub filter_action: String,
    pub dampening_factor: f64,
    pub pre_dampen_confidence: f64,
    pub post_dampen_confidence: f64,
}

// ══════════════════════════════════════════════════════════════════
//  ComposedSignal — the output of the composition pipeline
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposedSignal {
    pub token_mint: String,
    pub direction: Direction,
    pub confidence: f64,
    pub contributing_factors: Vec<String>,
    pub vetoed_by: Option<String>,
    pub timestamp: i64,
    #[serde(default)]
    pub predictions: Vec<HorizonPrediction>,
    #[serde(default)]
    pub diagnostics: Option<CompositionDiagnostics>,
}

// ══════════════════════════════════════════════════════════════════
//  Tests
// ══════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_alpha_signal_clamps_confidence() {
        let signal = AlphaSignal::new("test", "SOL", Direction::Buy, 1.5, 60);
        assert_eq!(signal.confidence, 1.0);

        let signal = AlphaSignal::new("test", "SOL", Direction::Sell, -0.5, 60);
        assert_eq!(signal.confidence, 0.0);
    }

    #[test]
    fn test_alpha_signal_expiry() {
        let mut signal = AlphaSignal::new("test", "SOL", Direction::Buy, 0.8, 60);
        assert!(!signal.is_expired());

        // Force expiry by setting timestamp in the past
        signal.timestamp -= 120;
        assert!(signal.is_expired());
    }

    #[test]
    fn test_alpha_signal_decayed_confidence() {
        let mut signal = AlphaSignal::new("test", "SOL", Direction::Buy, 1.0, 100);

        // Fresh signal: full confidence
        assert!((signal.decayed_confidence() - 1.0).abs() < 0.05);

        // Half expired: ~50% confidence
        signal.timestamp = chrono::Utc::now().timestamp() - 50;
        assert!((signal.decayed_confidence() - 0.5).abs() < 0.05);

        // Fully expired: 0 confidence
        signal.timestamp = chrono::Utc::now().timestamp() - 200;
        assert_eq!(signal.decayed_confidence(), 0.0);
    }

    #[test]
    fn test_factor_config_scope_matching() {
        let config = FactorConfig {
            name: "test".into(),
            enabled: true,
            scope: vec!["SOL/*".into()],
            role: FactorRole::Primary,
            weight: 1.0,
            ttl_seconds: 120,
            circuit_breaker_consecutive_losses: None,
            risk_budget_pct: None,
            params: default_params(),
        };

        assert!(config.matches_scope("SOL/BONK"));
        assert!(config.matches_scope("SOL/JUP"));
        assert!(!config.matches_scope("ETH/USDC"));

        // Empty scope matches everything
        let config_all = FactorConfig {
            scope: vec![],
            ..config
        };
        assert!(config_all.matches_scope("anything"));
    }

    #[test]
    fn test_factor_role_serialization() {
        let json = serde_json::to_string(&FactorRole::Primary).unwrap();
        assert_eq!(json, "\"primary\"");

        let back: FactorRole = serde_json::from_str("\"observer\"").unwrap();
        assert_eq!(back, FactorRole::Observer);
    }

    #[test]
    fn test_alpha_signal_prediction_roundtrip() {
        let signal = AlphaSignal::new("test", "SOL", Direction::Buy, 0.9, 60).with_prediction(
            105.0,
            300,
            (100.0, 110.0),
        );

        let json = serde_json::to_string(&signal).unwrap();
        let back: AlphaSignal = serde_json::from_str(&json).unwrap();

        assert_eq!(back.predicted_price, Some(105.0));
        assert_eq!(back.prediction_horizon_secs, Some(300));
        assert_eq!(back.prediction_bounds, Some((100.0, 110.0)));
    }

    #[test]
    fn test_alpha_signal_backward_compat_without_prediction() {
        // Signals serialized without prediction fields should deserialize fine
        let json = r#"{
            "factor_name": "test",
            "token_mint": "SOL",
            "direction": "Buy",
            "confidence": 0.8,
            "metadata": null,
            "timestamp": 1000,
            "ttl_seconds": 60
        }"#;
        let signal: AlphaSignal = serde_json::from_str(json).unwrap();
        assert!(signal.predicted_price.is_none());
        assert!(signal.prediction_horizon_secs.is_none());
        assert!(signal.prediction_bounds.is_none());
    }

    #[test]
    fn test_factor_config_params_default() {
        let json = r#"{
            "name": "test",
            "enabled": true,
            "scope": [],
            "role": "primary",
            "weight": 1.0,
            "ttl_seconds": 120
        }"#;
        let cfg: FactorConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.params.is_object());
    }

    #[test]
    fn test_factor_config_params_parsed() {
        let json = r#"{
            "name": "enhanced-filters",
            "enabled": true,
            "scope": [],
            "role": "primary",
            "weight": 1.0,
            "ttl_seconds": 120,
            "params": { "process_noise": [0.02, 0.002, 0.0002, 0.0002], "measurement_noise": 0.2 }
        }"#;
        let cfg: FactorConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.params.get("measurement_noise").is_some());
    }
}
