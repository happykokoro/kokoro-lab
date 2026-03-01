use std::sync::Arc;
use tracing::{debug, info};

use shared_types::types::{PruneReason, TokenDiscoveryEvent, TokenTier};

use crate::profiles::ProfileRegistry;

// ══════════════════════════════════════════════════════════════════
//  Token Universe Engine
//
//  Manages token lifecycle:
//    Discovery -> Probation -> Active <-> Demoted -> Pruned
//  Computes attention scores. Enforces guard rails.
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone)]
struct TokenState {
    score_history: Vec<(i64, f64)>,
    #[allow(dead_code)]
    above_promote_since: Option<i64>,
    below_demote_since: Option<i64>,
    below_prune_since: Option<i64>,
    consecutive_losses: u32,
    cooldown_until: Option<i64>,
    last_prune_reason: Option<PruneReason>,
}

impl TokenState {
    fn new() -> Self {
        Self {
            score_history: Vec::new(),
            above_promote_since: None,
            below_demote_since: None,
            below_prune_since: None,
            consecutive_losses: 0,
            cooldown_until: None,
            last_prune_reason: None,
        }
    }

    fn score_velocity(&self, now: i64) -> f64 {
        if self.score_history.len() < 2 {
            return 0.0;
        }
        let one_hour_ago = now - 3600;
        let recent: Vec<_> = self
            .score_history
            .iter()
            .filter(|(ts, _)| *ts >= one_hour_ago)
            .collect();
        if recent.len() < 2 {
            return 0.0;
        }
        let first = recent.first().unwrap();
        let last = recent.last().unwrap();
        let dt = (last.0 - first.0) as f64;
        if dt <= 0.0 {
            return 0.0;
        }
        (last.1 - first.1) / (dt / 3600.0)
    }
}

#[derive(Debug, Clone)]
pub struct UniverseConfig {
    pub promote_threshold: f64,
    pub promote_min_observations: u64,
    pub demote_threshold: f64,
    pub demote_hours: f64,
    pub prune_threshold: f64,
    pub prune_hours: f64,
    pub pump_dump_velocity: f64,
    pub min_safety_score: f64,
    pub min_liquidity_usd: f64,
    pub max_consecutive_losses: u32,
    pub cooldown_hours_normal: f64,
    pub cooldown_hours_safety: f64,
    pub max_probation_positions: usize,
    pub max_low_tier_exposure_pct: f64,
    pub wash_trading_vol_ratio_threshold: f64,
}

impl Default for UniverseConfig {
    fn default() -> Self {
        Self {
            promote_threshold: 0.4,
            promote_min_observations: 200,
            demote_threshold: 0.3,
            demote_hours: 12.0,
            prune_threshold: 0.2,
            prune_hours: 24.0,
            pump_dump_velocity: 0.2,
            min_safety_score: 0.3,
            min_liquidity_usd: 1000.0,
            max_consecutive_losses: 3,
            cooldown_hours_normal: 48.0,
            cooldown_hours_safety: 168.0,
            max_probation_positions: 3,
            max_low_tier_exposure_pct: 0.30,
            wash_trading_vol_ratio_threshold: 50.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AttentionComponents {
    pub liquidity_score: f64,
    pub smart_money_interest: f64,
    pub signal_profitability: f64,
    pub volatility_opportunity: f64,
    pub risk_penalty: f64,
}

impl AttentionComponents {
    pub fn compute(&self) -> f64 {
        let raw = 0.25 * self.liquidity_score
            + 0.25 * self.smart_money_interest
            + 0.20 * self.signal_profitability
            + 0.15 * self.volatility_opportunity
            - 0.15 * self.risk_penalty;
        raw.clamp(0.0, 1.0)
    }
}

#[derive(Debug, Default)]
pub struct MaintenanceResult {
    pub promoted: Vec<String>,
    pub demoted: Vec<String>,
    pub pruned: Vec<(String, PruneReason)>,
    pub flagged_pump_dump: Vec<String>,
}

pub struct TokenUniverseEngine {
    profiles: Arc<ProfileRegistry>,
    states: dashmap::DashMap<String, TokenState>,
    config: UniverseConfig,
}

impl TokenUniverseEngine {
    pub fn new(profiles: Arc<ProfileRegistry>, config: UniverseConfig) -> Self {
        Self {
            profiles,
            states: dashmap::DashMap::new(),
            config,
        }
    }

    pub fn handle_discovery(&self, event: &TokenDiscoveryEvent) -> bool {
        let mint = &event.token_mint;

        if self.profiles.get(mint).is_some() {
            debug!(
                "Discovery for already-tracked token: {}",
                &mint[..mint.len().min(8)]
            );
            return false;
        }

        if let Some(state) = self.states.get(mint) {
            if let Some(cooldown) = state.cooldown_until {
                if event.timestamp < cooldown {
                    debug!(
                        "Token {} in cooldown until {} (now={})",
                        &mint[..mint.len().min(8)],
                        cooldown,
                        event.timestamp
                    );
                    return false;
                }
            }
        }

        let symbol = event.symbol.as_deref().unwrap_or("");
        let profile = self.profiles.get_or_create(mint, symbol);

        self.states
            .entry(mint.to_string())
            .or_insert_with(TokenState::new);

        info!(
            "Token discovered: {} ({}) via {:?} -> Probation",
            profile.symbol,
            &mint[..mint.len().min(8)],
            event.source,
        );

        true
    }

    pub fn update_attention(&self, mint: &str, components: &AttentionComponents) {
        let score = components.compute();
        self.profiles.update_attention_score(mint, score);

        let now = chrono::Utc::now().timestamp();
        let mut state = self
            .states
            .entry(mint.to_string())
            .or_insert_with(TokenState::new);

        state.score_history.push((now, score));
        if state.score_history.len() > 100 {
            state.score_history.remove(0);
        }
    }

    pub fn record_signal_outcome(&self, mint: &str, profitable: bool) {
        if let Some(mut state) = self.states.get_mut(mint) {
            if profitable {
                state.consecutive_losses = 0;
            } else {
                state.consecutive_losses += 1;
            }
        }
    }

    pub fn is_pump_dump_suspect(&self, mint: &str) -> bool {
        if let Some(state) = self.states.get(mint) {
            let now = chrono::Utc::now().timestamp();
            let velocity = state.score_velocity(now);
            if velocity > self.config.pump_dump_velocity {
                return true;
            }

            let two_hours_ago = now - 7200;
            let old_scores: Vec<f64> = state
                .score_history
                .iter()
                .filter(|(ts, _)| *ts >= two_hours_ago && *ts < now - 3600)
                .map(|(_, s)| *s)
                .collect();
            let recent_scores: Vec<f64> = state
                .score_history
                .iter()
                .filter(|(ts, _)| *ts >= now - 3600)
                .map(|(_, s)| *s)
                .collect();

            if !old_scores.is_empty() && !recent_scores.is_empty() {
                let old_avg: f64 = old_scores.iter().sum::<f64>() / old_scores.len() as f64;
                let new_avg: f64 =
                    recent_scores.iter().sum::<f64>() / recent_scores.len() as f64;
                if old_avg < 0.3 && new_avg > 0.7 {
                    return true;
                }
            }
        }
        false
    }

    pub fn check_diversification(
        &self,
        mint: &str,
        current_probation_positions: usize,
        current_low_tier_exposure_pct: f64,
    ) -> Result<(), String> {
        if let Some(profile) = self.profiles.get(mint) {
            if profile.tier == TokenTier::Probation
                && current_probation_positions >= self.config.max_probation_positions
            {
                return Err(format!(
                    "Max {} Probation positions already open",
                    self.config.max_probation_positions
                ));
            }

            if profile.tier != TokenTier::Core
                && current_low_tier_exposure_pct >= self.config.max_low_tier_exposure_pct
            {
                return Err(format!(
                    "Low-tier exposure at {:.0}% (max {:.0}%)",
                    current_low_tier_exposure_pct * 100.0,
                    self.config.max_low_tier_exposure_pct * 100.0,
                ));
            }
        }
        Ok(())
    }

    pub fn run_maintenance(&self) -> MaintenanceResult {
        let now = chrono::Utc::now().timestamp();
        let mut result = MaintenanceResult::default();

        let all_profiles = self.profiles.list_all();

        for profile in &all_profiles {
            if profile.tier == TokenTier::Core {
                continue;
            }

            let mint = &profile.token_mint;
            let score = profile.attention_score;
            let obs = profile.observation_count;

            let mut state = self
                .states
                .entry(mint.clone())
                .or_insert_with(TokenState::new);

            let velocity = state.score_velocity(now);
            if velocity > self.config.pump_dump_velocity {
                result.flagged_pump_dump.push(mint.clone());
            }

            if profile.tier == TokenTier::Probation
                && score > self.config.promote_threshold
                && obs >= self.config.promote_min_observations
                && velocity <= self.config.pump_dump_velocity
            {
                drop(state);
                if self.profiles.promote_to_active(mint) {
                    result.promoted.push(mint.clone());
                }
                continue;
            }

            if profile.tier == TokenTier::Active && score < self.config.demote_threshold {
                match state.below_demote_since {
                    Some(since) => {
                        let hours = (now - since) as f64 / 3600.0;
                        if hours >= self.config.demote_hours {
                            drop(state);
                            if self.profiles.demote_to_probation(mint) {
                                result.demoted.push(mint.clone());
                            }
                            continue;
                        }
                    }
                    None => {
                        state.below_demote_since = Some(now);
                    }
                }
            } else if profile.tier == TokenTier::Active {
                state.below_demote_since = None;
            }

            if state.consecutive_losses >= self.config.max_consecutive_losses {
                let reason = PruneReason::ConsecutiveLosses;
                state.last_prune_reason = Some(reason.clone());
                state.cooldown_until =
                    Some(now + (self.config.cooldown_hours_normal * 3600.0) as i64);
                drop(state);
                if self.profiles.prune(mint) {
                    result.pruned.push((mint.clone(), reason));
                }
                continue;
            }

            if score < self.config.prune_threshold {
                match state.below_prune_since {
                    Some(since) => {
                        let hours = (now - since) as f64 / 3600.0;
                        if hours >= self.config.prune_hours {
                            let reason = PruneReason::LowAttention;
                            state.last_prune_reason = Some(reason.clone());
                            state.cooldown_until =
                                Some(now + (self.config.cooldown_hours_normal * 3600.0) as i64);
                            drop(state);
                            if self.profiles.prune(mint) {
                                result.pruned.push((mint.clone(), reason));
                            }
                            continue;
                        }
                    }
                    None => {
                        state.below_prune_since = Some(now);
                    }
                }
            } else {
                state.below_prune_since = None;
            }
        }

        if !result.promoted.is_empty()
            || !result.demoted.is_empty()
            || !result.pruned.is_empty()
        {
            info!(
                "Universe maintenance: +{} promoted, -{} demoted, x{} pruned, !{} flagged",
                result.promoted.len(),
                result.demoted.len(),
                result.pruned.len(),
                result.flagged_pump_dump.len(),
            );
        }

        result
    }

    pub fn force_prune(&self, mint: &str, reason: PruneReason) -> bool {
        let now = chrono::Utc::now().timestamp();
        let cooldown_hours = match reason {
            PruneReason::LowSafety | PruneReason::WashTradingSuspected => {
                self.config.cooldown_hours_safety
            }
            _ => self.config.cooldown_hours_normal,
        };

        let mut state = self
            .states
            .entry(mint.to_string())
            .or_insert_with(TokenState::new);
        state.last_prune_reason = Some(reason.clone());
        state.cooldown_until = Some(now + (cooldown_hours * 3600.0) as i64);
        drop(state);

        if self.profiles.prune(mint) {
            info!(
                "Force-pruned {} ({:?})",
                &mint[..mint.len().min(8)],
                reason
            );
            true
        } else {
            false
        }
    }

    pub fn stats(&self) -> UniverseStats {
        let all = self.profiles.list_all();
        let core = all.iter().filter(|p| p.tier == TokenTier::Core).count();
        let active = all.iter().filter(|p| p.tier == TokenTier::Active).count();
        let probation = all
            .iter()
            .filter(|p| p.tier == TokenTier::Probation)
            .count();
        let cooldown = self
            .states
            .iter()
            .filter(|s| s.cooldown_until.is_some())
            .count();

        UniverseStats {
            total_tokens: all.len(),
            core,
            active,
            probation,
            in_cooldown: cooldown,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UniverseStats {
    pub total_tokens: usize,
    pub core: usize,
    pub active: usize,
    pub probation: usize,
    pub in_cooldown: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::types::DiscoverySource;

    fn make_discovery(mint: &str, source: DiscoverySource) -> TokenDiscoveryEvent {
        TokenDiscoveryEvent {
            token_mint: mint.to_string(),
            symbol: Some("TEST".into()),
            source,
            discovered_by_wallet: Some("wallet123".into()),
            liquidity_usd: Some(10_000.0),
            timestamp: chrono::Utc::now().timestamp(),
        }
    }

    #[test]
    fn test_discovery_creates_probation_profile() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("NewToken111", DiscoverySource::SmartMoneySwap);
        assert!(engine.handle_discovery(&event));

        let profile = profiles.get("NewToken111").unwrap();
        assert_eq!(profile.tier, TokenTier::Probation);
    }

    #[test]
    fn test_discovery_ignores_existing_token() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery(
            shared_types::types::SOL_MINT,
            DiscoverySource::SmartMoneySwap,
        );
        assert!(!engine.handle_discovery(&event));
    }

    #[test]
    fn test_discovery_respects_cooldown() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("CooldownToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);
        engine.force_prune("CooldownToken1", PruneReason::LowAttention);

        let event2 = make_discovery("CooldownToken1", DiscoverySource::SmartMoneySwap);
        assert!(!engine.handle_discovery(&event2));
    }

    #[test]
    fn test_attention_score_updates() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("ScoreToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        let components = AttentionComponents {
            liquidity_score: 0.8,
            smart_money_interest: 0.6,
            signal_profitability: 0.5,
            volatility_opportunity: 0.4,
            risk_penalty: 0.1,
        };
        engine.update_attention("ScoreToken1", &components);

        let profile = profiles.get("ScoreToken1").unwrap();
        assert!(profile.attention_score > 0.0);
    }

    #[test]
    fn test_attention_score_formula() {
        let c = AttentionComponents {
            liquidity_score: 1.0,
            smart_money_interest: 1.0,
            signal_profitability: 1.0,
            volatility_opportunity: 1.0,
            risk_penalty: 0.0,
        };
        assert!((c.compute() - 0.85).abs() < 0.001);

        let c2 = AttentionComponents {
            liquidity_score: 0.0,
            smart_money_interest: 0.0,
            signal_profitability: 0.0,
            volatility_opportunity: 0.0,
            risk_penalty: 1.0,
        };
        assert_eq!(c2.compute(), 0.0);
    }

    #[test]
    fn test_promotion_requires_observations() {
        let profiles = Arc::new(ProfileRegistry::new());
        let config = UniverseConfig {
            promote_min_observations: 10,
            promote_threshold: 0.4,
            ..UniverseConfig::default()
        };
        let engine = TokenUniverseEngine::new(profiles.clone(), config);

        let event = make_discovery("PromoToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        let components = AttentionComponents {
            liquidity_score: 0.9,
            smart_money_interest: 0.9,
            signal_profitability: 0.9,
            volatility_opportunity: 0.9,
            risk_penalty: 0.0,
        };
        engine.update_attention("PromoToken1", &components);

        let result = engine.run_maintenance();
        assert!(result.promoted.is_empty());

        for _ in 0..15 {
            profiles.record_observation("PromoToken1", 1.0, 0.05, 0.002);
        }

        let result = engine.run_maintenance();
        assert!(result.promoted.contains(&"PromoToken1".to_string()));
    }

    #[test]
    fn test_consecutive_losses_prune() {
        let profiles = Arc::new(ProfileRegistry::new());
        let config = UniverseConfig {
            max_consecutive_losses: 3,
            ..UniverseConfig::default()
        };
        let engine = TokenUniverseEngine::new(profiles.clone(), config);

        let event = make_discovery("LossToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        engine.record_signal_outcome("LossToken1", false);
        engine.record_signal_outcome("LossToken1", false);
        engine.record_signal_outcome("LossToken1", false);

        let result = engine.run_maintenance();
        assert!(result
            .pruned
            .iter()
            .any(|(m, r)| m == "LossToken1" && *r == PruneReason::ConsecutiveLosses));
    }

    #[test]
    fn test_force_prune_safety() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("UnsafeToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);
        assert!(profiles.get("UnsafeToken1").is_some());

        assert!(engine.force_prune("UnsafeToken1", PruneReason::LowSafety));
        assert!(profiles.get("UnsafeToken1").is_none());

        let state = engine.states.get("UnsafeToken1").unwrap();
        assert!(state.cooldown_until.is_some());
    }

    #[test]
    fn test_diversification_check() {
        let profiles = Arc::new(ProfileRegistry::new());
        let config = UniverseConfig {
            max_probation_positions: 2,
            max_low_tier_exposure_pct: 0.30,
            ..UniverseConfig::default()
        };
        let engine = TokenUniverseEngine::new(profiles.clone(), config);

        let event = make_discovery("DivToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        assert!(engine.check_diversification("DivToken1", 1, 0.20).is_ok());
        assert!(engine.check_diversification("DivToken1", 2, 0.20).is_err());
        assert!(engine.check_diversification("DivToken1", 0, 0.31).is_err());
    }

    #[test]
    fn test_universe_stats() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("StatsToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        let stats = engine.stats();
        assert_eq!(stats.core, 5);
        assert_eq!(stats.probation, 1);
        assert_eq!(stats.total_tokens, 6);
    }

    #[test]
    fn test_pump_dump_detection() {
        let profiles = Arc::new(ProfileRegistry::new());
        let config = UniverseConfig {
            pump_dump_velocity: 0.2,
            ..UniverseConfig::default()
        };
        let engine = TokenUniverseEngine::new(profiles.clone(), config);

        let event = make_discovery("PumpToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        let now = chrono::Utc::now().timestamp();
        {
            let mut state = engine.states.get_mut("PumpToken1").unwrap();
            state.score_history.push((now - 7000, 0.1));
            state.score_history.push((now - 6000, 0.15));
            state.score_history.push((now - 2000, 0.75));
            state.score_history.push((now - 1000, 0.8));
        }

        assert!(engine.is_pump_dump_suspect("PumpToken1"));
    }

    #[test]
    fn test_win_resets_consecutive_losses() {
        let profiles = Arc::new(ProfileRegistry::new());
        let engine = TokenUniverseEngine::new(profiles.clone(), UniverseConfig::default());

        let event = make_discovery("WinToken1", DiscoverySource::ManualApi);
        engine.handle_discovery(&event);

        engine.record_signal_outcome("WinToken1", false);
        engine.record_signal_outcome("WinToken1", false);
        engine.record_signal_outcome("WinToken1", true);

        let state = engine.states.get("WinToken1").unwrap();
        assert_eq!(state.consecutive_losses, 0);
    }
}
