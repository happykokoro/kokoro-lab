use std::collections::HashMap;
use std::sync::Mutex;

/// Simple per-symbol rate limiter. Prevents hammering APIs with repeated requests
/// for the same symbol within a cooldown window.
pub struct RateLimiter {
    /// Last fetch timestamp per symbol (Unix seconds).
    last_fetch: Mutex<HashMap<String, i64>>,
    /// Minimum seconds between fetches for the same symbol.
    cooldown_secs: i64,
}

impl RateLimiter {
    pub fn new(cooldown_secs: i64) -> Self {
        Self {
            last_fetch: Mutex::new(HashMap::new()),
            cooldown_secs,
        }
    }

    /// Returns true if a new fetch is allowed for this symbol.
    pub fn allow(&self, symbol: &str) -> bool {
        let now = chrono::Utc::now().timestamp();
        let mut map = self.last_fetch.lock().unwrap();
        let last = map.get(symbol).copied().unwrap_or(0);
        if now - last >= self.cooldown_secs {
            map.insert(symbol.to_string(), now);
            true
        } else {
            false
        }
    }

    /// Force-reset the rate limit for a symbol (useful in tests).
    #[cfg(test)]
    pub fn reset(&self, symbol: &str) {
        self.last_fetch.lock().unwrap().remove(symbol);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rate_limiter_allows_first_request() {
        let rl = RateLimiter::new(60);
        assert!(rl.allow("SOL"));
    }

    #[test]
    fn test_rate_limiter_blocks_repeated() {
        let rl = RateLimiter::new(60);
        assert!(rl.allow("SOL"));
        assert!(!rl.allow("SOL"));
    }

    #[test]
    fn test_rate_limiter_different_symbols() {
        let rl = RateLimiter::new(60);
        assert!(rl.allow("SOL"));
        assert!(rl.allow("BONK")); // different symbol — should be allowed
    }
}
