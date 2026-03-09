use super::config::JitoConfig;
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::debug;

pub struct JitoTipCalculator {
    min_tip_lamports: u64,
    max_tip_lamports: u64,
    tip_profit_pct: f64,
    ema_alpha: f64,
    /// EMA of successful tip amounts (in lamports), stored as atomic for thread safety
    ema_tip: AtomicU64,
}

impl JitoTipCalculator {
    pub fn new(config: &JitoConfig) -> Self {
        Self {
            min_tip_lamports: config.min_tip_lamports,
            max_tip_lamports: config.max_tip_lamports,
            tip_profit_pct: config.tip_profit_pct,
            ema_alpha: config.tip_ema_alpha,
            ema_tip: AtomicU64::new(config.min_tip_lamports),
        }
    }

    /// Suggest a tip amount for a given net profit (in SOL).
    /// Returns tip in lamports.
    pub fn suggest_tip(&self, net_profit_sol: f64) -> u64 {
        let profit_lamports = (net_profit_sol * 1_000_000_000.0) as u64;
        let tip_from_profit = (profit_lamports as f64 * self.tip_profit_pct) as u64;
        let ema = self.ema_tip.load(Ordering::Relaxed);

        // Use the higher of profit-based tip and EMA, but respect bounds
        let suggested = tip_from_profit.max(ema);
        let clamped = suggested
            .max(self.min_tip_lamports)
            .min(self.max_tip_lamports);

        debug!(
            "Jito tip suggestion: profit={:.6}SOL tip={}lamports ema={}",
            net_profit_sol, clamped, ema
        );

        clamped
    }

    /// Learn from an execution result. Call this when we get results back
    /// from stream:cluster-results.
    pub fn learn_from_result(&self, tip_used_lamports: u64, success: bool) {
        if !success {
            return;
        }

        let current_ema = self.ema_tip.load(Ordering::Relaxed) as f64;
        let new_ema =
            self.ema_alpha * tip_used_lamports as f64 + (1.0 - self.ema_alpha) * current_ema;
        let clamped = (new_ema as u64)
            .max(self.min_tip_lamports)
            .min(self.max_tip_lamports);
        self.ema_tip.store(clamped, Ordering::Relaxed);

        debug!(
            "Jito EMA updated: tip_used={} new_ema={}",
            tip_used_lamports, clamped
        );
    }

    pub fn current_ema(&self) -> u64 {
        self.ema_tip.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> JitoConfig {
        JitoConfig {
            min_tip_lamports: 10_000,
            max_tip_lamports: 10_000_000,
            tip_profit_pct: 0.50,
            tip_ema_alpha: 0.1,
        }
    }

    #[test]
    fn test_suggest_tip_bounds() {
        let calc = JitoTipCalculator::new(&test_config());
        // Normal: 0.01 SOL profit = 10_000_000 lamports, 50% = 5_000_000
        assert_eq!(calc.suggest_tip(0.01), 5_000_000);
        // Very small profit floors to min_tip_lamports
        assert_eq!(calc.suggest_tip(0.000001), 10_000);
        // Large profit caps to max_tip_lamports
        assert_eq!(calc.suggest_tip(1.0), 10_000_000);
    }

    #[test]
    fn suggest_tip_uses_ema_when_higher() {
        let config = JitoConfig {
            min_tip_lamports: 10_000,
            max_tip_lamports: 10_000_000,
            tip_profit_pct: 0.50,
            tip_ema_alpha: 0.1,
        };
        let calc = JitoTipCalculator::new(&config);
        // Set EMA high by learning from a large successful tip
        calc.ema_tip.store(1_000_000, Ordering::Relaxed);
        // Small profit: tip_from_profit = 50_000 < EMA of 1_000_000
        let tip = calc.suggest_tip(0.0001);
        assert_eq!(tip, 1_000_000);
    }

    #[test]
    fn test_ema_learning() {
        let calc = JitoTipCalculator::new(&test_config());
        assert_eq!(calc.current_ema(), 10_000); // starts at min

        // Success updates EMA: 0.1 * 100_000 + 0.9 * 10_000 = 19_000
        calc.learn_from_result(100_000, true);
        assert_eq!(calc.current_ema(), 19_000);

        // Failures do not change EMA
        let before = calc.current_ema();
        calc.learn_from_result(5_000_000, false);
        assert_eq!(calc.current_ema(), before);

        // EMA clamps to bounds
        let config = JitoConfig {
            min_tip_lamports: 10_000,
            max_tip_lamports: 100_000,
            tip_profit_pct: 0.50,
            tip_ema_alpha: 0.9,
        };
        let calc2 = JitoTipCalculator::new(&config);
        calc2.learn_from_result(50_000_000, true);
        assert_eq!(calc2.current_ema(), 100_000); // clamped to max
    }
}
