use chrono::NaiveDate;
use tracing::{info, warn};

use crate::types::{ExerciseDecision, ExpiringPosition};

/// Handles exercise and assignment logic for expiring options positions.
pub struct ExerciseManager {
    /// Auto-exercise ITM options whose intrinsic value exceeds this threshold (per share).
    pub auto_exercise_threshold: f64,
}

impl ExerciseManager {
    pub fn new(auto_exercise_threshold: f64) -> Self {
        Self {
            auto_exercise_threshold,
        }
    }

    /// Evaluate whether to exercise/assign a position expiring today.
    pub fn evaluate(&self, pos: &ExpiringPosition, today: NaiveDate) -> ExerciseDecision {
        if pos.expiry != today {
            return ExerciseDecision::NoAction;
        }

        let intrinsic = pos.intrinsic_value();
        let is_itm = pos.is_itm();

        if pos.quantity > 0 {
            // Long position
            if is_itm && intrinsic >= self.auto_exercise_threshold {
                info!(
                    underlying = %pos.underlying,
                    strike = %pos.strike,
                    intrinsic = %intrinsic,
                    "Auto-exercising ITM long option"
                );
                ExerciseDecision::AutoExercise {
                    intrinsic_value: intrinsic,
                }
            } else if !is_itm {
                info!(
                    underlying = %pos.underlying,
                    strike = %pos.strike,
                    "Letting OTM long option expire worthless"
                );
                ExerciseDecision::Expire
            } else {
                // ITM but below threshold — still let the broker auto-exercise
                ExerciseDecision::AutoExercise {
                    intrinsic_value: intrinsic,
                }
            }
        } else {
            // Short position — assignment risk
            if is_itm {
                warn!(
                    underlying = %pos.underlying,
                    strike = %pos.strike,
                    intrinsic = %intrinsic,
                    quantity = %pos.quantity,
                    "Short ITM option facing assignment"
                );
                ExerciseDecision::Assignment {
                    intrinsic_value: intrinsic,
                }
            } else {
                ExerciseDecision::Expire
            }
        }
    }

    /// Filter a list of positions to only those expiring today.
    pub fn expiring_today<'a>(
        &self,
        positions: &'a [ExpiringPosition],
        today: NaiveDate,
    ) -> Vec<&'a ExpiringPosition> {
        positions.iter().filter(|p| p.expiry == today).collect()
    }

    /// Process all positions: returns (position, decision) pairs.
    pub fn process_all(
        &self,
        positions: &[ExpiringPosition],
        today: NaiveDate,
    ) -> Vec<(ExpiringPosition, ExerciseDecision)> {
        positions
            .iter()
            .map(|p| {
                let decision = self.evaluate(p, today);
                (p.clone(), decision)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quant_core::options::OptionType;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()
    }

    fn make_long_call_itm() -> ExpiringPosition {
        ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Call,
            strike: 150.0,
            expiry: today(),
            quantity: 1,
            current_underlying_price: 165.0,
        }
    }

    fn make_long_call_otm() -> ExpiringPosition {
        ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Call,
            strike: 180.0,
            expiry: today(),
            quantity: 1,
            current_underlying_price: 165.0,
        }
    }

    fn make_short_put_itm() -> ExpiringPosition {
        ExpiringPosition {
            underlying: "AAPL".to_string(),
            option_type: OptionType::Put,
            strike: 170.0,
            expiry: today(),
            quantity: -1,
            current_underlying_price: 155.0,
        }
    }

    #[test]
    fn test_auto_exercise_itm_long() {
        let mgr = ExerciseManager::new(0.01);
        let pos = make_long_call_itm();
        let decision = mgr.evaluate(&pos, today());
        assert!(matches!(decision, ExerciseDecision::AutoExercise { .. }));
    }

    #[test]
    fn test_expire_otm_long() {
        let mgr = ExerciseManager::new(0.01);
        let pos = make_long_call_otm();
        let decision = mgr.evaluate(&pos, today());
        assert!(matches!(decision, ExerciseDecision::Expire));
    }

    #[test]
    fn test_assignment_short_itm() {
        let mgr = ExerciseManager::new(0.01);
        let pos = make_short_put_itm();
        let decision = mgr.evaluate(&pos, today());
        assert!(matches!(decision, ExerciseDecision::Assignment { .. }));
    }

    #[test]
    fn test_no_action_future_expiry() {
        let mgr = ExerciseManager::new(0.01);
        let mut pos = make_long_call_itm();
        pos.expiry = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let decision = mgr.evaluate(&pos, today());
        assert!(matches!(decision, ExerciseDecision::NoAction));
    }

    #[test]
    fn test_process_all() {
        let mgr = ExerciseManager::new(0.01);
        let positions = vec![make_long_call_itm(), make_long_call_otm()];
        let results = mgr.process_all(&positions, today());
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_expiring_today_filter() {
        let mgr = ExerciseManager::new(0.01);
        let mut future_pos = make_long_call_itm();
        future_pos.expiry = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let positions = vec![make_long_call_itm(), future_pos];
        let expiring = mgr.expiring_today(&positions, today());
        assert_eq!(expiring.len(), 1);
    }
}
