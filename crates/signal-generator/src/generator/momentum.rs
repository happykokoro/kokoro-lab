use super::HierarchicalSignalGenerator;
use crate::types::{ActiveCluster, ClusterPhase};

pub struct MomentumSignal {
    pub direction: f64,
    pub magnitude: f64,
    pub confidence: f64,
    pub sources: MomentumSources,
}

pub struct MomentumSources {
    pub flow_contribution: f64,
    pub whale_contribution: f64,
    pub cluster_contribution: f64,
    pub velocity_contribution: f64,
}

impl HierarchicalSignalGenerator {
    pub fn compute_momentum_signal(&self) -> MomentumSignal {
        let flow_state = self.order_flow.state();
        let whale_state = self.whale_detector.state();
        let clusters = self.cluster_detector.active_clusters();
        let flow_active = self.order_flow.is_active();

        // Flow momentum direction: signum * clamped abs
        let flow_dir = if flow_active {
            flow_state.flow_momentum_ema.signum() * flow_state.flow_momentum_ema.abs().min(1.0)
        } else {
            0.0
        };

        // Whale net pressure direction
        let whale_dir = if whale_state.whale_count_recent > 0 {
            whale_state.net_whale_pressure.signum()
        } else {
            0.0
        };

        // Cluster phase direction
        let cluster_dir = cluster_momentum_direction(clusters);

        // H-inf velocity tiebreaker (demoted)
        let velocity_dir = self.velocity.ema_medium.value.signum();

        // Weights
        let flow_weight = if flow_active { 0.4 } else { 0.0 };
        let whale_weight = if whale_state.whale_count_recent > 0 {
            0.3
        } else {
            0.0
        };
        let cluster_weight = if !clusters.is_empty() { 0.2 } else { 0.0 };
        let velocity_weight = 0.1;
        let total_weight = flow_weight + whale_weight + cluster_weight + velocity_weight;

        let direction = if total_weight > 0.0 {
            (flow_dir * flow_weight
                + whale_dir * whale_weight
                + cluster_dir * cluster_weight
                + velocity_dir * velocity_weight)
                / total_weight
        } else {
            0.0
        };

        // Magnitude from flow intensity
        let historical_max = flow_state.flow_momentum_ema.abs().max(1e-10);
        let base_magnitude = flow_state.flow_momentum_ema.abs() / (historical_max + 1e-10);

        // Whale amplification
        let whale_amplified = if let Some(whale) = &whale_state.largest_recent {
            let typical_whale_size = whale.volume; // use current whale as reference
            (base_magnitude * (1.0 + whale.volume / (typical_whale_size + 1e-10)))
                .min(2.0 * base_magnitude)
        } else {
            base_magnitude
        };

        // Cluster phase damping: if cluster direction opposes momentum direction
        let magnitude = if !clusters.is_empty() {
            let cluster_net = cluster_momentum_direction(clusters);
            if cluster_net.signum() != direction.signum() && cluster_net.abs() > 1e-6 {
                whale_amplified * 0.5
            } else {
                whale_amplified
            }
        } else {
            whale_amplified
        };
        let magnitude = magnitude.clamp(0.0, 1.0);

        // Confidence: how many sources agree on direction
        let mut agree_count = 0.0;
        let mut total_sources = 0.0;
        if flow_active {
            total_sources += 1.0;
            if flow_dir.signum() == direction.signum() && direction.abs() > 1e-6 {
                agree_count += 1.0;
            }
        }
        if whale_state.whale_count_recent > 0 {
            total_sources += 1.0;
            if whale_dir.signum() == direction.signum() && direction.abs() > 1e-6 {
                agree_count += 1.0;
            }
        }
        if !clusters.is_empty() {
            total_sources += 1.0;
            if cluster_dir.signum() == direction.signum() && direction.abs() > 1e-6 {
                agree_count += 1.0;
            }
        }
        let confidence = if total_sources > 0.0 {
            agree_count / total_sources
        } else {
            0.0
        };

        MomentumSignal {
            direction,
            magnitude,
            confidence,
            sources: MomentumSources {
                flow_contribution: flow_dir * flow_weight,
                whale_contribution: whale_dir * whale_weight,
                cluster_contribution: cluster_dir * cluster_weight,
                velocity_contribution: velocity_dir * velocity_weight,
            },
        }
    }
}

fn cluster_momentum_direction(clusters: &[ActiveCluster]) -> f64 {
    if clusters.is_empty() {
        return 0.0;
    }
    let mut net = 0.0;
    for c in clusters {
        let dir = match c.phase {
            ClusterPhase::Accumulation | ClusterPhase::Momentum if c.direction => c.strength,
            ClusterPhase::Distribution => -c.strength,
            ClusterPhase::Momentum if !c.direction => -c.strength,
            _ => 0.0,
        };
        net += dir;
    }
    net.signum()
}
