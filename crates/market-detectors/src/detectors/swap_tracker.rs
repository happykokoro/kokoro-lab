use crate::config::SwapPressureConfig;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapMetrics {
    /// Net buy-sell volume ratio in [-1, 1]. Positive = buy pressure.
    pub net_pressure: f64,
    /// Swaps per minute within the window.
    pub swap_intensity: f64,
    /// Average swap size in SOL.
    pub avg_swap_size: f64,
    /// Fraction of swaps that are buys [0, 1].
    pub buy_ratio: f64,
    /// Total swap count in window.
    pub swap_count: usize,
    /// Fraction of swaps that arrived in temporal clusters (>=3 swaps within burst window). [0,1]
    pub burst_ratio: f64,
    /// Net pressure with exponential time decay (recent swaps weighted more). [-1,1]
    pub weighted_net_pressure: f64,
}

pub struct SwapPressureTracker {
    /// (timestamp_secs, is_buy, volume)
    events: VecDeque<(f64, bool, f64)>,
    window_secs: f64,
    metrics: SwapMetrics,
    config: SwapPressureConfig,
}

impl SwapPressureTracker {
    pub fn new(window_secs: f64, config: &SwapPressureConfig) -> Self {
        Self {
            events: VecDeque::new(),
            window_secs: window_secs.max(1.0),
            metrics: SwapMetrics {
                net_pressure: 0.0,
                swap_intensity: 0.0,
                avg_swap_size: 0.0,
                buy_ratio: 0.5,
                swap_count: 0,
                burst_ratio: 0.0,
                weighted_net_pressure: 0.0,
            },
            config: config.clone(),
        }
    }

    pub fn process_swap(&mut self, timestamp: f64, is_buy: bool, amount_in: f64, amount_out: f64) {
        // Volume in SOL: for buys amount_in is SOL spent, for sells amount_out is SOL received
        let volume = if is_buy { amount_in } else { amount_out };
        self.events.push_back((timestamp, is_buy, volume));
        self.evict_stale(timestamp);
        self.recompute_metrics();
    }

    fn evict_stale(&mut self, now: f64) {
        let cutoff = now - self.window_secs;
        while let Some(&(ts, _, _)) = self.events.front() {
            if ts < cutoff {
                self.events.pop_front();
            } else {
                break;
            }
        }
    }

    fn recompute_metrics(&mut self) {
        let n = self.events.len();
        if n == 0 {
            self.metrics = SwapMetrics {
                net_pressure: 0.0,
                swap_intensity: 0.0,
                avg_swap_size: 0.0,
                buy_ratio: 0.5,
                swap_count: 0,
                burst_ratio: 0.0,
                weighted_net_pressure: 0.0,
            };
            return;
        }

        let mut buy_volume = 0.0_f64;
        let mut sell_volume = 0.0_f64;
        let mut buy_count = 0usize;

        for &(_, is_buy, vol) in &self.events {
            if is_buy {
                buy_volume += vol;
                buy_count += 1;
            } else {
                sell_volume += vol;
            }
        }

        let total_volume = buy_volume + sell_volume;
        let net_pressure = if total_volume > 1e-12 {
            ((buy_volume - sell_volume) / total_volume).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        let buy_ratio = if n > 0 {
            buy_count as f64 / n as f64
        } else {
            0.5
        };

        // Compute time span for intensity
        let time_span = if n >= 2 {
            let first_ts = self.events.front().unwrap().0;
            let last_ts = self.events.back().unwrap().0;
            (last_ts - first_ts).max(1.0) // at least 1 second
        } else {
            self.window_secs
        };
        let swap_intensity = n as f64 / (time_span / 60.0).max(1.0 / 60.0);

        let avg_swap_size = total_volume / n as f64;

        // Burst detection: sliding window, mark swaps with >=min_burst_neighbors neighbors within +-burst_window_secs
        let burst_window = self.config.burst_window_secs;
        let min_neighbors = self.config.min_burst_neighbors;
        let mut burst_count = 0usize;
        let events: Vec<&(f64, bool, f64)> = self.events.iter().collect();
        for (i, ev_i) in events.iter().enumerate() {
            let ts_i = ev_i.0;
            let mut neighbors = 0usize;
            for (j, ev_j) in events.iter().enumerate() {
                if i != j && (ev_j.0 - ts_i).abs() <= burst_window {
                    neighbors += 1;
                }
                if neighbors >= min_neighbors {
                    break;
                }
            }
            if neighbors >= min_neighbors {
                burst_count += 1;
            }
        }
        let burst_ratio = burst_count as f64 / n as f64;

        // Volume-weighted pressure with exponential time decay
        let newest_ts = self.events.back().unwrap().0;
        let half_life = self.window_secs / self.config.decay_divisor;
        let mut weighted_buy_volume = 0.0_f64;
        let mut weighted_sell_volume = 0.0_f64;
        for &(ts, is_buy, vol) in &self.events {
            let age = newest_ts - ts;
            let weight = (-age / half_life).exp();
            if is_buy {
                weighted_buy_volume += vol * weight;
            } else {
                weighted_sell_volume += vol * weight;
            }
        }
        let weighted_total = weighted_buy_volume + weighted_sell_volume;
        let weighted_net_pressure = if weighted_total > 1e-12 {
            ((weighted_buy_volume - weighted_sell_volume) / weighted_total).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        self.metrics = SwapMetrics {
            net_pressure,
            swap_intensity,
            avg_swap_size,
            buy_ratio,
            swap_count: n,
            burst_ratio,
            weighted_net_pressure,
        };
    }

    pub fn metrics(&self) -> &SwapMetrics {
        &self.metrics
    }

    /// Active when there are at least 3 swaps in the window.
    pub fn is_active(&self) -> bool {
        self.events.len() >= 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> SwapPressureConfig {
        SwapPressureConfig::default()
    }

    #[test]
    fn test_swap_tracker_process_and_metrics() {
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        tracker.process_swap(1000.0, true, 5.0, 100.0); // buy: 5 SOL in
        tracker.process_swap(1010.0, true, 3.0, 60.0); // buy: 3 SOL in
        tracker.process_swap(1020.0, false, 200.0, 8.0); // sell: 8 SOL out

        assert!(tracker.is_active());
        let m = tracker.metrics();
        assert_eq!(m.swap_count, 3);
        assert!(
            m.net_pressure.abs() < 0.01,
            "equal buy/sell volume -> ~0 pressure, got {}",
            m.net_pressure
        );
        assert!((m.buy_ratio - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn test_swap_tracker_buy_pressure() {
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        for i in 0..5 {
            tracker.process_swap(1000.0 + i as f64, true, 10.0, 200.0);
        }
        let m = tracker.metrics();
        assert!(m.net_pressure > 0.9, "all buys -> strong positive pressure");
        assert!((m.buy_ratio - 1.0).abs() < 1e-12);
    }

    #[test]
    fn test_swap_tracker_window_eviction() {
        let mut tracker = SwapPressureTracker::new(60.0, &default_config());
        tracker.process_swap(100.0, true, 5.0, 100.0);
        tracker.process_swap(110.0, true, 5.0, 100.0);
        tracker.process_swap(120.0, true, 5.0, 100.0);
        assert_eq!(tracker.metrics().swap_count, 3);

        tracker.process_swap(200.0, false, 100.0, 5.0);
        assert_eq!(
            tracker.metrics().swap_count,
            1,
            "old events should be evicted"
        );
        assert!(!tracker.is_active(), "only 1 event left, need >=3");
    }

    #[test]
    fn test_swap_tracker_intensity() {
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        for i in 0..10 {
            tracker.process_swap(1000.0 + i as f64 * 6.0, true, 1.0, 20.0);
        }
        let m = tracker.metrics();
        assert!(
            m.swap_intensity > 5.0,
            "10 swaps in 54s should be >5/min, got {}",
            m.swap_intensity
        );
    }

    #[test]
    fn test_swap_burst_detection() {
        // Clustered swaps should be detected as burst
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        tracker.process_swap(1000.0, true, 5.0, 100.0);
        tracker.process_swap(1000.5, true, 5.0, 100.0);
        tracker.process_swap(1001.0, false, 100.0, 5.0);
        let m = tracker.metrics();
        assert!(
            m.burst_ratio > 0.9,
            "all 3 swaps in 1s should be a burst, got {}",
            m.burst_ratio
        );

        // Spread-out swaps should not be a burst
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        tracker.process_swap(1000.0, true, 5.0, 100.0);
        tracker.process_swap(1010.0, true, 5.0, 100.0);
        tracker.process_swap(1020.0, false, 100.0, 5.0);
        let m = tracker.metrics();
        assert!(
            m.burst_ratio < 0.01,
            "spread-out swaps should have no burst, got {}",
            m.burst_ratio
        );
    }

    #[test]
    fn test_swap_weighted_pressure_decays() {
        let mut tracker = SwapPressureTracker::new(120.0, &default_config());
        tracker.process_swap(900.0, false, 100.0, 10.0); // old sell
        tracker.process_swap(1000.0, true, 10.0, 100.0); // recent buy
        let m = tracker.metrics();
        assert!(
            m.weighted_net_pressure > m.net_pressure,
            "recent buy should have more weight: weighted={}, raw={}",
            m.weighted_net_pressure,
            m.net_pressure
        );
    }
}
