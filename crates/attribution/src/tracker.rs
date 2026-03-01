use dashmap::DashMap;

use crate::types::{
    FactorScorecard, PredictionAttribution, TradeAttribution, WeightRecommendation,
};

// ══════════════════════════════════════════════════════════════════
//  Attribution — per-factor P&L tracking and scorecards
// ══════════════════════════════════════════════════════════════════

/// Tracks trading performance attributed to individual factors.
pub struct AttributionTracker {
    scorecards: DashMap<String, FactorScorecard>,
}

impl AttributionTracker {
    pub fn new() -> Self {
        Self {
            scorecards: DashMap::new(),
        }
    }

    /// Record that a factor produced a signal (whether or not it was acted on).
    pub fn record_signal(&self, factor_name: &str, confidence: f64) {
        let mut card = self
            .scorecards
            .entry(factor_name.to_string())
            .or_insert_with(|| FactorScorecard::new(factor_name));

        card.total_signals += 1;
        card.confidence_sum += confidence;
        card.avg_confidence = card.confidence_sum / card.total_signals as f64;
        card.last_updated = chrono::Utc::now().timestamp();
    }

    /// Record a trade result attributed to a factor.
    pub fn record_trade(&self, attribution: &TradeAttribution) {
        let mut card = self
            .scorecards
            .entry(attribution.factor_name.clone())
            .or_insert_with(|| FactorScorecard::new(&attribution.factor_name));

        card.signals_acted_on += 1;
        card.total_pnl_sol += attribution.pnl_sol;
        card.last_updated = attribution.timestamp;

        if attribution.pnl_sol > card.best_trade_pnl {
            card.best_trade_pnl = attribution.pnl_sol;
        }
        if attribution.pnl_sol < card.worst_trade_pnl {
            card.worst_trade_pnl = attribution.pnl_sol;
        }

        if attribution.pnl_sol > 0.0 {
            card.winning_trades += 1;
            card.current_consecutive_losses = 0;
            // Track consecutive wins (simplified)
        } else {
            card.losing_trades += 1;
            card.current_consecutive_losses += 1;
            if card.current_consecutive_losses > card.max_consecutive_losses {
                card.max_consecutive_losses = card.current_consecutive_losses;
            }
        }
    }

    /// Record a prediction validation result for a factor.
    pub fn record_prediction_result(&self, result: &PredictionAttribution) {
        let mut card = self
            .scorecards
            .entry(result.factor_name.clone())
            .or_insert_with(|| FactorScorecard::new(&result.factor_name));

        card.predictions_made += 1;
        if result.direction_correct {
            card.predictions_correct_direction += 1;
        }
        if result.within_bounds {
            card.predictions_within_bounds += 1;
        }
        card.cumulative_price_error += result.price_error.abs();
        card.cumulative_squared_error += result.price_error * result.price_error;
        card.last_updated = chrono::Utc::now().timestamp();

        // Accumulate into horizon bucket
        if let Some(ref label) = result.horizon_label {
            card.horizon_buckets
                .entry(label.clone())
                .or_default()
                .record(
                    result.direction_correct,
                    result.within_bounds,
                    result.price_error,
                );
        }

        // Accumulate into density bucket
        if let Some(ref label) = result.event_density {
            card.density_buckets
                .entry(label.clone())
                .or_default()
                .record(
                    result.direction_correct,
                    result.within_bounds,
                    result.price_error,
                );
        }

        // Accumulate into regime bucket
        if let Some(ref regime) = result.regime_label {
            card.regime_buckets
                .entry(regime.clone())
                .or_default()
                .record(
                    result.direction_correct,
                    result.within_bounds,
                    result.price_error,
                );

            // Accumulate into horizon_regime composite bucket (e.g. "30s_trending")
            if let Some(ref horizon) = result.horizon_label {
                let composite_key = format!("{}_{}", horizon, regime);
                card.horizon_regime_buckets
                    .entry(composite_key)
                    .or_default()
                    .record(
                        result.direction_correct,
                        result.within_bounds,
                        result.price_error,
                    );
            }
        }

        // Accumulate into signal tier profitability buckets
        if let Some(ref tier) = result.signal_tier {
            let tier_key = tier.key().to_string();
            card.signal_tier_buckets
                .entry(tier_key.clone())
                .or_default()
                .record_pnl(result.signed_pnl_bps, result.pnl_after_costs_bps);

            // Accumulate into tier_horizon composite bucket (e.g. "NoiseAndDensity_300s")
            if let Some(ref horizon) = result.horizon_label {
                let composite_key = format!("{}_{}", tier_key, horizon);
                card.tier_horizon_buckets
                    .entry(composite_key)
                    .or_default()
                    .record_pnl(result.signed_pnl_bps, result.pnl_after_costs_bps);
            }
        }

        // Track convergence: when rolling MAE first drops below 0.02
        if card.convergence_event_count.is_none() && card.predictions_made >= 5 && card.mae() < 0.02
        {
            card.convergence_event_count = Some(card.predictions_made);
        }
    }

    /// Get scorecard for a specific factor.
    pub fn scorecard(&self, factor_name: &str) -> Option<FactorScorecard> {
        self.scorecards.get(factor_name).map(|e| e.clone())
    }

    /// Get all scorecards.
    pub fn all_scorecards(&self) -> Vec<FactorScorecard> {
        self.scorecards.iter().map(|e| e.value().clone()).collect()
    }

    /// Check if a factor is in decay (performance degrading).
    /// STUB: Returns false. Future: implement rolling window comparison.
    pub fn is_decaying(&self, _factor_name: &str) -> bool {
        false
    }

    /// Suggest weight adjustments based on performance.
    /// STUB: Returns empty recommendations. User decides.
    pub fn weight_recommendations(&self) -> Vec<WeightRecommendation> {
        let mut recs = Vec::new();
        for entry in self.scorecards.iter() {
            let card = entry.value();
            if card.signals_acted_on < 10 {
                continue; // Not enough data
            }
            if card.win_rate() < 0.3 {
                recs.push(WeightRecommendation {
                    factor_name: card.factor_name.clone(),
                    current_action: "consider demoting to observer".into(),
                    reason: format!(
                        "win rate {:.0}% over {} trades",
                        card.win_rate() * 100.0,
                        card.signals_acted_on
                    ),
                });
            }
        }
        recs
    }
}

impl Default for AttributionTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::*;
    use factor_core::Direction;
    use prediction::SignalTier;

    #[test]
    fn test_record_signals_updates_count() {
        let tracker = AttributionTracker::new();
        tracker.record_signal("f1", 0.8);
        tracker.record_signal("f1", 0.6);

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.total_signals, 2);
        assert!((card.avg_confidence - 0.7).abs() < 0.01);
    }

    #[test]
    fn test_record_trades_win_rate() {
        let tracker = AttributionTracker::new();

        for i in 0..10 {
            let pnl = if i < 7 { 0.5 } else { -0.3 };
            tracker.record_trade(&TradeAttribution {
                factor_name: "f1".into(),
                token_mint: "SOL".into(),
                direction: Direction::Buy,
                pnl_sol: pnl,
                confidence_at_signal: 0.8,
                timestamp: 1000 + i,
            });
        }

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.winning_trades, 7);
        assert_eq!(card.losing_trades, 3);
        assert!((card.win_rate() - 0.7).abs() < 0.01);
    }

    #[test]
    fn test_consecutive_losses_tracked() {
        let tracker = AttributionTracker::new();

        // 3 consecutive losses
        for i in 0..3 {
            tracker.record_trade(&TradeAttribution {
                factor_name: "f1".into(),
                token_mint: "SOL".into(),
                direction: Direction::Buy,
                pnl_sol: -0.1,
                confidence_at_signal: 0.8,
                timestamp: 1000 + i,
            });
        }

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.current_consecutive_losses, 3);
        assert_eq!(card.max_consecutive_losses, 3);

        // Win resets current streak
        tracker.record_trade(&TradeAttribution {
            factor_name: "f1".into(),
            token_mint: "SOL".into(),
            direction: Direction::Buy,
            pnl_sol: 0.5,
            confidence_at_signal: 0.8,
            timestamp: 2000,
        });

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.current_consecutive_losses, 0);
        assert_eq!(card.max_consecutive_losses, 3); // max preserved
    }

    #[test]
    fn test_all_scorecards() {
        let tracker = AttributionTracker::new();
        tracker.record_signal("f1", 0.8);
        tracker.record_signal("f2", 0.6);

        let cards = tracker.all_scorecards();
        assert_eq!(cards.len(), 2);
    }

    #[test]
    fn test_empty_scorecard() {
        let tracker = AttributionTracker::new();
        assert!(tracker.scorecard("nonexistent").is_none());
    }

    #[test]
    fn test_prediction_accuracy_metrics() {
        let tracker = AttributionTracker::new();

        // 3 predictions: 2 correct direction, 1 within bounds
        tracker.record_prediction_result(&PredictionAttribution {
            factor_name: "f1".into(),
            direction_correct: true,
            within_bounds: true,
            price_error: 0.5,
            event_density: None,
            horizon_label: None,
            regime_label: None,
            signal_tier: None,
            signed_pnl_bps: 0.0,
            pnl_after_costs_bps: 0.0,
        });
        tracker.record_prediction_result(&PredictionAttribution {
            factor_name: "f1".into(),
            direction_correct: true,
            within_bounds: false,
            price_error: 2.0,
            event_density: None,
            horizon_label: None,
            regime_label: None,
            signal_tier: None,
            signed_pnl_bps: 0.0,
            pnl_after_costs_bps: 0.0,
        });
        tracker.record_prediction_result(&PredictionAttribution {
            factor_name: "f1".into(),
            direction_correct: false,
            within_bounds: false,
            price_error: 5.0,
            event_density: None,
            horizon_label: None,
            regime_label: None,
            signal_tier: None,
            signed_pnl_bps: 0.0,
            pnl_after_costs_bps: 0.0,
        });

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.predictions_made, 3);
        assert_eq!(card.predictions_correct_direction, 2);
        assert_eq!(card.predictions_within_bounds, 1);
        assert!((card.directional_accuracy() - 2.0 / 3.0).abs() < 0.01);
        assert!((card.mae() - 2.5).abs() < 0.01); // (0.5 + 2.0 + 5.0) / 3
        assert!((card.calibration() - 1.0 / 3.0).abs() < 0.01);
        assert!(card.rmse() > 0.0);
    }

    #[test]
    fn test_prediction_accuracy_empty() {
        let card = FactorScorecard::new("test");
        assert_eq!(card.directional_accuracy(), 0.0);
        assert_eq!(card.mae(), 0.0);
        assert_eq!(card.rmse(), 0.0);
        assert_eq!(card.calibration(), 0.0);
    }

    #[test]
    fn test_weight_recommendations() {
        let tracker = AttributionTracker::new();

        // Bad factor: 2 wins, 10 losses
        for i in 0..12 {
            let pnl = if i < 2 { 0.1 } else { -0.1 };
            tracker.record_trade(&TradeAttribution {
                factor_name: "bad".into(),
                token_mint: "SOL".into(),
                direction: Direction::Buy,
                pnl_sol: pnl,
                confidence_at_signal: 0.8,
                timestamp: 1000 + i,
            });
        }

        let recs = tracker.weight_recommendations();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].factor_name, "bad");
    }

    #[test]
    fn test_bucketed_accuracy() {
        let mut bucket = BucketedAccuracy::default();
        bucket.record(true, true, 0.01);
        bucket.record(true, false, 0.03);
        bucket.record(false, false, 0.05);

        assert_eq!(bucket.total, 3);
        assert_eq!(bucket.correct_direction, 2);
        assert_eq!(bucket.within_bounds, 1);
        assert!((bucket.direction_accuracy() - 2.0 / 3.0).abs() < 0.01);
        assert!((bucket.mae() - 0.03).abs() < 0.001);
        assert!((bucket.calibration() - 1.0 / 3.0).abs() < 0.01);
        assert!(bucket.rmse() > 0.0);
    }

    #[test]
    fn test_segmented_attribution_horizon_buckets() {
        let tracker = AttributionTracker::new();
        tracker.record_prediction_result(&PredictionAttribution {
            factor_name: "f1".into(),
            direction_correct: true,
            within_bounds: true,
            price_error: 0.01,
            event_density: Some("medium".into()),
            horizon_label: Some("30s".into()),
            regime_label: None,
            signal_tier: Some(SignalTier::NoiseAndDensity),
            signed_pnl_bps: 50.0,
            pnl_after_costs_bps: 20.0,
        });
        tracker.record_prediction_result(&PredictionAttribution {
            factor_name: "f1".into(),
            direction_correct: false,
            within_bounds: false,
            price_error: 0.05,
            event_density: Some("high".into()),
            horizon_label: Some("300s".into()),
            regime_label: None,
            signal_tier: Some(SignalTier::Baseline),
            signed_pnl_bps: -40.0,
            pnl_after_costs_bps: -70.0,
        });

        let card = tracker.scorecard("f1").unwrap();
        assert_eq!(card.horizon_buckets.len(), 2);
        assert_eq!(card.density_buckets.len(), 2);

        let h30 = &card.horizon_buckets["30s"];
        assert_eq!(h30.total, 1);
        assert_eq!(h30.correct_direction, 1);

        let d_high = &card.density_buckets["high"];
        assert_eq!(d_high.total, 1);
        assert_eq!(d_high.correct_direction, 0);

        // Signal tier buckets
        assert_eq!(card.signal_tier_buckets.len(), 2);
        let nd = &card.signal_tier_buckets["NoiseAndDensity"];
        assert_eq!(nd.total, 1);
        assert_eq!(nd.wins, 1);
        assert!((nd.total_pnl_bps - 50.0).abs() < 1e-6);

        let baseline = &card.signal_tier_buckets["Baseline"];
        assert_eq!(baseline.total, 1);
        assert_eq!(baseline.wins, 0);

        // Tier-horizon composite
        let nd_30s = &card.tier_horizon_buckets["NoiseAndDensity_30s"];
        assert_eq!(nd_30s.total, 1);
        assert!((nd_30s.expected_value_bps() - 20.0).abs() < 1e-6);
    }

    #[test]
    fn test_profitability_bucket() {
        let mut bucket = ProfitabilityBucket::default();
        bucket.record_pnl(50.0, 20.0);
        bucket.record_pnl(-30.0, -60.0);
        bucket.record_pnl(10.0, -20.0);

        assert_eq!(bucket.total, 3);
        assert_eq!(bucket.wins, 1);
        assert!((bucket.total_pnl_bps - 30.0).abs() < 1e-6);
        assert!((bucket.total_pnl_after_costs_bps - (-60.0)).abs() < 1e-6);
        assert!((bucket.expected_value_bps() - (-20.0)).abs() < 1e-6);
        assert!((bucket.win_rate() - 1.0 / 3.0).abs() < 0.01);
        assert!((bucket.max_win_bps - 50.0).abs() < 1e-6);
        assert!((bucket.max_loss_bps - (-30.0)).abs() < 1e-6);
        assert!(bucket.sharpe().is_finite());
        assert!(bucket.profit_factor() > 0.0);
    }

    #[test]
    fn test_convergence_tracking() {
        let tracker = AttributionTracker::new();
        // Feed 5 predictions with small error -> should trigger convergence
        for _ in 0..5 {
            tracker.record_prediction_result(&PredictionAttribution {
                factor_name: "conv".into(),
                direction_correct: true,
                within_bounds: true,
                price_error: 0.01,
                event_density: None,
                horizon_label: None,
                regime_label: None,
                signal_tier: None,
                signed_pnl_bps: 0.0,
                pnl_after_costs_bps: 0.0,
            });
        }
        let card = tracker.scorecard("conv").unwrap();
        assert!(card.convergence_event_count.is_some());
        assert_eq!(card.convergence_event_count.unwrap(), 5);
    }
}
