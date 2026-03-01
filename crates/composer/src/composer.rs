use crate::strategy::*;
use factor_core::{
    AlphaSignal, ComposedSignal, CompositionDiagnostics, Direction, FactorConfig, FactorRole,
    HorizonPrediction,
};
use tracing::debug;

// ══════════════════════════════════════════════════════════════════
//  Composer — composes multiple factor signals into a decision
// ══════════════════════════════════════════════════════════════════

pub struct Composer {
    strategy: Strategy,
}

impl Composer {
    pub fn new(strategy: Strategy) -> Self {
        Self { strategy }
    }

    pub fn reload(&mut self, strategy: Strategy) {
        self.strategy = strategy;
    }

    pub fn strategy(&self) -> &Strategy {
        &self.strategy
    }

    /// Compose factor signals for a specific token into a single trading decision.
    ///
    /// Processing order: Primary → Confirmation (boost) → Filter (veto) → Observer (record)
    ///
    /// Returns None if no primary signal exists (when require_primary is true).
    pub fn compose(
        &self,
        token_mint: &str,
        signals: &[AlphaSignal],
    ) -> (Option<ComposedSignal>, Vec<AlphaSignal>) {
        self.compose_with_accuracy(token_mint, signals, &std::collections::HashMap::new())
    }

    /// Compose with accuracy-based weight adjustment.
    /// `factor_accuracy` maps factor_name → directional_accuracy (0.0..1.0).
    /// Effective weight = config_weight * accuracy (factors with no accuracy data use config_weight as-is).
    pub fn compose_with_accuracy(
        &self,
        token_mint: &str,
        signals: &[AlphaSignal],
        factor_accuracy: &std::collections::HashMap<String, f64>,
    ) -> (Option<ComposedSignal>, Vec<AlphaSignal>) {
        let factor_configs: std::collections::HashMap<&str, &FactorConfig> = self
            .strategy
            .factors
            .iter()
            .filter(|f| f.enabled)
            .map(|f| (f.name.as_str(), f))
            .collect();

        // Categorize signals by role
        let mut primaries = Vec::new();
        let mut confirmations = Vec::new();
        let mut filters = Vec::new();
        let mut observers = Vec::new();

        for signal in signals {
            if signal.is_expired() {
                debug!(factor = signal.factor_name, "skipping expired signal");
                continue;
            }
            if signal.token_mint != token_mint {
                continue;
            }

            let role = factor_configs
                .get(signal.factor_name.as_str())
                .map(|c| c.role)
                .unwrap_or(FactorRole::Observer);

            match role {
                FactorRole::Primary => primaries.push(signal),
                FactorRole::Confirmation => confirmations.push(signal),
                FactorRole::Filter => filters.push(signal),
                FactorRole::Observer => observers.push(signal),
            }
        }

        // Step 1: Require at least one primary signal
        if self.strategy.composition.require_primary && primaries.is_empty() {
            return (None, observers.into_iter().cloned().collect());
        }

        // Step 2: Determine direction and base confidence from primaries
        let (
            direction,
            base_confidence,
            contributing,
            agg_buy_weight,
            agg_sell_weight,
            agg_accuracy_mult,
        ) = self.aggregate_primaries(&primaries, factor_accuracy);

        if direction == Direction::Hold {
            return (None, observers.into_iter().cloned().collect());
        }

        // Collect best prediction set from highest-confidence primary
        let best_predictions: Vec<HorizonPrediction> = primaries
            .iter()
            .filter(|s| s.direction == direction && !s.predictions.is_empty())
            .max_by(|a, b| {
                a.decayed_confidence()
                    .partial_cmp(&b.decayed_confidence())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|s| s.predictions.clone())
            .unwrap_or_default();

        // Step 3: Apply confirmation boost (capped by amplification_cap)
        let (boosted_confidence, confirmation_boost, pred_alignment) =
            self.apply_confirmations(direction, base_confidence, &confirmations);

        // Step 4: Apply filter vetoes with soft dampening
        let pre_dampen_confidence = boosted_confidence;
        let mut dampened_confidence = boosted_confidence;
        let mut diag_filter_certainty: Option<f64> = None;
        let mut diag_filter_action = String::from("none");
        let mut diag_dampening_factor = 1.0;

        for filter_signal in &filters {
            let opposing = matches!(
                (filter_signal.direction, direction),
                (Direction::Sell, Direction::Buy) | (Direction::Buy, Direction::Sell)
            );
            if opposing {
                let uncertainty = filter_signal
                    .metadata
                    .get("precision_uncertainty")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0);
                let filter_certainty = (1.0 / (1.0 + uncertainty)).clamp(0.0, 1.0);
                diag_filter_certainty = Some(filter_certainty);

                if filter_certainty > 0.8 {
                    // High certainty opposing filter: full veto
                    diag_filter_action = String::from("veto");
                    diag_dampening_factor = 0.0;
                    debug!(
                        factor = filter_signal.factor_name,
                        certainty = filter_certainty,
                        "filter vetoed signal (high certainty)"
                    );
                    let hold_weight = 1.0 - agg_buy_weight - agg_sell_weight;
                    let diagnostics = CompositionDiagnostics {
                        buy_weight: agg_buy_weight,
                        sell_weight: agg_sell_weight,
                        hold_weight: hold_weight.max(0.0),
                        accuracy_multiplier: agg_accuracy_mult,
                        prediction_alignment: pred_alignment,
                        confirmation_boost,
                        filter_certainty: diag_filter_certainty,
                        filter_action: diag_filter_action,
                        dampening_factor: diag_dampening_factor,
                        pre_dampen_confidence,
                        post_dampen_confidence: 0.0,
                    };
                    return (
                        Some(ComposedSignal {
                            token_mint: token_mint.to_string(),
                            direction,
                            confidence: 0.0,
                            contributing_factors: contributing,
                            vetoed_by: Some(filter_signal.factor_name.clone()),
                            timestamp: chrono::Utc::now().timestamp(),
                            predictions: best_predictions,
                            diagnostics: Some(diagnostics),
                        }),
                        observers.into_iter().cloned().collect(),
                    );
                } else {
                    // Proportional dampening: uncertain filter dampens less
                    diag_filter_action = String::from("dampen");
                    let factor = 1.0 - filter_certainty;
                    diag_dampening_factor *= factor;
                    dampened_confidence *= factor;
                    debug!(
                        factor = filter_signal.factor_name,
                        certainty = filter_certainty,
                        dampened = dampened_confidence,
                        "filter soft-dampened confidence"
                    );
                }
            }
        }

        // Build diagnostics
        let hold_weight = 1.0 - agg_buy_weight - agg_sell_weight;
        let diagnostics = CompositionDiagnostics {
            buy_weight: agg_buy_weight,
            sell_weight: agg_sell_weight,
            hold_weight: hold_weight.max(0.0),
            accuracy_multiplier: agg_accuracy_mult,
            prediction_alignment: pred_alignment,
            confirmation_boost,
            filter_certainty: diag_filter_certainty,
            filter_action: diag_filter_action,
            dampening_factor: diag_dampening_factor,
            pre_dampen_confidence,
            post_dampen_confidence: dampened_confidence,
        };

        // Step 5: Produce composed signal
        let composed = ComposedSignal {
            token_mint: token_mint.to_string(),
            direction,
            confidence: dampened_confidence,
            contributing_factors: contributing,
            vetoed_by: None,
            timestamp: chrono::Utc::now().timestamp(),
            predictions: best_predictions,
            diagnostics: Some(diagnostics),
        };

        (Some(composed), observers.into_iter().cloned().collect())
    }

    /// Returns (direction, base_confidence, contributing_factors, buy_weight, sell_weight, avg_accuracy_multiplier)
    fn aggregate_primaries(
        &self,
        primaries: &[&AlphaSignal],
        factor_accuracy: &std::collections::HashMap<String, f64>,
    ) -> (Direction, f64, Vec<String>, f64, f64, f64) {
        if primaries.is_empty() {
            return (Direction::Hold, 0.0, vec![], 0.0, 0.0, 1.0);
        }

        let mut buy_weight = 0.0;
        let mut sell_weight = 0.0;
        let mut contributing = Vec::new();
        let mut accuracy_sum = 0.0;

        let factor_configs: std::collections::HashMap<&str, &FactorConfig> = self
            .strategy
            .factors
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();

        for signal in primaries {
            let config_weight = factor_configs
                .get(signal.factor_name.as_str())
                .map(|c| c.weight)
                .unwrap_or(1.0);

            // D2: Scale weight by prediction accuracy when available
            let accuracy_mult = factor_accuracy
                .get(&signal.factor_name)
                .copied()
                .unwrap_or(1.0)
                .max(0.1); // Floor: 10% weight even for 0% accuracy (cold-start safety)
            accuracy_sum += accuracy_mult;
            let weight = config_weight * accuracy_mult;

            let weighted = signal.decayed_confidence() * weight;
            match signal.direction {
                Direction::Buy => buy_weight += weighted,
                Direction::Sell => sell_weight += weighted,
                Direction::Hold => {}
            }
            contributing.push(signal.factor_name.clone());
        }

        let avg_accuracy = accuracy_sum / primaries.len() as f64;

        let total = buy_weight + sell_weight;
        if total == 0.0 {
            return (Direction::Hold, 0.0, contributing, 0.0, 0.0, avg_accuracy);
        }

        if buy_weight > sell_weight {
            (
                Direction::Buy,
                (buy_weight / total).min(1.0),
                contributing,
                buy_weight,
                sell_weight,
                avg_accuracy,
            )
        } else {
            (
                Direction::Sell,
                (sell_weight / total).min(1.0),
                contributing,
                buy_weight,
                sell_weight,
                avg_accuracy,
            )
        }
    }

    /// Returns (boosted_confidence, confirmation_boost, avg_prediction_alignment)
    fn apply_confirmations(
        &self,
        direction: Direction,
        base_confidence: f64,
        confirmations: &[&AlphaSignal],
    ) -> (f64, f64, f64) {
        let mut boost = 0.0;
        let mut alignment_sum = 0.0;

        let factor_configs: std::collections::HashMap<&str, &FactorConfig> = self
            .strategy
            .factors
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();

        for signal in confirmations {
            let weight = factor_configs
                .get(signal.factor_name.as_str())
                .map(|c| c.weight)
                .unwrap_or(0.5);
            let alignment = prediction_alignment(signal, direction);
            alignment_sum += alignment;
            boost += signal.decayed_confidence() * weight * 0.2 * alignment;
        }

        let max_boost = self.strategy.composition.amplification_cap - 1.0;
        let capped_boost = boost.min(max_boost);
        let avg_alignment = if confirmations.is_empty() {
            0.0
        } else {
            alignment_sum / confirmations.len() as f64
        };

        (
            (base_confidence * (1.0 + capped_boost)).min(1.0),
            capped_boost,
            avg_alignment,
        )
    }
}

/// Compute how well a signal's predictions align with the given direction.
/// Returns 0.0..1.0 (fraction of predictions aligned). Falls back to binary
/// direction match when no predictions are available.
pub fn prediction_alignment(signal: &AlphaSignal, direction: Direction) -> f64 {
    if signal.predictions.is_empty() {
        return if signal.direction == direction {
            1.0
        } else {
            0.0
        };
    }
    let base = signal
        .metadata
        .get("filtered_price")
        .and_then(|v| v.as_f64())
        .unwrap_or(signal.predictions[0].predicted_price);
    let aligned = signal
        .predictions
        .iter()
        .filter(|p| match direction {
            Direction::Buy => p.predicted_price > base * 1.0001,
            Direction::Sell => p.predicted_price < base * 0.9999,
            Direction::Hold => false,
        })
        .count();
    aligned as f64 / signal.predictions.len().max(1) as f64
}

// ══════════════════════════════════════════════════════════════════
//  Tests
// ══════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    fn test_strategy() -> Strategy {
        let toml = r#"
[metadata]
name = "test-strategy"
description = "Unit test strategy"

[[factors]]
name = "alpha"
enabled = true
scope = ["SOL/*"]
role = "primary"
weight = 1.0
ttl_seconds = 120

[[factors]]
name = "beta"
enabled = true
scope = ["SOL/*"]
role = "confirmation"
weight = 0.5
ttl_seconds = 120

[[factors]]
name = "gamma"
enabled = true
scope = []
role = "filter"
weight = 1.0
ttl_seconds = 60

[[factors]]
name = "delta"
enabled = true
scope = []
role = "observer"
weight = 1.0
ttl_seconds = 120

[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.7

[risk]
max_position_sol = 1.0
max_open_positions = 3
stop_loss_pct = -15.0
take_profit_pct = 50.0
"#;
        Strategy::from_toml(toml).unwrap()
    }

    fn make_signal(name: &str, token: &str, dir: Direction, conf: f64) -> AlphaSignal {
        AlphaSignal::new(name, token, dir, conf, 120)
    }

    #[test]
    fn test_parse_strategy_toml() {
        let strategy = test_strategy();
        assert_eq!(strategy.metadata.name, "test-strategy");
        assert_eq!(strategy.factors.len(), 4);
        assert_eq!(strategy.composition.amplification_cap, 1.2);
        assert_eq!(strategy.risk.max_position, 1.0);
    }

    #[test]
    fn test_enabled_factors_ordered() {
        let strategy = test_strategy();
        let ordered = strategy.enabled_factors_ordered();
        assert_eq!(ordered[0].role, FactorRole::Primary);
        assert_eq!(ordered[1].role, FactorRole::Confirmation);
        assert_eq!(ordered[2].role, FactorRole::Filter);
        assert_eq!(ordered[3].role, FactorRole::Observer);
    }

    #[test]
    fn test_strategy_validation_no_primary() {
        let toml = r#"
[metadata]
name = "bad"

[[factors]]
name = "x"
enabled = true
role = "observer"
weight = 1.0

[composition]
require_primary = true
"#;
        assert!(Strategy::from_toml(toml).is_err());
    }

    #[test]
    fn test_compose_primary_only() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        let signals = vec![make_signal("alpha", "SOL/BONK", Direction::Buy, 0.8)];
        let (result, observers) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_some());
        let composed = result.unwrap();
        assert_eq!(composed.direction, Direction::Buy);
        assert!(composed.confidence > 0.0);
        assert!(composed.vetoed_by.is_none());
        assert!(observers.is_empty());
    }

    #[test]
    fn test_compose_no_primary_returns_none() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        let signals = vec![make_signal("beta", "SOL/BONK", Direction::Buy, 0.8)];
        let (result, _) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_none());
    }

    #[test]
    fn test_compose_filter_veto_high_certainty() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        // Filter with low uncertainty (high certainty > 0.8) → full veto
        let mut filter_signal = make_signal("gamma", "SOL/BONK", Direction::Sell, 0.9);
        filter_signal.metadata = serde_json::json!({ "precision_uncertainty": 0.1 });

        let signals = vec![
            make_signal("alpha", "SOL/BONK", Direction::Buy, 0.8),
            filter_signal,
        ];
        let (result, _) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_some());
        let composed = result.unwrap();
        assert_eq!(composed.confidence, 0.0); // vetoed
        assert!(composed.vetoed_by.is_some());
        assert_eq!(composed.vetoed_by.unwrap(), "gamma");
    }

    #[test]
    fn test_compose_filter_soft_dampening() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        // Filter with high uncertainty (low certainty) → soft dampen, not veto
        let mut filter_signal = make_signal("gamma", "SOL/BONK", Direction::Sell, 0.9);
        filter_signal.metadata = serde_json::json!({ "precision_uncertainty": 2.0 });

        let signals = vec![
            make_signal("alpha", "SOL/BONK", Direction::Buy, 0.8),
            filter_signal,
        ];
        let (result, _) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_some());
        let composed = result.unwrap();
        assert!(
            composed.confidence > 0.0,
            "uncertain filter should dampen, not veto"
        );
        assert!(composed.vetoed_by.is_none());
        // Certainty = 1/(1+2) = 0.333, so dampened = base * (1 - 0.333) ≈ 0.667 * base
        assert!(composed.confidence < 0.8, "should be dampened below base");
    }

    #[test]
    fn test_compose_confirmation_boost() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        // Primary only
        let signals_no_confirm = vec![make_signal("alpha", "SOL/BONK", Direction::Buy, 0.7)];
        let (r1, _) = composer.compose("SOL/BONK", &signals_no_confirm);

        // Primary + confirmation
        let signals_with_confirm = vec![
            make_signal("alpha", "SOL/BONK", Direction::Buy, 0.7),
            make_signal("beta", "SOL/BONK", Direction::Buy, 0.9),
        ];
        let (r2, _) = composer.compose("SOL/BONK", &signals_with_confirm);

        let c1 = r1.unwrap().confidence;
        let c2 = r2.unwrap().confidence;
        assert!(c2 >= c1, "confirmation should boost confidence");
    }

    #[test]
    fn test_compose_observers_returned_separately() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        let signals = vec![
            make_signal("alpha", "SOL/BONK", Direction::Buy, 0.8),
            make_signal("delta", "SOL/BONK", Direction::Buy, 0.5),
        ];
        let (result, observers) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_some());
        assert_eq!(observers.len(), 1);
        assert_eq!(observers[0].factor_name, "delta");
    }

    #[test]
    fn test_compose_ignores_wrong_token() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        let signals = vec![make_signal("alpha", "ETH/USDC", Direction::Buy, 0.8)];
        let (result, _) = composer.compose("SOL/BONK", &signals);

        assert!(result.is_none());
    }

    #[test]
    fn test_accuracy_weighted_composition() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        let signals = vec![make_signal("alpha", "SOL/BONK", Direction::Buy, 0.8)];

        // Without accuracy: full weight
        let (r1, _) = composer.compose("SOL/BONK", &signals);

        // With low accuracy: reduced effective weight
        let mut accuracy = std::collections::HashMap::new();
        accuracy.insert("alpha".to_string(), 0.3);
        let (r2, _) = composer.compose_with_accuracy("SOL/BONK", &signals, &accuracy);

        // Both should produce signals, but accuracy-weighted should still work
        assert!(r1.is_some());
        assert!(r2.is_some());
        // Confidence should be identical here since it's the only primary
        // (weight scaling affects relative weighting between multiple primaries)
    }

    #[test]
    fn test_amplification_cap() {
        let strategy = test_strategy();
        let composer = Composer::new(strategy);

        // Many confirmations shouldn't exceed the cap
        let signals = vec![
            make_signal("alpha", "SOL/BONK", Direction::Buy, 0.9),
            make_signal("beta", "SOL/BONK", Direction::Buy, 1.0),
        ];
        let (result, _) = composer.compose("SOL/BONK", &signals);
        let composed = result.unwrap();
        assert!(composed.confidence <= 1.0);
    }
}
