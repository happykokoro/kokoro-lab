use serde::{Deserialize, Serialize};

pub const SOL_MINT: &str = "So11111111111111111111111111111111111111112";
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
pub const USDT_MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";

pub fn is_base_asset(mint: &str) -> bool {
    matches!(mint, SOL_MINT | USDC_MINT | USDT_MINT)
}

/// Event emitted when a new (untracked) token is discovered
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenDiscoveryEvent {
    pub token_mint: String,
    pub symbol: Option<String>,
    pub source: DiscoverySource,
    pub discovered_by_wallet: Option<String>,
    pub liquidity_usd: Option<f64>,
    pub timestamp: i64,
}

/// What triggered the token discovery
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiscoverySource {
    /// Tracked wallet bought an unknown token
    SmartMoneySwap,
    /// Multiple independent wallets bought same token within 1 hour
    MultiWalletCluster,
    /// Cross-DEX spread detected on untracked token
    ArbitrageScanner,
    /// Manual addition via API
    ManualApi,
}

/// Why a token was removed from the universe
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PruneReason {
    LowAttention,
    LowLiquidity,
    LowSafety,
    ConsecutiveLosses,
    WashTradingSuspected,
    EmergencyPrune,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TokenTier {
    /// Always monitored, full filter stack, well-calibrated
    Core,
    /// Earned their place, standard filter stack
    Active,
    /// New arrivals, conservative params, data collection
    Probation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierBounds {
    pub stop_loss_range: (f64, f64),
    pub take_profit_range: (f64, f64),
    pub max_position_range: (f64, f64),
    pub min_observations_to_calibrate: u64,
}

impl TierBounds {
    pub fn for_tier(tier: TokenTier) -> Self {
        match tier {
            TokenTier::Core => Self {
                stop_loss_range: (-0.15, -0.05),
                take_profit_range: (0.10, 0.50),
                max_position_range: (1.0, 10.0),
                min_observations_to_calibrate: 500,
            },
            TokenTier::Active => Self {
                stop_loss_range: (-0.25, -0.08),
                take_profit_range: (0.15, 1.00),
                max_position_range: (0.5, 5.0),
                min_observations_to_calibrate: 200,
            },
            TokenTier::Probation => Self {
                stop_loss_range: (-0.30, -0.10),
                take_profit_range: (0.20, 1.50),
                max_position_range: (0.05, 0.5),
                min_observations_to_calibrate: 50,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenProfile {
    pub token_mint: String,
    pub symbol: String,
    pub tier: TokenTier,

    // Kalman filter parameters
    pub q_price: f64,
    pub q_velocity: f64,
    pub r_measurement: f64,

    // Trend detection thresholds (price-normalized)
    pub neutral_velocity_threshold: f64,
    pub strong_velocity_threshold: f64,

    // Risk parameters
    pub stop_loss_pct: f64,
    pub take_profit_pct: f64,
    pub max_position: f64,

    // Regime baselines
    pub baseline_volatility: f64,
    pub baseline_volume_usd: f64,

    // Safety
    pub min_liquidity_usd: f64,

    // Scoring (dynamic)
    pub attention_score: f64,
    pub observation_count: u64,
    pub last_updated: i64,

    // Auto-calibration bounds (set by tier)
    pub bounds: TierBounds,
}

impl TokenProfile {
    /// Create a new profile with tier-appropriate defaults.
    pub fn new(token_mint: &str, symbol: &str, tier: TokenTier) -> Self {
        let bounds = TierBounds::for_tier(tier);
        let (q_price, q_velocity, r_measurement, stop_loss, take_profit, max_pos, min_liq) =
            match tier {
                TokenTier::Core => (0.001, 0.0001, 0.01, -0.10, 0.30, 5.0, 50_000.0),
                TokenTier::Active => (0.005, 0.0005, 0.02, -0.15, 0.50, 2.0, 10_000.0),
                TokenTier::Probation => (0.01, 0.001, 0.05, -0.20, 0.80, 0.2, 5_000.0),
            };

        Self {
            token_mint: token_mint.to_string(),
            symbol: symbol.to_string(),
            tier,
            q_price,
            q_velocity,
            r_measurement,
            neutral_velocity_threshold: 0.0001,
            strong_velocity_threshold: 0.005,
            stop_loss_pct: stop_loss,
            take_profit_pct: take_profit,
            max_position: max_pos,
            baseline_volatility: 0.03,
            baseline_volume_usd: 0.0,
            min_liquidity_usd: min_liq,
            attention_score: 0.5,
            observation_count: 0,
            last_updated: 0,
            bounds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_base_asset() {
        assert!(is_base_asset(SOL_MINT));
        assert!(is_base_asset(USDC_MINT));
        assert!(is_base_asset(USDT_MINT));
        assert!(!is_base_asset("SomeRandomToken"));
    }

    #[test]
    fn test_token_profile_tier_defaults() {
        let core = TokenProfile::new(SOL_MINT, "SOL", TokenTier::Core);
        assert_eq!(core.tier, TokenTier::Core);
        assert_eq!(core.q_price, 0.001);
        assert_eq!(core.max_position, 5.0);
        assert_eq!(core.stop_loss_pct, -0.10);

        let active = TokenProfile::new("test", "TEST", TokenTier::Active);
        assert_eq!(active.q_price, 0.005);
        assert_eq!(active.max_position, 2.0);

        let prob = TokenProfile::new("test2", "TEST2", TokenTier::Probation);
        assert_eq!(prob.q_price, 0.01);
        assert_eq!(prob.max_position, 0.2);
    }

    #[test]
    fn test_tier_bounds_ranges() {
        let core_bounds = TierBounds::for_tier(TokenTier::Core);
        assert!(core_bounds.stop_loss_range.0 < core_bounds.stop_loss_range.1);
        assert!(core_bounds.min_observations_to_calibrate == 500);

        let prob_bounds = TierBounds::for_tier(TokenTier::Probation);
        assert!(prob_bounds.min_observations_to_calibrate == 50);
        // Probation should have wider stop-loss range (more room)
        assert!(prob_bounds.stop_loss_range.0 < core_bounds.stop_loss_range.0);
    }

    #[test]
    fn test_token_profile_serialization() {
        let profile = TokenProfile::new(SOL_MINT, "SOL", TokenTier::Core);
        let json = serde_json::to_string(&profile).unwrap();
        let back: TokenProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.token_mint, SOL_MINT);
        assert_eq!(back.tier, TokenTier::Core);
        assert_eq!(back.q_price, 0.001);
    }
}
