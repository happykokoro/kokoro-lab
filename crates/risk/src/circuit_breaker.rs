use dashmap::DashMap;

// ──────────────────────────────────────────────────────────────────
//  Per-factor circuit breaker
// ──────────────────────────────────────────────────────────────────

pub struct FactorCircuitBreaker {
    consecutive_losses: DashMap<String, u32>,
    threshold: u32,
}

impl FactorCircuitBreaker {
    pub fn new(threshold: u32) -> Self {
        Self {
            consecutive_losses: DashMap::new(),
            threshold,
        }
    }

    /// Record a signal outcome for a factor. Returns true if the factor
    /// is now tripped (consecutive losses >= threshold).
    pub fn record_outcome(&self, factor_name: &str, profitable: bool) -> bool {
        let mut entry = self
            .consecutive_losses
            .entry(factor_name.to_string())
            .or_insert(0);
        if profitable {
            *entry = 0;
            false
        } else {
            *entry += 1;
            *entry >= self.threshold
        }
    }

    /// Check if a factor's signals should be rejected.
    pub fn is_tripped(&self, factor_name: &str) -> bool {
        self.consecutive_losses
            .get(factor_name)
            .map(|v| *v >= self.threshold)
            .unwrap_or(false)
    }

    /// Reset the circuit breaker for a factor.
    pub fn reset(&self, factor_name: &str) {
        self.consecutive_losses.remove(factor_name);
    }

    /// Get current consecutive losses for a factor.
    pub fn consecutive_losses(&self, factor_name: &str) -> u32 {
        self.consecutive_losses
            .get(factor_name)
            .map(|v| *v)
            .unwrap_or(0)
    }
}
