use std::sync::atomic::{AtomicU64, Ordering};
use tracing::info;

use dashmap::DashMap;
use shared_types::types::{SystemMetricsSnapshot, WalletMetricsData};

// ══════════════════════════════════════════════════════════════════
//  Metrics Store (migrated from position-tracker/src/metrics.rs)
// ══════════════════════════════════════════════════════════════════

pub struct SystemMetrics {
    pub total_events_received: AtomicU64,
    pub total_swaps_detected: AtomicU64,
    pub total_signals_generated: AtomicU64,
    pub total_signals_approved: AtomicU64,
    pub total_signals_rejected: AtomicU64,
    pub total_signals_expired: AtomicU64,
    pub total_trades_executed: AtomicU64,
    pub total_parse_errors: AtomicU64,
}

impl SystemMetrics {
    pub fn new() -> Self {
        Self {
            total_events_received: AtomicU64::new(0),
            total_swaps_detected: AtomicU64::new(0),
            total_signals_generated: AtomicU64::new(0),
            total_signals_approved: AtomicU64::new(0),
            total_signals_rejected: AtomicU64::new(0),
            total_signals_expired: AtomicU64::new(0),
            total_trades_executed: AtomicU64::new(0),
            total_parse_errors: AtomicU64::new(0),
        }
    }

    pub fn snapshot(&self) -> SystemMetricsSnapshot {
        SystemMetricsSnapshot {
            total_events_received: self.total_events_received.load(Ordering::Relaxed),
            total_swaps_detected: self.total_swaps_detected.load(Ordering::Relaxed),
            total_signals_generated: self.total_signals_generated.load(Ordering::Relaxed),
            total_signals_approved: self.total_signals_approved.load(Ordering::Relaxed),
            total_signals_rejected: self.total_signals_rejected.load(Ordering::Relaxed),
            total_signals_expired: self.total_signals_expired.load(Ordering::Relaxed),
            total_trades_executed: self.total_trades_executed.load(Ordering::Relaxed),
            total_parse_errors: self.total_parse_errors.load(Ordering::Relaxed),
        }
    }
}

impl Default for SystemMetrics {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MetricsStore {
    pub system: SystemMetrics,
    pub per_wallet: DashMap<String, WalletMetricsData>,
}

impl MetricsStore {
    pub fn new() -> Self {
        Self {
            system: SystemMetrics::new(),
            per_wallet: DashMap::new(),
        }
    }

    pub fn inc_events(&self) {
        self.system
            .total_events_received
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_swaps(&self) {
        self.system
            .total_swaps_detected
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_signals(&self) {
        self.system
            .total_signals_generated
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_approved(&self) {
        self.system
            .total_signals_approved
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_rejected(&self) {
        self.system
            .total_signals_rejected
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_executed(&self) {
        self.system
            .total_trades_executed
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_parse_errors(&self) {
        self.system
            .total_parse_errors
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_signal(
        &self,
        wallet_address: &str,
        wallet_nickname: &str,
        is_buy: bool,
        confidence: f64,
    ) {
        let mut entry = self
            .per_wallet
            .entry(wallet_address.to_string())
            .or_insert_with(|| WalletMetricsData {
                address: wallet_address.to_string(),
                nickname: wallet_nickname.to_string(),
                total_signals: 0,
                buy_signals: 0,
                sell_signals: 0,
                signals_approved: 0,
                signals_rejected: 0,
                trades_executed: 0,
                profitable_trades: 0,
                total_pnl_sol: 0.0,
                win_rate: 0.0,
                avg_confidence: 0.0,
                last_signal_at: None,
            });

        let m = entry.value_mut();
        m.total_signals += 1;
        if is_buy {
            m.buy_signals += 1;
        } else {
            m.sell_signals += 1;
        }
        let n = m.total_signals as f64;
        m.avg_confidence = m.avg_confidence * ((n - 1.0) / n) + confidence / n;
        m.last_signal_at = Some(chrono::Utc::now().timestamp());
    }

    pub fn record_approval(&self, wallet_address: &str) {
        if let Some(mut m) = self.per_wallet.get_mut(wallet_address) {
            m.signals_approved += 1;
        }
    }

    pub fn record_rejection(&self, wallet_address: &str) {
        if let Some(mut m) = self.per_wallet.get_mut(wallet_address) {
            m.signals_rejected += 1;
        }
    }

    pub fn system_snapshot(&self) -> SystemMetricsSnapshot {
        self.system.snapshot()
    }

    pub fn wallet_leaderboard(&self) -> Vec<WalletMetricsData> {
        let mut wallets: Vec<WalletMetricsData> = self
            .per_wallet
            .iter()
            .map(|entry| entry.value().clone())
            .collect();

        wallets.sort_by(|a, b| {
            b.win_rate
                .partial_cmp(&a.win_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        wallets
    }

    pub fn log_summary(&self) {
        let snap = self.system.snapshot();
        info!(
            "METRICS: approved={} rejected={} executed={} errors={}",
            snap.total_signals_approved,
            snap.total_signals_rejected,
            snap.total_trades_executed,
            snap.total_parse_errors,
        );
    }
}

impl Default for MetricsStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_metrics_store_counters() {
        let metrics = MetricsStore::new();
        metrics.inc_events();
        metrics.inc_events();
        metrics.inc_swaps();
        metrics.inc_signals();
        metrics.inc_approved();
        metrics.inc_rejected();
        metrics.inc_executed();
        metrics.inc_parse_errors();

        let snap = metrics.system_snapshot();
        assert_eq!(snap.total_events_received, 2);
        assert_eq!(snap.total_swaps_detected, 1);
        assert_eq!(snap.total_signals_generated, 1);
        assert_eq!(snap.total_signals_approved, 1);
        assert_eq!(snap.total_signals_rejected, 1);
        assert_eq!(snap.total_trades_executed, 1);
        assert_eq!(snap.total_parse_errors, 1);
    }

    #[test]
    fn test_wallet_metrics_recording() {
        let metrics = MetricsStore::new();
        metrics.record_signal("wallet1", "Alice", true, 0.85);
        metrics.record_signal("wallet1", "Alice", false, 0.75);
        metrics.record_approval("wallet1");

        let leaderboard = metrics.wallet_leaderboard();
        assert_eq!(leaderboard.len(), 1);
        let w = &leaderboard[0];
        assert_eq!(w.total_signals, 2);
        assert_eq!(w.buy_signals, 1);
        assert_eq!(w.sell_signals, 1);
        assert_eq!(w.signals_approved, 1);
    }
}
