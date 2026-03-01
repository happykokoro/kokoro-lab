use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use shared_types::{ClusterSignal, SwapAction};
use tracing::debug;

/// Cluster activity factor: processes ClusterSignal -> AlphaSignal.
/// If coordination_score > 0.7 and volume > threshold, generate signal
/// in the direction of the cluster action.
pub struct ClusterActivityFactor {
    volume_threshold_sol: f64,
    min_coordination: f64,
    tick_count: usize,
    warmup_ticks: usize,
}

impl ClusterActivityFactor {
    pub fn new(volume_threshold_sol: f64, warmup_ticks: usize) -> Self {
        Self {
            volume_threshold_sol,
            min_coordination: 0.7,
            tick_count: 0,
            warmup_ticks,
        }
    }
}

impl AlphaFactor for ClusterActivityFactor {
    fn name(&self) -> &str {
        "cluster-activity"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::ClusterEvent {
            return None;
        }

        let cluster: ClusterSignal = serde_json::from_value(input.payload.clone()).ok()?;
        self.tick_count += 1;

        if cluster.coordination_score < self.min_coordination {
            return None;
        }

        if cluster.total_volume_sol < self.volume_threshold_sol {
            return None;
        }

        let direction = match cluster.action {
            SwapAction::Buy => Direction::Buy,
            SwapAction::Sell => Direction::Sell,
        };

        // Confidence scales with coordination score and participating wallets
        let wallet_factor = (cluster.participating_wallets as f64 / 5.0).min(1.0);
        let confidence = (cluster.coordination_score * 0.7 + wallet_factor * 0.3).clamp(0.0, 1.0);

        debug!(
            "Cluster: {:?} coord={:.2} vol={:.2} wallets={} conf={:.2}",
            direction,
            cluster.coordination_score,
            cluster.total_volume_sol,
            cluster.participating_wallets,
            confidence,
        );

        let signal = AlphaSignal::new(self.name(), &input.token_mint, direction, confidence, 120)
            .with_metadata(serde_json::json!({
                "cluster_id": cluster.cluster_id,
                "coordination_score": cluster.coordination_score,
                "total_volume_sol": cluster.total_volume_sol,
                "participating_wallets": cluster.participating_wallets,
            }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

/// Create a ClusterActivityFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    Some(Box::new(ClusterActivityFactor::new(1.0, 3)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_cluster_input(
        action: SwapAction,
        coordination: f64,
        volume: f64,
        wallets: usize,
    ) -> FactorInput {
        let signal = ClusterSignal {
            cluster_id: "cluster-1".to_string(),
            action,
            token_mint: "TestToken123456789012345678901234567".to_string(),
            total_volume_sol: volume,
            participating_wallets: wallets,
            coordination_score: coordination,
            timestamp: chrono::Utc::now().timestamp(),
        };

        FactorInput {
            input_type: FactorInputType::ClusterEvent,
            token_mint: "TestToken123456789012345678901234567".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(&signal).unwrap(),
            chain: None,
        }
    }

    #[test]
    fn test_high_coordination_buy() {
        let mut factor = ClusterActivityFactor::new(1.0, 0);
        let input = make_cluster_input(SwapAction::Buy, 0.9, 10.0, 5);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert!(s.confidence > 0.5);
    }

    #[test]
    fn test_low_coordination_rejected() {
        let mut factor = ClusterActivityFactor::new(1.0, 0);
        let input = make_cluster_input(SwapAction::Buy, 0.3, 10.0, 5);
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_low_volume_rejected() {
        let mut factor = ClusterActivityFactor::new(5.0, 0);
        let input = make_cluster_input(SwapAction::Buy, 0.9, 2.0, 5);
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_sell_direction() {
        let mut factor = ClusterActivityFactor::new(1.0, 0);
        let input = make_cluster_input(SwapAction::Sell, 0.85, 10.0, 3);
        let signal = factor.process(&input).unwrap();
        assert_eq!(signal.direction, Direction::Sell);
    }

}
