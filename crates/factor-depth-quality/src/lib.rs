use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use shared_types::DepthProfile;
use tracing::debug;

/// Depth quality filter factor. This is a Filter-role factor:
/// - If depth_score < 0.3 -> Sell (veto)
/// - If slippage too high (> 200 bps at 1 SOL) -> Sell (veto)
/// - Otherwise -> Hold (no objection)
pub struct DepthQualityFactor {
    min_depth_score: f64,
    max_slippage_bps: u32,
    tick_count: usize,
    warmup_ticks: usize,
}

impl DepthQualityFactor {
    pub fn new(warmup_ticks: usize) -> Self {
        Self {
            min_depth_score: 0.3,
            max_slippage_bps: 200,
            tick_count: 0,
            warmup_ticks,
        }
    }

    pub fn with_thresholds(
        min_depth_score: f64,
        max_slippage_bps: u32,
        warmup_ticks: usize,
    ) -> Self {
        Self {
            min_depth_score,
            max_slippage_bps,
            tick_count: 0,
            warmup_ticks,
        }
    }
}

impl AlphaFactor for DepthQualityFactor {
    fn name(&self) -> &str {
        "depth-quality"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::DepthUpdate {
            return None;
        }

        let profile: DepthProfile = serde_json::from_value(input.payload.clone()).ok()?;
        self.tick_count += 1;

        // Check depth score
        if profile.depth_score < self.min_depth_score {
            debug!(
                "Depth veto: score={:.2} < {:.2} for {}",
                profile.depth_score,
                self.min_depth_score,
                &input.token_mint[..input.token_mint.len().min(8)],
            );
            let signal = AlphaSignal::new(self.name(), &input.token_mint, Direction::Sell, 0.9, 60)
                .with_metadata(serde_json::json!({
                    "veto_reason": "low_depth_score",
                    "depth_score": profile.depth_score,
                }));
            return Some(signal);
        }

        // Check slippage at 1 SOL
        let slippage_at_1sol = profile
            .slippage_estimates
            .iter()
            .find(|s| (s.trade_size_sol - 1.0).abs() < 0.5)
            .map(|s| s.slippage_bps);

        if let Some(slippage) = slippage_at_1sol {
            if slippage > self.max_slippage_bps {
                debug!(
                    "Depth veto: slippage={}bps > {}bps for {}",
                    slippage,
                    self.max_slippage_bps,
                    &input.token_mint[..input.token_mint.len().min(8)],
                );
                let signal =
                    AlphaSignal::new(self.name(), &input.token_mint, Direction::Sell, 0.8, 60)
                        .with_metadata(serde_json::json!({
                            "veto_reason": "high_slippage",
                            "slippage_bps": slippage,
                        }));
                return Some(signal);
            }
        }

        // No objection — Hold
        None
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

/// Create a DepthQualityFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    Some(Box::new(DepthQualityFactor::new(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_types::SlippageEstimate;

    fn make_depth_input(depth_score: f64, slippage_bps: u32) -> FactorInput {
        let profile = DepthProfile {
            token_mint: "TestToken123456789012345678901234567".to_string(),
            mid_price: 0.001,
            bid_depth_sol: 100.0,
            ask_depth_sol: 100.0,
            bid_ask_ratio: 1.0,
            slippage_estimates: vec![SlippageEstimate {
                trade_size_sol: 1.0,
                expected_price: 0.00101,
                slippage_bps,
                price_impact_pct: slippage_bps as f64 / 100.0,
            }],
            depth_score,
            timestamp: chrono::Utc::now().timestamp(),
        };

        FactorInput {
            input_type: FactorInputType::DepthUpdate,
            token_mint: "TestToken123456789012345678901234567".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(&profile).unwrap(),
            chain: None,
        }
    }

    #[test]
    fn test_low_depth_score_vetoes() {
        let mut factor = DepthQualityFactor::new(0);
        let input = make_depth_input(0.1, 50);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Sell);
        assert!(s.metadata.get("veto_reason").is_some());
    }

    #[test]
    fn test_high_slippage_vetoes() {
        let mut factor = DepthQualityFactor::new(0);
        let input = make_depth_input(0.8, 500);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Sell);
    }

    #[test]
    fn test_good_depth_passes() {
        let mut factor = DepthQualityFactor::new(0);
        let input = make_depth_input(0.8, 50);
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_warmup() {
        let mut factor = DepthQualityFactor::new(3);
        assert!(!factor.warmup_complete());
        for _ in 0..3 {
            let input = make_depth_input(0.1, 50);
            factor.process(&input);
        }
        assert!(factor.warmup_complete());
    }
}
