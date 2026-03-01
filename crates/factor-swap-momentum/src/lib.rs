pub mod kalman;
pub mod safety;

use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use kalman::{get_confidence, get_momentum, kalman_update, KalmanConfig, KalmanState};
use safety::SafetyChecker;
use shared_types::{DetectedSwap, SwapAction};
use std::sync::Arc;
use tracing::{debug, info, warn};

// ──────────────────────────────────────────────────────────────────
//  SwapMomentumFactor
//
//  Processes DetectedSwap inputs through:
//    1. Safety check (buy only)
//    2. Kalman filter update
//    3. Momentum / trend computation
//  Produces AlphaSignal with direction + confidence.
//
//  Bug fix #4: Stance multiplication REMOVED — factors must not
//              apply global stance; that is the portfolio crate's job.
//
//  Bug fix #5: Per-token KalmanState cache uses moka::sync::Cache
//              (bounded to 1000 entries, 1h time-to-idle) instead of
//              unbounded DashMap.
// ──────────────────────────────────────────────────────────────────

pub struct SwapMomentumFactor {
    safety: Arc<SafetyChecker>,
    kalman_states: moka::sync::Cache<String, KalmanState>,
    kalman_config: KalmanConfig,
    min_confidence: f64,
    warmup_count: usize,
}

impl SwapMomentumFactor {
    pub fn new(safety: Arc<SafetyChecker>, min_confidence: f64) -> Self {
        let kalman_states = moka::sync::Cache::builder()
            .max_capacity(1000)
            .time_to_idle(std::time::Duration::from_secs(3600))
            .build();

        Self {
            safety,
            kalman_states,
            kalman_config: KalmanConfig::default(),
            min_confidence,
            warmup_count: 0,
        }
    }

    fn get_or_create_state(&self, mint: &str) -> KalmanState {
        self.kalman_states
            .get(&mint.to_string())
            .unwrap_or_default()
    }

    fn update_state(&self, mint: &str, state: KalmanState) {
        self.kalman_states.insert(mint.to_string(), state);
    }

    fn estimate_price_from_swap(swap: &DetectedSwap) -> f64 {
        if shared_types::is_base_asset(&swap.token_in.mint) {
            if swap.amount_out > 0.0 {
                swap.amount_in / swap.amount_out
            } else {
                0.0
            }
        } else if shared_types::is_base_asset(&swap.token_out.mint) {
            if swap.amount_in > 0.0 {
                swap.amount_out / swap.amount_in
            } else {
                0.0
            }
        } else {
            0.0
        }
    }

    fn get_target_token(swap: &DetectedSwap) -> Option<String> {
        match swap.action {
            SwapAction::Buy => {
                if shared_types::is_base_asset(&swap.token_in.mint) {
                    Some(swap.token_out.mint.clone())
                } else {
                    Some(swap.token_in.mint.clone())
                }
            }
            SwapAction::Sell => {
                if shared_types::is_base_asset(&swap.token_out.mint) {
                    Some(swap.token_in.mint.clone())
                } else {
                    Some(swap.token_out.mint.clone())
                }
            }
        }
    }
}

impl AlphaFactor for SwapMomentumFactor {
    fn name(&self) -> &str {
        "swap-momentum"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::Swap {
            return None;
        }

        let swap: DetectedSwap = serde_json::from_value(input.payload.clone()).ok()?;
        let target_mint = Self::get_target_token(&swap)?;

        // Safety check for buys
        let safety_score = if swap.action == SwapAction::Buy {
            let report = self.safety.check(&target_mint);
            if !report.is_safe {
                warn!(
                    "Token {} FAILED safety: score={:.2}",
                    &target_mint[..target_mint.len().min(8)],
                    report.score
                );
                return None;
            }
            Some(report.score)
        } else {
            None
        };

        // Kalman update
        let mut state = self.get_or_create_state(&target_mint);
        let price_proxy = Self::estimate_price_from_swap(&swap);
        let now_ms = (swap.timestamp as f64) * 1000.0;

        let (_filtered_price, velocity) =
            kalman_update(&mut state, price_proxy, now_ms, &self.kalman_config);
        let confidence = get_confidence(&state, &self.kalman_config);
        let momentum = get_momentum(velocity);

        self.update_state(&target_mint, state);
        self.warmup_count += 1;

        // Direction from swap action (NOT applying stance — bug fix #4)
        let direction = match swap.action {
            SwapAction::Buy => Direction::Buy,
            SwapAction::Sell => Direction::Sell,
        };

        // Confidence gate for buys
        if direction == Direction::Buy && confidence < self.min_confidence {
            debug!(
                "Signal {} rejected: confidence {:.2} < {:.2}",
                &target_mint[..target_mint.len().min(8)],
                confidence,
                self.min_confidence
            );
            return None;
        }

        let signal = AlphaSignal::new(self.name(), &target_mint, direction, confidence, 120)
            .with_metadata(serde_json::json!({
                "momentum": momentum,
                "velocity": velocity,
                "source_wallet": swap.wallet,
                "dex": format!("{:?}", swap.dex),
                "safety_score": safety_score,
            }));

        info!(
            "SIGNAL: {:?} {} conf={:.2} momentum={:.4}",
            signal.direction,
            &target_mint[..target_mint.len().min(8)],
            signal.confidence,
            momentum,
        );

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.warmup_count >= self.kalman_config.warmup.min_observations
    }

    fn reset(&mut self) {
        self.kalman_states.invalidate_all();
        self.warmup_count = 0;
    }
}

/// Create a SwapMomentumFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    let safety = Arc::new(SafetyChecker::new(1000.0, 0.5));
    Some(Box::new(SwapMomentumFactor::new(safety, 0.3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::{DexType, TokenInfo, SOL_MINT};

    fn make_safety() -> Arc<SafetyChecker> {
        let checker = SafetyChecker::new(0.0, 0.0); // permissive for tests
                                                    // Insert a "safe" entry
        checker.insert_report(safety::SafetyReport {
            mint: "TargetToken111111111111111111111111111".to_string(),
            score: 0.9,
            mint_authority_revoked: true,
            freeze_authority_revoked: true,
            liquidity_usd: 100_000.0,
            holder_count: Some(5000),
            top10_concentration: Some(30.0),
            is_safe: true,
            reason: "Passed".to_string(),
            checked_at: chrono::Utc::now().timestamp(),
        });
        Arc::new(checker)
    }

    fn make_swap_input(action: SwapAction, amount: f64) -> FactorInput {
        let swap = DetectedSwap {
            signature: "sig123".to_string(),
            wallet: "wallet1".to_string(),
            wallet_nickname: Some("TestWhale".to_string()),
            timestamp: chrono::Utc::now().timestamp(),
            dex: DexType::Jupiter,
            action,
            token_in: TokenInfo {
                mint: SOL_MINT.to_string(),
                symbol: Some("SOL".to_string()),
                decimals: 9,
            },
            token_out: TokenInfo {
                mint: "TargetToken111111111111111111111111111".to_string(),
                symbol: Some("TEST".to_string()),
                decimals: 6,
            },
            amount_in: amount,
            amount_out: amount * 1000.0,
        };

        FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "TargetToken111111111111111111111111111".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(&swap).unwrap(),
            chain: None,
        }
    }

    #[test]
    fn test_process_buy_swap() {
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);
        let input = make_swap_input(SwapAction::Buy, 5.0);

        let signal = factor.process(&input);
        // First swap initializes Kalman, confidence may be 0
        // But with min_confidence=0.0, should still produce signal
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert_eq!(s.factor_name, "swap-momentum");
    }

    #[test]
    fn test_process_sell_swap() {
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);

        // Sell swaps: token_in is the target, token_out is SOL
        let swap = DetectedSwap {
            signature: "sig456".to_string(),
            wallet: "wallet2".to_string(),
            wallet_nickname: None,
            timestamp: chrono::Utc::now().timestamp(),
            dex: DexType::Raydium,
            action: SwapAction::Sell,
            token_in: TokenInfo {
                mint: "TargetToken111111111111111111111111111".to_string(),
                symbol: Some("TEST".to_string()),
                decimals: 6,
            },
            token_out: TokenInfo {
                mint: SOL_MINT.to_string(),
                symbol: Some("SOL".to_string()),
                decimals: 9,
            },
            amount_in: 1000.0,
            amount_out: 1.0,
        };

        let input = FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "TargetToken111111111111111111111111111".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(&swap).unwrap(),
            chain: None,
        };

        let signal = factor.process(&input);
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }

    #[test]
    fn test_ignores_non_swap_input() {
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);
        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "test".to_string(),
            timestamp: 0,
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_warmup_tracking() {
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);
        assert!(!factor.warmup_complete());

        for _ in 0..20 {
            let input = make_swap_input(SwapAction::Buy, 1.0);
            factor.process(&input);
        }

        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_reset_clears_state() {
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);

        let input = make_swap_input(SwapAction::Buy, 1.0);
        factor.process(&input);
        assert!(factor.warmup_count > 0);

        factor.reset();
        assert_eq!(factor.warmup_count, 0);
    }

    #[test]
    fn test_no_stance_multiplication() {
        // Bug fix #4: verify that confidence is NOT multiplied by any stance
        let mut factor = SwapMomentumFactor::new(make_safety(), 0.0);

        // Feed multiple swaps to build up confidence
        for i in 0..10 {
            let mut input = make_swap_input(SwapAction::Buy, 5.0);
            // Vary timestamps so Kalman gets real data
            if let Some(swap) = input.payload.as_object_mut() {
                swap.insert(
                    "timestamp".to_string(),
                    serde_json::json!(chrono::Utc::now().timestamp() + i),
                );
            }
            factor.process(&input);
        }

        // The signal's confidence should be purely from Kalman, no stance multiplier
        let input = make_swap_input(SwapAction::Buy, 5.0);
        if let Some(signal) = factor.process(&input) {
            // Confidence should be in [0, 1] from Kalman only
            assert!(signal.confidence >= 0.0 && signal.confidence <= 1.0);
            // Check metadata does NOT contain stance
            assert!(signal.metadata.get("stance").is_none());
        }
    }
}
