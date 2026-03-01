use dashmap::DashMap;

use super::risk_manager::current_hour_ts;

pub(crate) struct RateLimiter {
    hourly_trades: DashMap<String, (u32, i64)>,
    global_hourly: tokio::sync::RwLock<(u32, i64)>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            hourly_trades: DashMap::new(),
            global_hourly: tokio::sync::RwLock::new((0, current_hour_ts())),
        }
    }

    pub async fn check_global(&self, limit: u32, regime_debug: &str) -> Result<(), String> {
        let mut global = self.global_hourly.write().await;
        let current_hour = current_hour_ts();
        if global.1 != current_hour {
            *global = (0, current_hour);
        }
        if global.0 >= limit {
            return Err(format!(
                "global rate limit reached ({}/{}/hr, regime={})",
                global.0, limit, regime_debug
            ));
        }
        global.0 += 1;
        Ok(())
    }

    pub fn check_per_token(&self, token_mint: &str) -> Result<(), String> {
        if let Some(mut entry) = self.hourly_trades.get_mut(token_mint) {
            let (count, hour_start) = entry.value_mut();
            let current_hour = current_hour_ts();
            if *hour_start != current_hour {
                *count = 0;
                *hour_start = current_hour;
            }
            if *count >= 3 {
                return Err(format!(
                    "per-token rate limit for {} (3/hr)",
                    &token_mint[..token_mint.len().min(8)]
                ));
            }
            *count += 1;
        } else {
            self.hourly_trades
                .insert(token_mint.to_string(), (1, current_hour_ts()));
        }
        Ok(())
    }
}
