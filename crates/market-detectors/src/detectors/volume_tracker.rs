use crate::config::VolumeConfig;
use dsp_filters::Ema;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub struct OhlcvTick {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub taker_buy_volume: f64,
    pub trade_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeState {
    pub volume_ema: f64,
    pub relative_volume: f64,
    pub volume_trend: f64,
    pub buy_pressure_ratio: f64,
    pub gk_volatility: f64,
    pub active: bool,
    pub tick_count: usize,
}

pub struct VolumeTracker {
    volume_ema: Ema,
    prev_volume_ema: f64,
    ohlc_window: VecDeque<(f64, f64, f64, f64)>, // (O, H, L, C)
    max_window: usize,
    tick_count: usize,
    current_volume: f64,
    current_buy_ratio: f64,
    config: VolumeConfig,
}

impl VolumeTracker {
    pub fn new(ema_window: usize, config: &VolumeConfig) -> Self {
        Self {
            volume_ema: Ema::new(ema_window),
            prev_volume_ema: 0.0,
            ohlc_window: VecDeque::new(),
            max_window: config.max_ohlc_window,
            tick_count: 0,
            current_volume: 0.0,
            current_buy_ratio: 0.5,
            config: config.clone(),
        }
    }

    pub fn process_tick(&mut self, tick: &OhlcvTick) {
        self.current_volume = tick.volume;
        self.current_buy_ratio = if tick.volume > 1e-12 {
            (tick.taker_buy_volume / tick.volume).clamp(0.0, 1.0)
        } else {
            0.5
        };

        // Volume EMA
        self.prev_volume_ema = self.volume_ema.value;
        self.volume_ema.update(tick.volume);

        // Store OHLC for Garman-Klass
        self.ohlc_window
            .push_back((tick.open, tick.high, tick.low, tick.close));
        if self.ohlc_window.len() > self.max_window {
            self.ohlc_window.pop_front();
        }

        self.tick_count += 1;
    }

    /// Garman-Klass volatility estimator from OHLC data.
    /// GK = sqrt(mean(0.5 * ln(H/L)^2 - (2*ln2 - 1) * ln(C/O)^2))
    /// 5-8x more efficient than close-to-close volatility.
    pub fn garman_klass_volatility(&self, window: usize) -> f64 {
        let n = self.ohlc_window.len();
        let effective = window.min(n);
        if effective < 2 {
            return self.config.fallback_volatility;
        }
        let start = n - effective;
        let ln2 = std::f64::consts::LN_2;
        let coeff = 2.0 * ln2 - 1.0;

        let mut sum = 0.0;
        let mut count = 0;
        for i in start..n {
            let (o, h, l, c) = self.ohlc_window[i];
            if o <= 0.0 || h <= 0.0 || l <= 0.0 || c <= 0.0 {
                continue;
            }
            let hl = (h / l).ln();
            let co = (c / o).ln();
            sum += 0.5 * hl * hl - coeff * co * co;
            count += 1;
        }
        if count == 0 {
            return self.config.fallback_volatility;
        }
        let mean = sum / count as f64;
        mean.max(0.0).sqrt().max(self.config.min_volatility)
    }

    /// Confidence modifier based on volume dynamics and velocity.
    /// High volume + strong velocity -> confirm (boost)
    /// Low volume + strong velocity -> suspect (penalty)
    /// Otherwise -> neutral (1.0)
    pub fn velocity_confidence_modifier(&self, velocity_ema: f64) -> f64 {
        if self.tick_count < 5 {
            return 1.0;
        }
        let relative_volume = self.relative_volume();
        let strong_velocity = velocity_ema.abs() > 1e-6;

        if relative_volume > self.config.high_volume_threshold && strong_velocity {
            self.config.high_volume_boost
        } else if relative_volume < self.config.low_volume_threshold && strong_velocity {
            self.config.low_volume_penalty
        } else {
            1.0
        }
    }

    pub fn state(&self) -> VolumeState {
        VolumeState {
            volume_ema: self.volume_ema.value,
            relative_volume: self.relative_volume(),
            volume_trend: self.volume_trend(),
            buy_pressure_ratio: self.current_buy_ratio,
            gk_volatility: self.garman_klass_volatility(self.config.gk_window),
            active: self.tick_count >= 5,
            tick_count: self.tick_count,
        }
    }

    fn relative_volume(&self) -> f64 {
        if self.volume_ema.value > 1e-12 {
            self.current_volume / self.volume_ema.value
        } else {
            1.0
        }
    }

    fn volume_trend(&self) -> f64 {
        if self.tick_count < 2 {
            return 0.0;
        }
        self.volume_ema.value - self.prev_volume_ema
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> VolumeConfig {
        VolumeConfig::default()
    }

    fn make_ohlcv(open: f64, high: f64, low: f64, close: f64, volume: f64) -> OhlcvTick {
        OhlcvTick {
            open,
            high,
            low,
            close,
            volume,
            taker_buy_volume: volume * 0.55,
            trade_count: 100,
        }
    }

    #[test]
    fn test_volume_tracker_ema() {
        let mut tracker = VolumeTracker::new(5, &default_config());
        for _ in 0..20 {
            tracker.process_tick(&make_ohlcv(100.0, 101.0, 99.0, 100.5, 1000.0));
        }
        assert!(
            (tracker.state().volume_ema - 1000.0).abs() < 1.0,
            "EMA should converge to constant volume, got {}",
            tracker.state().volume_ema
        );
    }

    #[test]
    fn test_garman_klass_known_values() {
        let mut tracker = VolumeTracker::new(20, &default_config());
        for _ in 0..5 {
            tracker.process_tick(&make_ohlcv(100.0, 105.0, 95.0, 102.0, 1000.0));
        }
        let gk = tracker.garman_klass_volatility(5);
        assert!(
            gk > 0.05 && gk < 0.10,
            "GK volatility for H/L=105/95, C/O=102/100 should be ~0.07, got {}",
            gk
        );
    }

    #[test]
    fn test_volume_confidence_modifier() {
        // High volume + strong velocity should boost confidence
        let mut tracker = VolumeTracker::new(20, &default_config());
        for _ in 0..20 {
            tracker.process_tick(&make_ohlcv(100.0, 101.0, 99.0, 100.0, 100.0));
        }
        tracker.process_tick(&make_ohlcv(100.0, 101.0, 99.0, 100.0, 200.0));
        let modifier = tracker.velocity_confidence_modifier(0.001);
        assert!(
            modifier > 1.0,
            "high volume + strong velocity should boost confidence, got {}",
            modifier
        );

        // Low volume + strong velocity should penalize confidence
        let mut tracker = VolumeTracker::new(20, &default_config());
        for _ in 0..20 {
            tracker.process_tick(&make_ohlcv(100.0, 101.0, 99.0, 100.0, 1000.0));
        }
        tracker.process_tick(&make_ohlcv(100.0, 101.0, 99.0, 100.0, 100.0));
        let modifier = tracker.velocity_confidence_modifier(0.001);
        assert!(
            modifier < 1.0,
            "low volume + strong velocity should penalize confidence, got {}",
            modifier
        );
    }
}
