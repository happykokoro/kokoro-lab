use dashmap::DashMap;
use tracing::{debug, info};

use shared_types::types::{TierBounds, TokenProfile, TokenTier, SOL_MINT};

const BTC_MINT: &str = "3NZ9JMVBmGAqocybic2c7LQCJScmgsAZ6vQqTDzcqmJh";
const ETH_MINT: &str = "7vfCXTUXx5WJV5JADk17DUJ4ksgau7utNKj4b963voxs";
const JUP_MINT: &str = "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN";
const RAY_MINT: &str = "4k3Dyjzvzp8eMZWUXbBCjEvwSkkk59S5iCNLY3QrkX6R";

const MAX_PROFILES: usize = 10_000;

pub struct ProfileRegistry {
    profiles: DashMap<String, TokenProfile>,
}

impl Default for ProfileRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfileRegistry {
    pub fn new() -> Self {
        let registry = Self {
            profiles: DashMap::new(),
        };
        registry.init_core_tokens();
        registry
    }

    fn init_core_tokens(&self) {
        let core_tokens = [
            (SOL_MINT, "SOL", 0.04, 500_000_000.0, 1_000_000.0),
            (BTC_MINT, "BTC", 0.02, 10_000_000_000.0, 5_000_000.0),
            (ETH_MINT, "WETH", 0.03, 5_000_000_000.0, 2_000_000.0),
            (JUP_MINT, "JUP", 0.06, 100_000_000.0, 500_000.0),
            (RAY_MINT, "RAY", 0.07, 50_000_000.0, 200_000.0),
        ];

        for (mint, symbol, baseline_vol, baseline_volume, min_liq) in core_tokens {
            let mut profile = TokenProfile::new(mint, symbol, TokenTier::Core);
            profile.baseline_volatility = baseline_vol;
            profile.baseline_volume_usd = baseline_volume;
            profile.min_liquidity_usd = min_liq;
            profile.neutral_velocity_threshold = baseline_vol * 0.01;
            profile.strong_velocity_threshold = baseline_vol * 0.1;
            self.profiles.insert(mint.to_string(), profile);
        }

        info!("Initialized {} Core token profiles", core_tokens.len());
    }

    pub fn get(&self, mint: &str) -> Option<TokenProfile> {
        self.profiles.get(mint).map(|r| r.clone())
    }

    pub fn get_or_create(&self, mint: &str, symbol: &str) -> TokenProfile {
        if let Some(entry) = self.profiles.get(mint) {
            return entry.clone();
        }

        if self.profiles.len() >= MAX_PROFILES {
            debug!(
                "ProfileRegistry at capacity ({}), returning ephemeral Probation",
                MAX_PROFILES
            );
            return TokenProfile::new(mint, symbol, TokenTier::Probation);
        }

        let display_symbol = if symbol.is_empty() {
            format!("UNK_{}", &mint[..mint.len().min(6)])
        } else {
            symbol.to_string()
        };

        self.profiles
            .entry(mint.to_string())
            .or_insert_with(|| {
                info!(
                    "New token profile: {} ({}) -> Probation",
                    display_symbol,
                    &mint[..mint.len().min(8)]
                );
                TokenProfile::new(mint, &display_symbol, TokenTier::Probation)
            })
            .value()
            .clone()
    }

    pub fn update(&self, profile: TokenProfile) {
        self.profiles.insert(profile.token_mint.clone(), profile);
    }

    pub fn record_observation(&self, mint: &str, _price: f64, volatility: f64, spread: f64) {
        if let Some(mut entry) = self.profiles.get_mut(mint) {
            let profile: &mut TokenProfile = entry.value_mut();
            profile.observation_count += 1;
            profile.last_updated = chrono::Utc::now().timestamp();

            if profile.observation_count > 1 {
                profile.baseline_volatility =
                    0.9 * profile.baseline_volatility + 0.1 * volatility;
            } else {
                profile.baseline_volatility = volatility;
            }

            if profile.observation_count >= profile.bounds.min_observations_to_calibrate {
                self.auto_calibrate(profile, spread);
            }
        }
    }

    fn auto_calibrate(&self, profile: &mut TokenProfile, spread: f64) {
        let bv = profile.baseline_volatility;

        profile.q_price = 0.001 * (1.0 + bv / 0.03);
        profile.q_velocity = profile.q_price * 0.1;

        profile.r_measurement = 0.01 * (1.0 + spread / 0.005);

        let raw_sl: f64 = -2.0 * bv;
        profile.stop_loss_pct = raw_sl.clamp(
            profile.bounds.stop_loss_range.0,
            profile.bounds.stop_loss_range.1,
        );

        let raw_tp: f64 = 4.0 * bv;
        profile.take_profit_pct = raw_tp.clamp(
            profile.bounds.take_profit_range.0,
            profile.bounds.take_profit_range.1,
        );

        profile.neutral_velocity_threshold = bv * 0.5;
        profile.strong_velocity_threshold = bv * 2.0;

        debug!(
            "Auto-calibrated {}: q_price={:.5} r={:.5} SL={:.1}% TP={:.1}% (vol={:.4})",
            profile.symbol,
            profile.q_price,
            profile.r_measurement,
            profile.stop_loss_pct * 100.0,
            profile.take_profit_pct * 100.0,
            bv,
        );
    }

    pub fn list_all(&self) -> Vec<TokenProfile> {
        self.profiles.iter().map(|r| r.clone()).collect()
    }

    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    pub fn promote_to_active(&self, mint: &str) -> bool {
        if let Some(mut entry) = self.profiles.get_mut(mint) {
            let profile: &mut TokenProfile = entry.value_mut();
            if profile.tier == TokenTier::Probation {
                profile.tier = TokenTier::Active;
                profile.bounds = TierBounds::for_tier(TokenTier::Active);
                profile.max_position = profile
                    .max_position
                    .max(profile.bounds.max_position_range.0);
                info!(
                    "Promoted {} ({}) -> Active",
                    profile.symbol,
                    &mint[..mint.len().min(8)]
                );
                return true;
            }
        }
        false
    }

    pub fn demote_to_probation(&self, mint: &str) -> bool {
        if let Some(mut entry) = self.profiles.get_mut(mint) {
            let profile: &mut TokenProfile = entry.value_mut();
            if profile.tier == TokenTier::Active {
                profile.tier = TokenTier::Probation;
                profile.bounds = TierBounds::for_tier(TokenTier::Probation);
                profile.max_position = profile
                    .max_position
                    .min(profile.bounds.max_position_range.1);
                info!(
                    "Demoted {} ({}) -> Probation",
                    profile.symbol,
                    &mint[..mint.len().min(8)]
                );
                return true;
            }
        }
        false
    }

    pub fn prune(&self, mint: &str) -> bool {
        if let Some(entry) = self.profiles.get(mint) {
            if entry.tier == TokenTier::Core {
                debug!("Cannot prune Core token: {}", &mint[..mint.len().min(8)]);
                return false;
            }
        }
        self.profiles.remove(mint).is_some()
    }

    pub fn update_attention_score(&self, mint: &str, score: f64) {
        if let Some(mut entry) = self.profiles.get_mut(mint) {
            entry.value_mut().attention_score = score.clamp(0.0, 1.0);
        }
    }

    pub fn list_by_tier(&self, tier: TokenTier) -> Vec<TokenProfile> {
        self.profiles
            .iter()
            .filter(|r| r.tier == tier)
            .map(|r| r.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_init_core_tokens() {
        let registry = ProfileRegistry::new();
        assert!(registry.len() >= 5);

        let sol = registry.get(SOL_MINT).unwrap();
        assert_eq!(sol.tier, TokenTier::Core);
        assert_eq!(sol.symbol, "SOL");
        assert_eq!(sol.max_position, 5.0);
    }

    #[test]
    fn test_get_or_create_new_token() {
        let registry = ProfileRegistry::new();
        let profile = registry.get_or_create("NewMint123", "NEW");
        assert_eq!(profile.tier, TokenTier::Probation);
        assert_eq!(profile.max_position, 0.2);
        assert!(registry.get("NewMint123").is_some());
    }

    #[test]
    fn test_get_or_create_existing_token() {
        let registry = ProfileRegistry::new();
        let profile = registry.get_or_create(SOL_MINT, "SOL");
        assert_eq!(profile.tier, TokenTier::Core);
    }

    #[test]
    fn test_record_observation_increments_count() {
        let registry = ProfileRegistry::new();
        let initial = registry.get(SOL_MINT).unwrap().observation_count;
        registry.record_observation(SOL_MINT, 150.0, 0.04, 0.001);
        let updated = registry.get(SOL_MINT).unwrap().observation_count;
        assert_eq!(updated, initial + 1);
    }

    #[test]
    fn test_auto_calibration_after_enough_observations() {
        let registry = ProfileRegistry::new();
        for _ in 0..501 {
            registry.record_observation(SOL_MINT, 150.0, 0.05, 0.002);
        }
        let profile = registry.get(SOL_MINT).unwrap();
        assert!(
            profile.q_price > 0.001,
            "q_price should increase with higher volatility"
        );
        assert!(profile.stop_loss_pct >= -0.15 && profile.stop_loss_pct <= -0.05);
    }

    #[test]
    fn test_volatility_ema_update() {
        let registry = ProfileRegistry::new();
        let initial_vol = registry.get(SOL_MINT).unwrap().baseline_volatility;

        for _ in 0..10 {
            registry.record_observation(SOL_MINT, 150.0, 0.10, 0.001);
        }

        let updated_vol = registry.get(SOL_MINT).unwrap().baseline_volatility;
        assert!(
            updated_vol > initial_vol,
            "EMA should move toward higher observed volatility: {} > {}",
            updated_vol,
            initial_vol
        );
    }

    #[test]
    fn test_list_all() {
        let registry = ProfileRegistry::new();
        registry.get_or_create("Extra123", "EXT");
        let all = registry.list_all();
        assert!(all.len() >= 6);
    }

    #[test]
    fn test_update_profile() {
        let registry = ProfileRegistry::new();
        let mut profile = registry.get(SOL_MINT).unwrap();
        profile.attention_score = 0.95;
        registry.update(profile);
        assert_eq!(registry.get(SOL_MINT).unwrap().attention_score, 0.95);
    }

    #[test]
    fn test_promote_probation_to_active() {
        let registry = ProfileRegistry::new();
        registry.get_or_create("PromoMint123", "PROMO");
        assert_eq!(
            registry.get("PromoMint123").unwrap().tier,
            TokenTier::Probation
        );

        assert!(registry.promote_to_active("PromoMint123"));
        let profile = registry.get("PromoMint123").unwrap();
        assert_eq!(profile.tier, TokenTier::Active);
        assert!(profile.max_position >= 0.5);
    }

    #[test]
    fn test_demote_active_to_probation() {
        let registry = ProfileRegistry::new();
        registry.get_or_create("DemoMint123", "DEMO");
        registry.promote_to_active("DemoMint123");
        assert_eq!(
            registry.get("DemoMint123").unwrap().tier,
            TokenTier::Active
        );

        assert!(registry.demote_to_probation("DemoMint123"));
        assert_eq!(
            registry.get("DemoMint123").unwrap().tier,
            TokenTier::Probation
        );
    }

    #[test]
    fn test_prune_removes_non_core() {
        let registry = ProfileRegistry::new();
        registry.get_or_create("PruneMint123", "PRN");
        assert!(registry.get("PruneMint123").is_some());

        assert!(registry.prune("PruneMint123"));
        assert!(registry.get("PruneMint123").is_none());
    }

    #[test]
    fn test_prune_cannot_remove_core() {
        let registry = ProfileRegistry::new();
        assert!(!registry.prune(SOL_MINT));
        assert!(registry.get(SOL_MINT).is_some());
    }

    #[test]
    fn test_list_by_tier() {
        let registry = ProfileRegistry::new();
        registry.get_or_create("TierMint1", "T1");
        registry.get_or_create("TierMint2", "T2");

        let probation = registry.list_by_tier(TokenTier::Probation);
        assert_eq!(probation.len(), 2);

        let core = registry.list_by_tier(TokenTier::Core);
        assert_eq!(core.len(), 5);
    }
}
