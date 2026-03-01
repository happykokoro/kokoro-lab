use crate::config::WhaleConfig;
use crate::types::{WhaleSignal, WhaleState};
use std::collections::VecDeque;

pub struct WhaleDetector {
    trade_sizes: VecDeque<f64>,
    active_whale_signals: VecDeque<WhaleSignal>,
    config: WhaleConfig,
}

impl WhaleDetector {
    pub fn new(config: &WhaleConfig) -> Self {
        Self {
            trade_sizes: VecDeque::new(),
            active_whale_signals: VecDeque::new(),
            config: config.clone(),
        }
    }

    pub fn process_trade(&mut self, timestamp: f64, is_buy: bool, volume: f64) {
        // Add to rolling window of trade sizes
        self.trade_sizes.push_back(volume);
        while self.trade_sizes.len() > self.config.rolling_window {
            self.trade_sizes.pop_front();
        }

        // Expire old whale signals
        self.expire_signals(timestamp);

        // Need enough history to compute statistics
        if self.trade_sizes.len() < 10 {
            return;
        }

        let (median, std) = self.compute_median_std();

        // Check if this trade qualifies as a whale
        let threshold =
            (median + self.config.size_threshold_sigma * std).max(self.config.min_volume);
        if volume >= threshold && volume >= self.config.min_volume {
            let sigma_above = if std > 1e-12 {
                (volume - median) / std
            } else {
                self.config.size_threshold_sigma
            };
            let strength = (sigma_above / (self.config.size_threshold_sigma * 2.0)).min(1.0);

            self.active_whale_signals.push_back(WhaleSignal {
                timestamp,
                is_buy,
                volume,
                sigma_above_median: sigma_above,
                strength,
            });

            // Bound memory
            while self.active_whale_signals.len() > self.config.max_signals {
                self.active_whale_signals.pop_front();
            }
        }
    }

    fn expire_signals(&mut self, now: f64) {
        let cutoff = now - self.config.decay_secs;
        while let Some(front) = self.active_whale_signals.front() {
            if front.timestamp < cutoff {
                self.active_whale_signals.pop_front();
            } else {
                break;
            }
        }
    }

    fn compute_median_std(&self) -> (f64, f64) {
        let mut sorted: Vec<f64> = self.trade_sizes.iter().copied().collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let n = sorted.len();
        let median = if n.is_multiple_of(2) {
            (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
        } else {
            sorted[n / 2]
        };

        let mean = sorted.iter().sum::<f64>() / n as f64;
        let variance = sorted.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64;
        let std = variance.sqrt();

        (median, std)
    }

    pub fn state(&self) -> WhaleState {
        self.state_at(f64::MAX)
    }

    pub fn state_at(&self, now: f64) -> WhaleState {
        let mut net_pressure = 0.0;
        let mut largest: Option<WhaleSignal> = None;

        for sig in &self.active_whale_signals {
            // Exponential decay
            let age = (now - sig.timestamp).max(0.0);
            let decay = (-age / self.config.decay_secs.max(1.0)).exp();
            let signed_vol = if sig.is_buy { sig.volume } else { -sig.volume };
            net_pressure += signed_vol * decay;

            match &largest {
                Some(l) if sig.volume > l.volume => largest = Some(sig.clone()),
                None => largest = Some(sig.clone()),
                _ => {}
            }
        }

        WhaleState {
            active_signals: self.active_whale_signals.iter().cloned().collect(),
            net_whale_pressure: net_pressure,
            whale_count_recent: self.active_whale_signals.len(),
            largest_recent: largest,
        }
    }

    pub fn has_active_signals(&self) -> bool {
        !self.active_whale_signals.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> WhaleConfig {
        WhaleConfig::default()
    }

    #[test]
    fn test_no_whale_on_small_trades() {
        let mut wd = WhaleDetector::new(&default_config());
        // Feed many small trades
        for i in 0..50 {
            wd.process_trade(1000.0 + i as f64, true, 1.0);
        }
        assert!(
            !wd.has_active_signals(),
            "1 SOL trades should not be whales"
        );
    }

    #[test]
    fn test_whale_detected_on_large_trade() {
        let mut wd = WhaleDetector::new(&WhaleConfig {
            min_volume: 5.0,
            size_threshold_sigma: 2.0,
            ..default_config()
        });
        // Build up a baseline of small trades
        for i in 0..30 {
            wd.process_trade(1000.0 + i as f64, true, 2.0);
        }
        assert!(!wd.has_active_signals());

        // Large trade: should be detected as whale
        wd.process_trade(1030.0, true, 100.0);
        assert!(wd.has_active_signals(), "100 SOL should be whale");
        let s = wd.state_at(1030.0);
        assert_eq!(s.whale_count_recent, 1);
        assert!(s.net_whale_pressure > 0.0);
        assert!(s.largest_recent.unwrap().volume > 50.0);
    }

    #[test]
    fn test_whale_signal_expires() {
        let mut wd = WhaleDetector::new(&WhaleConfig {
            decay_secs: 60.0,
            min_volume: 5.0,
            size_threshold_sigma: 2.0,
            ..default_config()
        });
        for i in 0..30 {
            wd.process_trade(1000.0 + i as f64, true, 2.0);
        }
        wd.process_trade(1030.0, true, 100.0);
        assert!(wd.has_active_signals());

        // Process a trade well after decay_secs
        wd.process_trade(1200.0, true, 2.0);
        assert!(
            !wd.has_active_signals(),
            "whale should have expired after 170s > 60s decay"
        );
    }

    #[test]
    fn test_whale_pressure_direction() {
        let mut wd = WhaleDetector::new(&WhaleConfig {
            min_volume: 5.0,
            size_threshold_sigma: 2.0,
            ..default_config()
        });
        for i in 0..30 {
            wd.process_trade(1000.0 + i as f64, true, 2.0);
        }
        // Buy whale
        wd.process_trade(1030.0, true, 100.0);
        let s1 = wd.state_at(1030.0);
        assert!(s1.net_whale_pressure > 0.0, "buy whale = positive pressure");

        // Sell whale
        wd.process_trade(1031.0, false, 200.0);
        let s2 = wd.state_at(1031.0);
        assert!(
            s2.net_whale_pressure < s1.net_whale_pressure,
            "sell whale should reduce pressure"
        );
    }

    #[test]
    fn test_min_volume_floor() {
        let mut wd = WhaleDetector::new(&WhaleConfig {
            min_volume: 50.0,
            size_threshold_sigma: 1.0,
            ..default_config()
        });
        // All trades 10 SOL — statistically large but below min_volume
        for i in 0..30 {
            wd.process_trade(1000.0 + i as f64, true, 10.0);
        }
        // 20 SOL is statistically large vs 10 SOL mean, but below 50 SOL floor
        wd.process_trade(1030.0, true, 20.0);
        assert!(!wd.has_active_signals(), "20 SOL below 50 SOL floor");
    }

    #[test]
    fn test_max_signals_bounded() {
        let mut wd = WhaleDetector::new(&WhaleConfig {
            max_signals: 3,
            min_volume: 5.0,
            size_threshold_sigma: 1.0,
            ..default_config()
        });
        for i in 0..30 {
            wd.process_trade(1000.0 + i as f64, true, 1.0);
        }
        // Create 5 whale signals
        for i in 0..5 {
            wd.process_trade(1030.0 + i as f64, true, 100.0);
        }
        assert!(
            wd.state().whale_count_recent <= 3,
            "should be bounded at max_signals=3"
        );
    }
}
