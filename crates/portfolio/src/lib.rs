use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use factor_core::FactorConfig;

// ══════════════════════════════════════════════════════════════════
//  Global Market Stance
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlobalStance {
    Aggressive,
    #[default]
    Normal,
    Defensive,
    Emergency,
}

#[derive(Debug, Clone, Copy)]
pub struct CoreRegimeInput {
    pub is_trending_up: bool,
    pub is_volatile: bool,
    pub is_crisis: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct StanceMultipliers {
    pub position_size: f64,
    pub stop_loss: f64,
    pub take_profit: f64,
    pub max_exposure_pct: f64,
    pub allow_new_entries: bool,
}

impl StanceMultipliers {
    pub fn for_stance(stance: GlobalStance) -> Self {
        match stance {
            GlobalStance::Aggressive => Self {
                position_size: 1.3,
                stop_loss: 1.2,
                take_profit: 1.0,
                max_exposure_pct: 1.0,
                allow_new_entries: true,
            },
            GlobalStance::Normal => Self {
                position_size: 1.0,
                stop_loss: 1.0,
                take_profit: 1.0,
                max_exposure_pct: 0.80,
                allow_new_entries: true,
            },
            GlobalStance::Defensive => Self {
                position_size: 0.5,
                stop_loss: 0.7,
                take_profit: 1.0,
                max_exposure_pct: 0.50,
                allow_new_entries: true,
            },
            GlobalStance::Emergency => Self {
                position_size: 0.0,
                stop_loss: 0.5,
                take_profit: 0.5,
                max_exposure_pct: 0.0,
                allow_new_entries: false,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct StanceConfig {
    pub aggressive_confirm_secs: i64,
    pub defensive_confirm_secs: i64,
    pub emergency_recovery_secs: i64,
    pub defensive_recovery_secs: i64,
    pub drawdown_override_pct: f64,
}

impl Default for StanceConfig {
    fn default() -> Self {
        Self {
            aggressive_confirm_secs: 3600,
            defensive_confirm_secs: 1800,
            emergency_recovery_secs: 7200,
            defensive_recovery_secs: 14400,
            drawdown_override_pct: -0.25,
        }
    }
}

pub struct StanceEngine {
    stance: GlobalStance,
    config: StanceConfig,
    candidate_since: Option<(GlobalStance, i64)>,
    last_updated: i64,
}

impl StanceEngine {
    pub fn new(config: StanceConfig) -> Self {
        Self {
            stance: GlobalStance::Normal,
            config,
            candidate_since: None,
            last_updated: 0,
        }
    }

    pub fn current_stance(&self) -> GlobalStance {
        self.stance
    }

    pub fn multipliers(&self) -> StanceMultipliers {
        StanceMultipliers::for_stance(self.stance)
    }

    pub fn update(
        &mut self,
        core_regimes: &[CoreRegimeInput],
        portfolio_drawdown: f64,
    ) -> GlobalStance {
        let now = chrono::Utc::now().timestamp();
        self.last_updated = now;

        let crisis_count = core_regimes.iter().filter(|r| r.is_crisis).count();
        let volatile_count = core_regimes.iter().filter(|r| r.is_volatile).count();
        let trending_up_count = core_regimes.iter().filter(|r| r.is_trending_up).count();
        let n = core_regimes.len().max(1);

        let mut target = if crisis_count >= 2 || (crisis_count >= 1 && n <= 2) {
            GlobalStance::Emergency
        } else if volatile_count >= 2 || (volatile_count >= 1 && n <= 2) {
            GlobalStance::Defensive
        } else if trending_up_count >= 2 || (trending_up_count >= 1 && n <= 2) {
            GlobalStance::Aggressive
        } else {
            GlobalStance::Normal
        };

        if portfolio_drawdown < self.config.drawdown_override_pct
            && (target == GlobalStance::Normal || target == GlobalStance::Aggressive)
        {
            target = GlobalStance::Defensive;
            debug!(
                "Drawdown override: {:.1}% < {:.1}% -> forcing Defensive",
                portfolio_drawdown * 100.0,
                self.config.drawdown_override_pct * 100.0,
            );
        }

        if target == GlobalStance::Emergency {
            if self.stance != GlobalStance::Emergency {
                warn!("STANCE: -> Emergency (immediate, {} crisis)", crisis_count);
            }
            self.stance = GlobalStance::Emergency;
            self.candidate_since = None;
            return self.stance;
        }

        if target == self.stance {
            self.candidate_since = None;
            return self.stance;
        }

        let required_secs = self.required_confirmation_secs(self.stance, target);

        match self.candidate_since {
            Some((candidate, since)) if candidate == target => {
                let elapsed = now - since;
                if elapsed >= required_secs {
                    let old = self.stance;
                    self.stance = target;
                    self.candidate_since = None;
                    info!(
                        "STANCE: {:?} -> {:?} (confirmed after {}s)",
                        old, target, elapsed
                    );
                } else {
                    debug!(
                        "STANCE: candidate {:?} ({}/{}s)",
                        target, elapsed, required_secs
                    );
                }
            }
            _ => {
                self.candidate_since = Some((target, now));
                debug!(
                    "STANCE: new candidate {:?} (need {}s)",
                    target, required_secs
                );
            }
        }

        self.stance
    }

    fn required_confirmation_secs(&self, from: GlobalStance, to: GlobalStance) -> i64 {
        match (from, to) {
            (GlobalStance::Normal, GlobalStance::Aggressive) => self.config.aggressive_confirm_secs,
            (GlobalStance::Normal, GlobalStance::Defensive) => self.config.defensive_confirm_secs,
            (GlobalStance::Emergency, GlobalStance::Defensive) => {
                self.config.emergency_recovery_secs
            }
            (GlobalStance::Defensive, GlobalStance::Normal) => self.config.defensive_recovery_secs,
            (GlobalStance::Aggressive, GlobalStance::Normal) => self.config.defensive_confirm_secs,
            _ => self.config.defensive_confirm_secs,
        }
    }
}

impl Default for StanceEngine {
    fn default() -> Self {
        Self::new(StanceConfig::default())
    }
}

// ══════════════════════════════════════════════════════════════════
//  Kelly Criterion Position Sizer
// ══════════════════════════════════════════════════════════════════

pub struct KellySizer {
    pub max_fraction: f64,
}

impl KellySizer {
    pub fn new(max_fraction: f64) -> Self {
        Self { max_fraction }
    }

    pub fn size(&self, win_rate: f64, avg_win: f64, avg_loss: f64) -> f64 {
        if avg_loss == 0.0 || win_rate <= 0.0 {
            return 0.0;
        }
        let b = avg_win / avg_loss;
        let kelly = win_rate - (1.0 - win_rate) / b;
        kelly.max(0.0).min(self.max_fraction)
    }
}

// ══════════════════════════════════════════════════════════════════
//  Risk Budget Enforcement
// ══════════════════════════════════════════════════════════════════

pub struct RiskBudgetEnforcer {
    /// Maps factor name -> current allocated fraction of capital
    allocations: dashmap::DashMap<String, f64>,
}

impl RiskBudgetEnforcer {
    pub fn new() -> Self {
        Self {
            allocations: dashmap::DashMap::new(),
        }
    }

    /// Check if a factor can allocate more capital.
    /// Returns Ok(()) if under budget, Err with reason if over.
    pub fn check_budget(
        &self,
        factor_config: &FactorConfig,
        proposed_fraction: f64,
    ) -> Result<(), String> {
        let budget = factor_config.risk_budget_pct.unwrap_or(1.0);
        let current = self
            .allocations
            .get(&factor_config.name)
            .map(|v| *v)
            .unwrap_or(0.0);
        if current + proposed_fraction > budget {
            Err(format!(
                "factor '{}' over budget: {:.1}% + {:.1}% > {:.1}%",
                factor_config.name,
                current * 100.0,
                proposed_fraction * 100.0,
                budget * 100.0,
            ))
        } else {
            Ok(())
        }
    }

    /// Record an allocation for a factor.
    pub fn allocate(&self, factor_name: &str, fraction: f64) {
        let mut entry = self
            .allocations
            .entry(factor_name.to_string())
            .or_insert(0.0);
        *entry += fraction;
    }

    /// Release an allocation (e.g., when a position is closed).
    pub fn release(&self, factor_name: &str, fraction: f64) {
        if let Some(mut entry) = self.allocations.get_mut(factor_name) {
            *entry = (*entry - fraction).max(0.0);
        }
    }

    /// Get current allocation for a factor.
    pub fn current_allocation(&self, factor_name: &str) -> f64 {
        self.allocations.get(factor_name).map(|v| *v).unwrap_or(0.0)
    }

    /// Reset all allocations.
    pub fn reset(&self) {
        self.allocations.clear();
    }
}

impl Default for RiskBudgetEnforcer {
    fn default() -> Self {
        Self::new()
    }
}

// ══════════════════════════════════════════════════════════════════
//  Tests
// ══════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    fn trending_up() -> CoreRegimeInput {
        CoreRegimeInput {
            is_trending_up: true,
            is_volatile: false,
            is_crisis: false,
        }
    }
    #[allow(dead_code)]
    fn volatile() -> CoreRegimeInput {
        CoreRegimeInput {
            is_trending_up: false,
            is_volatile: true,
            is_crisis: false,
        }
    }
    fn crisis() -> CoreRegimeInput {
        CoreRegimeInput {
            is_trending_up: false,
            is_volatile: true,
            is_crisis: true,
        }
    }
    fn neutral() -> CoreRegimeInput {
        CoreRegimeInput {
            is_trending_up: false,
            is_volatile: false,
            is_crisis: false,
        }
    }

    #[test]
    fn test_emergency_is_immediate() {
        let mut engine = StanceEngine::default();
        assert_eq!(engine.current_stance(), GlobalStance::Normal);

        let regimes = vec![crisis(), crisis(), neutral()];
        engine.update(&regimes, 0.0);
        assert_eq!(engine.current_stance(), GlobalStance::Emergency);
    }

    #[test]
    fn test_aggressive_requires_hysteresis() {
        let config = StanceConfig {
            aggressive_confirm_secs: 10,
            ..StanceConfig::default()
        };
        let mut engine = StanceEngine::new(config);

        let regimes = vec![trending_up(), trending_up(), neutral()];
        engine.update(&regimes, 0.0);
        assert_eq!(engine.current_stance(), GlobalStance::Normal);

        engine.candidate_since = Some((
            GlobalStance::Aggressive,
            chrono::Utc::now().timestamp() - 11,
        ));
        engine.update(&regimes, 0.0);
        assert_eq!(engine.current_stance(), GlobalStance::Aggressive);
    }

    #[test]
    fn test_drawdown_override_forces_defensive() {
        let mut engine = StanceEngine::default();

        let regimes = vec![trending_up(), trending_up(), neutral()];
        engine.update(&regimes, -0.30);
        assert_eq!(engine.current_stance(), GlobalStance::Normal);

        engine.candidate_since = Some((
            GlobalStance::Defensive,
            chrono::Utc::now().timestamp() - 1801,
        ));
        engine.update(&regimes, -0.30);
        assert_eq!(engine.current_stance(), GlobalStance::Defensive);
    }

    #[test]
    fn test_multipliers_scale_correctly() {
        let agg = StanceMultipliers::for_stance(GlobalStance::Aggressive);
        assert!(agg.position_size > 1.0);
        assert!(agg.allow_new_entries);

        let emg = StanceMultipliers::for_stance(GlobalStance::Emergency);
        assert_eq!(emg.position_size, 0.0);
        assert!(!emg.allow_new_entries);

        let def = StanceMultipliers::for_stance(GlobalStance::Defensive);
        assert!(def.position_size < 1.0);
        assert!(def.stop_loss < 1.0);
    }

    #[test]
    fn test_candidate_resets_on_stance_match() {
        let mut engine = StanceEngine::default();
        let regimes = vec![trending_up(), trending_up(), neutral()];
        engine.update(&regimes, 0.0);
        assert!(engine.candidate_since.is_some());

        let regimes = vec![neutral(), neutral(), neutral()];
        engine.update(&regimes, 0.0);
        assert!(engine.candidate_since.is_none());
    }

    // ── Kelly sizer tests ─────────────────────────────

    #[test]
    fn test_kelly_positive_edge() {
        let sizer = KellySizer::new(0.25);
        // 60% win rate, avg win = 2.0, avg loss = 1.0
        // b = 2.0, kelly = 0.6 - 0.4/2.0 = 0.6 - 0.2 = 0.4 -> capped at 0.25
        let f = sizer.size(0.6, 2.0, 1.0);
        assert!((f - 0.25).abs() < 1e-6, "expected 0.25 (capped), got {}", f);
    }

    #[test]
    fn test_kelly_small_edge() {
        let sizer = KellySizer::new(0.25);
        // 55% win rate, avg win = 1.0, avg loss = 1.0
        // b = 1.0, kelly = 0.55 - 0.45/1.0 = 0.10
        let f = sizer.size(0.55, 1.0, 1.0);
        assert!((f - 0.10).abs() < 1e-6, "expected 0.10, got {}", f);
    }

    #[test]
    fn test_kelly_no_edge() {
        let sizer = KellySizer::new(0.25);
        // 50% win, equal payoffs -> kelly = 0
        let f = sizer.size(0.50, 1.0, 1.0);
        assert!((f - 0.0).abs() < 1e-6, "expected 0.0, got {}", f);
    }

    #[test]
    fn test_kelly_negative_edge() {
        let sizer = KellySizer::new(0.25);
        // 40% win rate, equal payoffs -> negative kelly -> clamped to 0
        let f = sizer.size(0.40, 1.0, 1.0);
        assert_eq!(f, 0.0);
    }

    #[test]
    fn test_kelly_zero_loss() {
        let sizer = KellySizer::new(0.25);
        let f = sizer.size(0.60, 1.0, 0.0);
        assert_eq!(f, 0.0);
    }

    #[test]
    fn test_kelly_zero_win_rate() {
        let sizer = KellySizer::new(0.25);
        let f = sizer.size(0.0, 1.0, 1.0);
        assert_eq!(f, 0.0);
    }

    // ── Risk budget tests ─────────────────────────────

    #[test]
    fn test_risk_budget_under_limit() {
        let enforcer = RiskBudgetEnforcer::new();
        let config = FactorConfig {
            name: "momentum".into(),
            enabled: true,
            scope: vec![],
            role: factor_core::FactorRole::Primary,
            weight: 1.0,
            ttl_seconds: 120,
            circuit_breaker_consecutive_losses: None,
            risk_budget_pct: Some(0.30),
            params: serde_json::Value::Object(Default::default()),
        };
        assert!(enforcer.check_budget(&config, 0.20).is_ok());
    }

    #[test]
    fn test_risk_budget_over_limit() {
        let enforcer = RiskBudgetEnforcer::new();
        let config = FactorConfig {
            name: "momentum".into(),
            enabled: true,
            scope: vec![],
            role: factor_core::FactorRole::Primary,
            weight: 1.0,
            ttl_seconds: 120,
            circuit_breaker_consecutive_losses: None,
            risk_budget_pct: Some(0.20),
            params: serde_json::Value::Object(Default::default()),
        };
        enforcer.allocate("momentum", 0.15);
        assert!(enforcer.check_budget(&config, 0.10).is_err());
    }

    #[test]
    fn test_risk_budget_release() {
        let enforcer = RiskBudgetEnforcer::new();
        enforcer.allocate("alpha", 0.25);
        assert!((enforcer.current_allocation("alpha") - 0.25).abs() < 1e-6);

        enforcer.release("alpha", 0.10);
        assert!((enforcer.current_allocation("alpha") - 0.15).abs() < 1e-6);
    }

    #[test]
    fn test_risk_budget_no_budget_defaults_unlimited() {
        let enforcer = RiskBudgetEnforcer::new();
        let config = FactorConfig {
            name: "unbounded".into(),
            enabled: true,
            scope: vec![],
            role: factor_core::FactorRole::Primary,
            weight: 1.0,
            ttl_seconds: 120,
            circuit_breaker_consecutive_losses: None,
            risk_budget_pct: None, // no budget = unlimited
            params: serde_json::Value::Object(Default::default()),
        };
        assert!(enforcer.check_budget(&config, 0.99).is_ok());
    }
}
