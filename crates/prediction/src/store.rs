use factor_core::Direction;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalTier {
    NoiseAndDensity,
    NoiseOnly,
    DensityOnly,
    #[default]
    Baseline,
}

impl SignalTier {
    pub fn classify(innovation_spike: bool, flow_event_count: usize) -> Self {
        match (innovation_spike, flow_event_count >= 10) {
            (true, true) => Self::NoiseAndDensity,
            (true, false) => Self::NoiseOnly,
            (false, true) => Self::DensityOnly,
            (false, false) => Self::Baseline,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::NoiseAndDensity => "Noise+Density",
            Self::NoiseOnly => "Noise Only",
            Self::DensityOnly => "Density Only",
            Self::Baseline => "Baseline",
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Self::NoiseAndDensity => "NoiseAndDensity",
            Self::NoiseOnly => "NoiseOnly",
            Self::DensityOnly => "DensityOnly",
            Self::Baseline => "Baseline",
        }
    }

    pub const ALL: [SignalTier; 4] = [
        Self::NoiseAndDensity,
        Self::NoiseOnly,
        Self::DensityOnly,
        Self::Baseline,
    ];
}

impl fmt::Display for SignalTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventDensity {
    Low,
    #[default]
    Medium,
    High,
}

impl EventDensity {
    pub fn from_count(count: u64) -> Self {
        match count {
            0..=9 => Self::Low,
            10..=100 => Self::Medium,
            _ => Self::High,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredictionRecord {
    pub id: String,
    pub factor_name: String,
    pub token_mint: String,
    pub direction: Direction,
    pub predicted_price: f64,
    pub prediction_bounds: (f64, f64),
    pub entry_price: f64,
    pub created_at: i64,
    pub validate_at: i64,
    #[serde(default)]
    pub event_count: u64,
    #[serde(default)]
    pub horizon_secs: Option<u64>,
    #[serde(default)]
    pub regime_label: Option<String>,
    // Signal quality context
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub innovation_spike: bool,
    #[serde(default)]
    pub innovation_amplitude: f64,
    #[serde(default)]
    pub flow_intensity: f64,
    #[serde(default)]
    pub flow_event_count: usize,
    #[serde(default)]
    pub whale_active: bool,
    #[serde(default)]
    pub cluster_active: bool,
    #[serde(default)]
    pub signal_tier: SignalTier,
}

/// Default round-trip cost in basis points (e.g. swap fees + slippage).
const DEFAULT_ROUND_TRIP_COST_BPS: f64 = 30.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationResult {
    pub prediction_id: String,
    pub factor_name: String,
    pub predicted_price: f64,
    pub actual_price: f64,
    pub direction_correct: bool,
    pub price_error: f64,
    pub within_bounds: bool,
    // Profitability metrics
    pub price_move_pct: f64,
    pub predicted_move_pct: f64,
    pub signed_pnl_bps: f64,
    pub pnl_after_costs_bps: f64,
    pub signal_tier: SignalTier,
}

pub struct PredictionStore {
    pending: Vec<PredictionRecord>,
}

impl PredictionStore {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    pub fn record(&mut self, prediction: PredictionRecord) {
        // Evict stale predictions older than 24h
        let cutoff = prediction.created_at - 86400;
        self.pending.retain(|p| p.created_at >= cutoff);

        // Insert sorted by validate_at for efficient due_for_validation
        let pos = self
            .pending
            .partition_point(|p| p.validate_at <= prediction.validate_at);
        self.pending.insert(pos, prediction);
    }

    pub fn due_for_validation(&self, now: i64) -> Vec<PredictionRecord> {
        self.pending
            .iter()
            .take_while(|p| p.validate_at <= now)
            .cloned()
            .collect()
    }

    pub fn remove_validated(&mut self, ids: &[String]) {
        self.pending.retain(|p| !ids.contains(&p.id));
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn increment_event_counts(&mut self, token_mint: &str) {
        for pred in &mut self.pending {
            if pred.token_mint == token_mint {
                pred.event_count += 1;
            }
        }
    }

    pub fn validate(
        prediction: &PredictionRecord,
        actual_price: f64,
        hold_threshold: f64,
    ) -> ValidationResult {
        let direction_correct = match prediction.direction {
            Direction::Buy => actual_price > prediction.entry_price,
            Direction::Sell => actual_price < prediction.entry_price,
            Direction::Hold => {
                (actual_price - prediction.entry_price).abs() / prediction.entry_price
                    < hold_threshold
            }
        };
        let within_bounds = actual_price >= prediction.prediction_bounds.0
            && actual_price <= prediction.prediction_bounds.1;

        let entry = prediction.entry_price;
        let price_move_pct = if entry > 0.0 {
            (actual_price - entry) / entry
        } else {
            0.0
        };
        let predicted_move_pct = if entry > 0.0 {
            (prediction.predicted_price - entry) / entry
        } else {
            0.0
        };

        // Signed P&L: positive when direction and move agree
        let signed_pnl_bps = match prediction.direction {
            Direction::Buy => price_move_pct * 10_000.0,
            Direction::Sell => -price_move_pct * 10_000.0,
            Direction::Hold => 0.0,
        };
        let pnl_after_costs_bps = signed_pnl_bps - DEFAULT_ROUND_TRIP_COST_BPS;

        ValidationResult {
            prediction_id: prediction.id.clone(),
            factor_name: prediction.factor_name.clone(),
            predicted_price: prediction.predicted_price,
            actual_price,
            direction_correct,
            price_error: (prediction.predicted_price - actual_price).abs() / actual_price,
            within_bounds,
            price_move_pct,
            predicted_move_pct,
            signed_pnl_bps,
            pnl_after_costs_bps,
            signal_tier: prediction.signal_tier,
        }
    }
}

impl Default for PredictionStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_prediction(id: &str, validate_at: i64) -> PredictionRecord {
        PredictionRecord {
            id: id.to_string(),
            factor_name: "test".to_string(),
            token_mint: "SOL".to_string(),
            direction: Direction::Buy,
            predicted_price: 105.0,
            prediction_bounds: (100.0, 110.0),
            entry_price: 100.0,
            created_at: 1000,
            validate_at,
            event_count: 0,
            horizon_secs: None,
            regime_label: None,
            confidence: 0.0,
            innovation_spike: false,
            innovation_amplitude: 0.0,
            flow_intensity: 0.0,
            flow_event_count: 0,
            whale_active: false,
            cluster_active: false,
            signal_tier: SignalTier::Baseline,
        }
    }

    #[test]
    fn test_record_and_retrieve() {
        let mut store = PredictionStore::new();
        store.record(make_prediction("a", 2000));
        store.record(make_prediction("b", 1500));
        store.record(make_prediction("c", 2500));

        assert_eq!(store.pending_count(), 3);

        let due = store.due_for_validation(2000);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].id, "b");
        assert_eq!(due[1].id, "a");
    }

    #[test]
    fn test_remove_validated() {
        let mut store = PredictionStore::new();
        store.record(make_prediction("a", 2000));
        store.record(make_prediction("b", 2000));
        store.record(make_prediction("c", 3000));

        store.remove_validated(&["a".to_string(), "b".to_string()]);
        assert_eq!(store.pending_count(), 1);
        assert_eq!(store.pending[0].id, "c");
    }

    #[test]
    fn test_validate_buy_correct() {
        let pred = make_prediction("a", 2000);
        let result = PredictionStore::validate(&pred, 107.0, 0.01);
        assert!(result.direction_correct);
        assert!(result.within_bounds);
        // Relative error: |105 - 107| / 107
        let expected = (105.0 - 107.0_f64).abs() / 107.0;
        assert!((result.price_error - expected).abs() < 1e-10);
    }

    #[test]
    fn test_validate_buy_wrong_direction() {
        let pred = make_prediction("a", 2000);
        let result = PredictionStore::validate(&pred, 95.0, 0.01);
        assert!(!result.direction_correct);
        assert!(!result.within_bounds);
    }

    #[test]
    fn test_validate_outside_bounds() {
        let pred = make_prediction("a", 2000);
        let result = PredictionStore::validate(&pred, 115.0, 0.01);
        assert!(result.direction_correct);
        assert!(!result.within_bounds);
    }

    #[test]
    fn test_empty_store() {
        let store = PredictionStore::new();
        assert_eq!(store.pending_count(), 0);
        assert!(store.due_for_validation(9999).is_empty());
    }

    #[test]
    fn test_event_density_from_count() {
        assert_eq!(EventDensity::from_count(0), EventDensity::Low);
        assert_eq!(EventDensity::from_count(9), EventDensity::Low);
        assert_eq!(EventDensity::from_count(10), EventDensity::Medium);
        assert_eq!(EventDensity::from_count(100), EventDensity::Medium);
        assert_eq!(EventDensity::from_count(101), EventDensity::High);
    }

    #[test]
    fn test_event_density_label() {
        assert_eq!(EventDensity::Low.label(), "low");
        assert_eq!(EventDensity::Medium.label(), "medium");
        assert_eq!(EventDensity::High.label(), "high");
    }

    #[test]
    fn test_increment_event_counts() {
        let mut store = PredictionStore::new();
        store.record(make_prediction("a", 2000));
        store.record(PredictionRecord {
            token_mint: "ETH".to_string(),
            ..make_prediction("b", 2000)
        });

        store.increment_event_counts("SOL");
        store.increment_event_counts("SOL");

        let due = store.due_for_validation(2000);
        let sol_pred = due.iter().find(|p| p.token_mint == "SOL").unwrap();
        let eth_pred = due.iter().find(|p| p.token_mint == "ETH").unwrap();
        assert_eq!(sol_pred.event_count, 2);
        assert_eq!(eth_pred.event_count, 0);
    }

    #[test]
    fn test_prediction_record_backward_compat() {
        let json = r#"{
            "id": "a",
            "factor_name": "test",
            "token_mint": "SOL",
            "direction": "Buy",
            "predicted_price": 105.0,
            "prediction_bounds": [100.0, 110.0],
            "entry_price": 100.0,
            "created_at": 1000,
            "validate_at": 2000
        }"#;
        let record: PredictionRecord = serde_json::from_str(json).unwrap();
        assert_eq!(record.event_count, 0);
        assert!(record.horizon_secs.is_none());
        assert!(record.regime_label.is_none());
        assert_eq!(record.signal_tier, SignalTier::Baseline);
        assert!(!record.innovation_spike);
        assert_eq!(record.flow_event_count, 0);
    }

    #[test]
    fn test_signal_tier_classify() {
        assert_eq!(SignalTier::classify(true, 15), SignalTier::NoiseAndDensity);
        assert_eq!(SignalTier::classify(true, 5), SignalTier::NoiseOnly);
        assert_eq!(SignalTier::classify(false, 20), SignalTier::DensityOnly);
        assert_eq!(SignalTier::classify(false, 3), SignalTier::Baseline);
        // Edge case: exactly 10 events → density threshold met
        assert_eq!(SignalTier::classify(true, 10), SignalTier::NoiseAndDensity);
        assert_eq!(SignalTier::classify(false, 10), SignalTier::DensityOnly);
    }

    #[test]
    fn test_validate_pnl_metrics() {
        // Buy at 100, price goes to 107 → +700 bps raw, +670 after costs
        let pred = make_prediction("a", 2000);
        let result = PredictionStore::validate(&pred, 107.0, 0.01);
        assert!(result.direction_correct);
        assert!((result.price_move_pct - 0.07).abs() < 1e-10);
        assert!((result.signed_pnl_bps - 700.0).abs() < 1e-6);
        assert!((result.pnl_after_costs_bps - 670.0).abs() < 1e-6);
        assert_eq!(result.signal_tier, SignalTier::Baseline);

        // Buy at 100, price goes to 95 → -500 bps raw, -530 after costs
        let result2 = PredictionStore::validate(&pred, 95.0, 0.01);
        assert!(!result2.direction_correct);
        assert!((result2.signed_pnl_bps - (-500.0)).abs() < 1e-6);
        assert!((result2.pnl_after_costs_bps - (-530.0)).abs() < 1e-6);
    }

    #[test]
    fn test_validate_sell_pnl() {
        let mut pred = make_prediction("a", 2000);
        pred.direction = Direction::Sell;
        // Sell at 100, price drops to 95 → +500 bps (correct direction)
        let result = PredictionStore::validate(&pred, 95.0, 0.01);
        assert!(result.direction_correct);
        assert!((result.signed_pnl_bps - 500.0).abs() < 1e-6);
    }
}
