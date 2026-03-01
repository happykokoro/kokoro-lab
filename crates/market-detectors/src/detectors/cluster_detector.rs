use crate::config::ClusterConfig;
use crate::types::{ActiveCluster, ClusterPhase};
use std::collections::VecDeque;

struct TradeEvent {
    timestamp: f64,
    is_buy: bool,
    volume: f64,
    price: f64,
}

pub struct ClusterDetector {
    recent_trades: VecDeque<TradeEvent>,
    active_clusters: Vec<ActiveCluster>,
    config: ClusterConfig,
}

impl ClusterDetector {
    pub fn new(config: &ClusterConfig) -> Self {
        Self {
            recent_trades: VecDeque::new(),
            active_clusters: Vec::new(),
            config: config.clone(),
        }
    }

    pub fn process_trade(&mut self, timestamp: f64, is_buy: bool, volume: f64, price: f64) {
        self.recent_trades.push_back(TradeEvent {
            timestamp,
            is_buy,
            volume,
            price,
        });

        // Keep a bounded window of recent trades
        let max_window = self.config.max_active_clusters * self.config.min_trades * 4;
        while self.recent_trades.len() > max_window.max(200) {
            self.recent_trades.pop_front();
        }

        // Expire clusters that haven't had a matching trade in gap_secs
        self.expire_clusters(timestamp);

        // Try to extend existing cluster or detect new one
        self.detect_clusters(timestamp);
    }

    fn expire_clusters(&mut self, now: f64) {
        self.active_clusters
            .retain(|c| now - c.end_ts < self.config.gap_secs);
    }

    fn detect_clusters(&mut self, now: f64) {
        let window_start = now - self.config.time_window_secs;

        // Collect trades within the detection window
        let window_trades: Vec<&TradeEvent> = self
            .recent_trades
            .iter()
            .filter(|t| t.timestamp >= window_start)
            .collect();

        if window_trades.len() < self.config.min_trades {
            return;
        }

        // Count buys vs sells in window
        let buy_count = window_trades.iter().filter(|t| t.is_buy).count();
        let sell_count = window_trades.len() - buy_count;
        let total = window_trades.len();

        let buy_ratio = buy_count as f64 / total as f64;
        let sell_ratio = sell_count as f64 / total as f64;

        // Check if either direction exceeds threshold
        let (is_cluster, is_buy_cluster) = if buy_ratio >= self.config.min_direction_ratio
            && buy_count >= self.config.min_trades
        {
            (true, true)
        } else if sell_ratio >= self.config.min_direction_ratio
            && sell_count >= self.config.min_trades
        {
            (true, false)
        } else {
            (false, false)
        };

        if !is_cluster {
            return;
        }

        // Check if this cluster extends an existing one
        for cluster in &mut self.active_clusters {
            if cluster.direction == is_buy_cluster && now - cluster.end_ts < self.config.gap_secs {
                // Extend existing cluster
                cluster.end_ts = now;
                let matching: Vec<&TradeEvent> = window_trades
                    .iter()
                    .filter(|t| t.is_buy == is_buy_cluster)
                    .copied()
                    .collect();
                cluster.trade_count = matching.len();
                cluster.total_volume = matching.iter().map(|t| t.volume).sum();
                cluster.avg_trade_size = if cluster.trade_count > 0 {
                    cluster.total_volume / cluster.trade_count as f64
                } else {
                    0.0
                };
                let duration = (cluster.end_ts - cluster.start_ts).max(0.1);
                cluster.intensity = cluster.trade_count as f64 / duration;
                let tc = cluster.trade_count;
                let int = cluster.intensity;
                cluster.strength = compute_strength_static(&self.config, tc, int);
                cluster.phase = classify_phase_static(&self.config, is_buy_cluster, &window_trades);
                return;
            }
        }

        // Create new cluster
        if self.active_clusters.len() >= self.config.max_active_clusters {
            // Remove oldest/weakest cluster
            if let Some(min_idx) = self
                .active_clusters
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    a.1.strength
                        .partial_cmp(&b.1.strength)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
            {
                self.active_clusters.remove(min_idx);
            }
        }

        let matching: Vec<&TradeEvent> = window_trades
            .iter()
            .filter(|t| t.is_buy == is_buy_cluster)
            .copied()
            .collect();
        let start_ts = matching.first().map(|t| t.timestamp).unwrap_or(now);
        let total_volume: f64 = matching.iter().map(|t| t.volume).sum();
        let trade_count = matching.len();
        let avg_trade_size = if trade_count > 0 {
            total_volume / trade_count as f64
        } else {
            0.0
        };
        let duration = (now - start_ts).max(0.1);
        let intensity = trade_count as f64 / duration;
        let strength = self.compute_strength(trade_count, intensity);
        let phase = self.classify_phase(is_buy_cluster, &window_trades);

        self.active_clusters.push(ActiveCluster {
            start_ts,
            end_ts: now,
            direction: is_buy_cluster,
            trade_count,
            total_volume,
            avg_trade_size,
            intensity,
            strength,
            phase,
        });
    }

    fn compute_strength(&self, trade_count: usize, intensity: f64) -> f64 {
        compute_strength_static(&self.config, trade_count, intensity)
    }

    fn classify_phase(&self, is_buy_cluster: bool, trades: &[&TradeEvent]) -> ClusterPhase {
        classify_phase_static(&self.config, is_buy_cluster, trades)
    }

    pub fn active_clusters(&self) -> &[ActiveCluster] {
        &self.active_clusters
    }

    /// Net cluster direction: positive = buy clusters dominate, negative = sell.
    pub fn net_direction(&self) -> f64 {
        let mut net = 0.0;
        for c in &self.active_clusters {
            let signed = if c.direction { c.strength } else { -c.strength };
            net += signed;
        }
        net
    }
}

fn compute_strength_static(config: &ClusterConfig, trade_count: usize, intensity: f64) -> f64 {
    let count_factor = (trade_count as f64 / config.min_trades as f64).min(3.0) / 3.0;
    let intensity_factor =
        (intensity * config.time_window_secs / config.min_trades as f64).min(3.0) / 3.0;
    ((count_factor + intensity_factor) / 2.0).min(1.0)
}

fn classify_phase_static(
    config: &ClusterConfig,
    is_buy_cluster: bool,
    trades: &[&TradeEvent],
) -> ClusterPhase {
    if trades.len() < 2 {
        return ClusterPhase::Momentum;
    }
    let first_price = trades.first().unwrap().price;
    let last_price = trades.last().unwrap().price;
    let price_change = if first_price > 1e-12 {
        (last_price - first_price) / first_price
    } else {
        0.0
    };
    let threshold = config.price_change_threshold;
    if is_buy_cluster {
        if price_change.abs() < threshold {
            ClusterPhase::Accumulation
        } else {
            ClusterPhase::Momentum
        }
    } else if price_change.abs() < threshold {
        ClusterPhase::Distribution
    } else {
        ClusterPhase::Momentum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> ClusterConfig {
        ClusterConfig::default()
    }

    #[test]
    fn test_no_cluster_on_sparse_trades() {
        let mut cd = ClusterDetector::new(&default_config());
        // 3 trades spread out (< min_trades=5)
        cd.process_trade(1000.0, true, 5.0, 100.0);
        cd.process_trade(1010.0, true, 5.0, 100.1);
        cd.process_trade(1020.0, true, 5.0, 100.2);
        assert!(cd.active_clusters().is_empty());
    }

    #[test]
    fn test_cluster_direction() {
        // Buy cluster
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            min_direction_ratio: 0.7,
            ..default_config()
        });
        // 7 buys + 1 sell within 30s (7/8 = 87.5% buy ratio)
        for i in 0..7 {
            cd.process_trade(1000.0 + i as f64 * 2.0, true, 5.0, 100.0);
        }
        cd.process_trade(1014.0, false, 5.0, 100.0);

        assert!(
            !cd.active_clusters().is_empty(),
            "should detect buy cluster"
        );
        assert!(cd.active_clusters()[0].direction, "should be buy cluster");
        assert!(cd.net_direction() > 0.0);

        // Sell cluster
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            min_direction_ratio: 0.7,
            ..default_config()
        });
        for i in 0..8 {
            cd.process_trade(1000.0 + i as f64 * 2.0, false, 5.0, 100.0);
        }

        assert!(!cd.active_clusters().is_empty());
        assert!(!cd.active_clusters()[0].direction, "should be sell cluster");
        assert!(cd.net_direction() < 0.0);
    }

    #[test]
    fn test_cluster_expires() {
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            gap_secs: 60.0,
            min_direction_ratio: 0.7,
            ..default_config()
        });
        for i in 0..7 {
            cd.process_trade(1000.0 + i as f64 * 2.0, true, 5.0, 100.0);
        }
        assert!(!cd.active_clusters().is_empty());

        // Trade well after gap_secs
        cd.process_trade(1200.0, true, 1.0, 100.0);
        assert!(
            cd.active_clusters().is_empty()
                || cd.active_clusters().iter().all(|c| c.start_ts > 1100.0),
            "old cluster should have expired"
        );
    }

    #[test]
    fn test_accumulation_phase() {
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            min_direction_ratio: 0.7,
            price_change_threshold: 0.001,
            ..default_config()
        });
        // Buy cluster with stable price (< 0.1% change)
        for i in 0..7 {
            cd.process_trade(1000.0 + i as f64, true, 5.0, 100.0 + i as f64 * 0.005);
        }
        if let Some(c) = cd.active_clusters().first() {
            assert_eq!(c.phase, ClusterPhase::Accumulation);
        }
    }

    #[test]
    fn test_momentum_phase() {
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            min_direction_ratio: 0.7,
            price_change_threshold: 0.001,
            ..default_config()
        });
        // Buy cluster with significant price rise (> 0.1%)
        for i in 0..7 {
            cd.process_trade(1000.0 + i as f64, true, 5.0, 100.0 + i as f64 * 0.5);
        }
        if let Some(c) = cd.active_clusters().first() {
            assert_eq!(c.phase, ClusterPhase::Momentum);
        }
    }

    #[test]
    fn test_mixed_directions_no_cluster() {
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 5,
            time_window_secs: 30.0,
            min_direction_ratio: 0.7,
            ..default_config()
        });
        // Alternating buys/sells — no directional bias
        for i in 0..10 {
            cd.process_trade(1000.0 + i as f64, i % 2 == 0, 5.0, 100.0);
        }
        assert!(
            cd.active_clusters().is_empty(),
            "50/50 mix should not form cluster"
        );
    }

    #[test]
    fn test_max_clusters_bounded() {
        let mut cd = ClusterDetector::new(&ClusterConfig {
            min_trades: 3,
            time_window_secs: 10.0,
            gap_secs: 1000.0,
            min_direction_ratio: 0.7,
            max_active_clusters: 2,
            ..default_config()
        });
        // Create several clusters at different times
        for batch in 0..5 {
            let base_ts = 1000.0 + batch as f64 * 100.0;
            for i in 0..5 {
                cd.process_trade(base_ts + i as f64, batch % 2 == 0, 5.0, 100.0);
            }
        }
        assert!(
            cd.active_clusters().len() <= 2,
            "should be bounded at max_active_clusters=2, got {}",
            cd.active_clusters().len()
        );
    }
}
