use dashmap::DashMap;
use factor_core::AlphaSignal;

/// Thread-safe store for active alpha signals, keyed by (factor_name, token_mint).
///
/// Shared between Lab and Engine so both can use the same signal storage
/// pattern without duplicating the DashMap logic.
#[derive(Default)]
pub struct SignalStore {
    signals: DashMap<(String, String), AlphaSignal>,
}

impl SignalStore {
    pub fn new() -> Self {
        Self {
            signals: DashMap::new(),
        }
    }

    /// Insert or update a signal for a given (factor, token) pair.
    pub fn upsert(&self, signal: &AlphaSignal) {
        let key = (signal.factor_name.clone(), signal.token_mint.clone());
        self.signals.insert(key, signal.clone());
    }

    /// Collect all active (non-expired) signals for a given token.
    pub fn signals_for_token(&self, token_mint: &str) -> Vec<AlphaSignal> {
        self.signals
            .iter()
            .filter(|entry| entry.key().1 == token_mint && !entry.value().is_expired())
            .map(|entry| entry.value().clone())
            .collect()
    }

    /// Iterate over all entries (for gRPC, API, etc.).
    pub fn iter(&self) -> dashmap::iter::Iter<'_, (String, String), AlphaSignal> {
        self.signals.iter()
    }

    /// Number of stored signals.
    pub fn len(&self) -> usize {
        self.signals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.signals.is_empty()
    }

    /// Remove all signals.
    pub fn clear(&self) {
        self.signals.clear();
    }

    /// Direct access to the underlying DashMap (for backward-compatible migration).
    pub fn inner(&self) -> &DashMap<(String, String), AlphaSignal> {
        &self.signals
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factor_core::{AlphaSignal, Direction};

    fn make_signal(factor: &str, token: &str, confidence: f64) -> AlphaSignal {
        AlphaSignal::new(factor, token, Direction::Buy, confidence, 60)
    }

    #[test]
    fn test_upsert_and_retrieve() {
        let store = SignalStore::new();
        let sig = make_signal("trend", "SOL", 0.8);
        store.upsert(&sig);

        let signals = store.signals_for_token("SOL");
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].factor_name, "trend");
    }

    #[test]
    fn test_multiple_factors_same_token() {
        let store = SignalStore::new();
        store.upsert(&make_signal("trend", "SOL", 0.8));
        store.upsert(&make_signal("flow", "SOL", 0.6));
        store.upsert(&make_signal("trend", "BTC", 0.5));

        let sol_signals = store.signals_for_token("SOL");
        assert_eq!(sol_signals.len(), 2);

        let btc_signals = store.signals_for_token("BTC");
        assert_eq!(btc_signals.len(), 1);
    }

    #[test]
    fn test_upsert_overwrites() {
        let store = SignalStore::new();
        store.upsert(&make_signal("trend", "SOL", 0.5));
        store.upsert(&make_signal("trend", "SOL", 0.9));

        let signals = store.signals_for_token("SOL");
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].confidence, 0.9);
    }

    #[test]
    fn test_len_and_clear() {
        let store = SignalStore::new();
        assert!(store.is_empty());

        store.upsert(&make_signal("trend", "SOL", 0.8));
        store.upsert(&make_signal("flow", "SOL", 0.6));
        assert_eq!(store.len(), 2);

        store.clear();
        assert!(store.is_empty());
    }
}
