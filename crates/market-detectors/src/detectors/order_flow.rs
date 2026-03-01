use crate::config::OrderFlowConfig;
use crate::types::OrderFlowState;
use dsp_filters::Ema;
use std::collections::VecDeque;

pub struct FlowEvent {
    pub timestamp: f64,
    pub is_buy: bool,
    pub volume: f64,
}

pub struct OrderFlowIndicator {
    events: VecDeque<FlowEvent>,
    cumulative_ofi: f64,
    ofi_history: VecDeque<f64>,
    flow_momentum: f64,
    momentum_ema: Ema,
    config: OrderFlowConfig,
}

impl OrderFlowIndicator {
    pub fn new(config: &OrderFlowConfig) -> Self {
        Self {
            events: VecDeque::new(),
            cumulative_ofi: 0.0,
            ofi_history: VecDeque::new(),
            flow_momentum: 0.0,
            momentum_ema: Ema::from_alpha(config.momentum_ema_alpha),
            config: config.clone(),
        }
    }

    pub fn process_trade(&mut self, timestamp: f64, is_buy: bool, volume: f64) {
        // Update cumulative OFI
        let signed_vol = if is_buy { volume } else { -volume };
        self.cumulative_ofi += signed_vol;

        self.events.push_back(FlowEvent {
            timestamp,
            is_buy,
            volume,
        });

        // Evict old events beyond window
        while self.events.len() > self.config.max_events {
            let old = self.events.pop_front().unwrap();
            let old_signed = if old.is_buy { old.volume } else { -old.volume };
            self.cumulative_ofi -= old_signed;
        }

        // Record OFI snapshot for momentum calculation
        self.ofi_history.push_back(self.cumulative_ofi);
        while self.ofi_history.len() > self.config.max_events {
            self.ofi_history.pop_front();
        }

        // Compute flow momentum: ΔOFI over last N ticks
        let mw = self.config.momentum_window;
        if self.ofi_history.len() > mw {
            let old_ofi = self.ofi_history[self.ofi_history.len() - 1 - mw];
            self.flow_momentum = (self.cumulative_ofi - old_ofi) / mw as f64;
        } else if self.ofi_history.len() > 1 {
            let old_ofi = self.ofi_history[0];
            self.flow_momentum =
                (self.cumulative_ofi - old_ofi) / (self.ofi_history.len() - 1) as f64;
        }

        // EMA smooth momentum
        self.momentum_ema.update(self.flow_momentum);
    }

    pub fn state(&self) -> OrderFlowState {
        let n = self.events.len();
        let (buy_vol, total_vol) = self.events.iter().fold((0.0, 0.0), |(bv, tv), e| {
            if e.is_buy {
                (bv + e.volume, tv + e.volume)
            } else {
                (bv, tv + e.volume)
            }
        });
        let buy_volume_ratio = if total_vol > 1e-12 {
            buy_vol / total_vol
        } else {
            0.5
        };

        let intensity = if n >= 2 {
            let first_ts = self.events.front().unwrap().timestamp;
            let last_ts = self.events.back().unwrap().timestamp;
            let span_mins = ((last_ts - first_ts) / 60.0).max(1.0 / 60.0);
            n as f64 / span_mins
        } else {
            0.0
        };

        OrderFlowState {
            cumulative_ofi: self.cumulative_ofi,
            flow_momentum: self.flow_momentum,
            flow_momentum_ema: self.momentum_ema.value,
            buy_volume_ratio,
            event_count: n,
            intensity,
        }
    }

    pub fn is_active(&self) -> bool {
        self.events.len() >= self.config.min_events_active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> OrderFlowConfig {
        OrderFlowConfig::default()
    }

    #[test]
    fn test_pressure_direction() {
        // Buy pressure
        let mut ofi = OrderFlowIndicator::new(&default_config());
        for i in 0..10 {
            ofi.process_trade(1000.0 + i as f64, true, 5.0);
        }
        assert!(ofi.is_active());
        let s = ofi.state();
        assert!(
            s.cumulative_ofi > 0.0,
            "all buys should produce positive OFI"
        );
        assert!((s.buy_volume_ratio - 1.0).abs() < 1e-12, "all buys");
        assert!(s.flow_momentum > 0.0, "positive momentum from buys");
        assert!(s.flow_momentum_ema > 0.0);

        // Sell pressure
        let mut ofi = OrderFlowIndicator::new(&default_config());
        for i in 0..10 {
            ofi.process_trade(1000.0 + i as f64, false, 5.0);
        }
        let s = ofi.state();
        assert!(
            s.cumulative_ofi < 0.0,
            "all sells should produce negative OFI"
        );
        assert!(s.buy_volume_ratio < 0.01);
    }

    #[test]
    fn test_balanced_flow() {
        let mut ofi = OrderFlowIndicator::new(&default_config());
        for i in 0..10 {
            ofi.process_trade(1000.0 + i as f64 * 2.0, true, 5.0);
            ofi.process_trade(1001.0 + i as f64 * 2.0, false, 5.0);
        }
        let s = ofi.state();
        assert!(
            s.cumulative_ofi.abs() < 1e-12,
            "balanced should be near zero"
        );
        assert!((s.buy_volume_ratio - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_window_eviction() {
        let config = OrderFlowConfig {
            max_events: 5,
            ..default_config()
        };
        let mut ofi = OrderFlowIndicator::new(&config);
        // Add 5 buys of 10 SOL each
        for i in 0..5 {
            ofi.process_trade(1000.0 + i as f64, true, 10.0);
        }
        assert!((ofi.state().cumulative_ofi - 50.0).abs() < 1e-12);

        // Add 1 more buy — should evict oldest
        ofi.process_trade(1005.0, true, 10.0);
        assert_eq!(ofi.state().event_count, 5);
        assert!(
            (ofi.state().cumulative_ofi - 50.0).abs() < 1e-12,
            "evicted and added same volume"
        );
    }

    #[test]
    fn test_momentum_direction_change() {
        let mut ofi = OrderFlowIndicator::new(&OrderFlowConfig {
            momentum_window: 5,
            momentum_ema_alpha: 0.5,
            ..default_config()
        });
        // 10 buys
        for i in 0..10 {
            ofi.process_trade(1000.0 + i as f64, true, 5.0);
        }
        let mom_after_buys = ofi.state().flow_momentum_ema;
        assert!(mom_after_buys > 0.0);

        // 10 sells
        for i in 0..10 {
            ofi.process_trade(1010.0 + i as f64, false, 5.0);
        }
        let mom_after_sells = ofi.state().flow_momentum_ema;
        assert!(
            mom_after_sells < mom_after_buys,
            "sells should reduce momentum"
        );
    }

    #[test]
    fn test_intensity() {
        let mut ofi = OrderFlowIndicator::new(&default_config());
        // 10 swaps in 60 seconds = 10/min
        for i in 0..10 {
            ofi.process_trade(1000.0 + i as f64 * 6.0, true, 1.0);
        }
        let s = ofi.state();
        assert!(
            s.intensity > 5.0,
            "10 swaps in 54s should be >5/min, got {}",
            s.intensity
        );
    }
}
