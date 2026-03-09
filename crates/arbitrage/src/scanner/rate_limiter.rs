use dashmap::DashMap;
use std::time::{Duration, Instant};

pub struct AdaptiveRateLimiter {
    /// dex_name -> (last_request_time, current_interval_ms)
    state: DashMap<String, (Instant, u64)>,
    base_interval_ms: u64,
    max_interval_ms: u64,
}

impl AdaptiveRateLimiter {
    pub fn new(base_interval_ms: u64, max_interval_ms: u64) -> Self {
        Self {
            state: DashMap::new(),
            base_interval_ms,
            max_interval_ms,
        }
    }

    pub fn check_and_update(&self, dex: &str) -> bool {
        let now = Instant::now();

        let mut entry = self.state.entry(dex.to_string()).or_insert_with(|| {
            (
                now - Duration::from_millis(self.base_interval_ms),
                self.base_interval_ms,
            )
        });

        let (last_time, interval_ms) = entry.value_mut();
        let required_gap = Duration::from_millis(*interval_ms);

        if now.duration_since(*last_time) >= required_gap {
            *last_time = now;
            true
        } else {
            false
        }
    }

    pub fn record_success(&self, dex: &str) {
        if let Some(mut entry) = self.state.get_mut(dex) {
            let (_, interval_ms) = entry.value_mut();
            let halved = *interval_ms / 2;
            *interval_ms = halved.max(self.base_interval_ms);
        }
    }

    pub fn record_error(&self, dex: &str) {
        if let Some(mut entry) = self.state.get_mut(dex) {
            let (_, interval_ms) = entry.value_mut();
            let doubled = interval_ms.saturating_mul(2);
            *interval_ms = doubled.min(self.max_interval_ms);
        } else {
            self.state.insert(
                dex.to_string(),
                (
                    Instant::now(),
                    (self.base_interval_ms * 2).min(self.max_interval_ms),
                ),
            );
        }
    }

    pub fn wait_duration(&self, dex: &str) -> Option<Duration> {
        let entry = self.state.get(dex)?;
        let (last_time, interval_ms) = entry.value();
        let required_gap = Duration::from_millis(*interval_ms);
        let elapsed = Instant::now().duration_since(*last_time);

        if elapsed >= required_gap {
            None
        } else {
            Some(required_gap - elapsed)
        }
    }
}
