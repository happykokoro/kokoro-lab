use crate::types::{SmartMoneyAction, SmartMoneySignal, Transaction, TxType, WalletProfile};

/// Tracks historically profitable wallets and generates signals from their activity.
pub struct SmartMoneyTracker {
    /// Minimum win rate to classify a wallet as "smart money"
    min_win_rate: f64,
    /// Minimum trade count before a wallet qualifies
    min_trades: u32,
    /// Minimum trade value to generate a signal
    min_signal_usd: f64,
}

impl SmartMoneyTracker {
    pub fn new(min_win_rate: f64, min_trades: u32, min_signal_usd: f64) -> Self {
        Self {
            min_win_rate,
            min_trades,
            min_signal_usd,
        }
    }

    /// Identify which wallets qualify as "smart money" from profiles.
    pub fn qualify_wallets<'a>(&self, profiles: &'a [WalletProfile]) -> Vec<&'a WalletProfile> {
        profiles
            .iter()
            .filter(|p| p.win_rate >= self.min_win_rate && p.trade_count >= self.min_trades)
            .collect()
    }

    /// Generate smart money signals from transactions by qualified wallets.
    pub fn generate_signals(
        &self,
        txs: &[Transaction],
        smart_wallets: &[&WalletProfile],
    ) -> Vec<SmartMoneySignal> {
        let wallet_set: std::collections::HashMap<&str, &WalletProfile> = smart_wallets
            .iter()
            .map(|w| (w.address.as_str(), *w))
            .collect();

        txs.iter()
            .filter(|tx| tx.value_usd >= self.min_signal_usd)
            .filter_map(|tx| {
                let profile = wallet_set.get(tx.from.as_str())?;

                let action = match tx.tx_type {
                    TxType::Swap => {
                        // Large swap = new position or exit
                        if tx.value_usd > profile.avg_trade_size_usd * 2.0 {
                            SmartMoneyAction::NewPosition
                        } else {
                            SmartMoneyAction::Accumulating
                        }
                    }
                    TxType::RemoveLiquidity => SmartMoneyAction::ExitPosition,
                    TxType::Unstake => SmartMoneyAction::Distributing,
                    _ => SmartMoneyAction::Accumulating,
                };

                // Confidence based on wallet's track record
                let confidence = (profile.win_rate * 0.6
                    + (profile.trade_count as f64 / 100.0).min(1.0) * 0.4)
                    .min(1.0);

                Some(SmartMoneySignal {
                    wallet: tx.from.clone(),
                    token_mint: tx.token_mint.clone(),
                    token_symbol: String::new(),
                    action,
                    amount_usd: tx.value_usd,
                    wallet_win_rate: profile.win_rate,
                    confidence,
                    timestamp: tx.timestamp,
                })
            })
            .collect()
    }
}

impl Default for SmartMoneyTracker {
    fn default() -> Self {
        Self::new(0.6, 20, 10_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_profile(addr: &str, win_rate: f64, trades: u32) -> WalletProfile {
        WalletProfile {
            address: addr.into(),
            label: None,
            tags: vec![],
            total_volume_usd: 1_000_000.0,
            trade_count: trades,
            win_rate,
            avg_trade_size_usd: 10_000.0,
            first_seen: 0,
            last_active: 1000,
            net_pnl_usd: 50_000.0,
            top_tokens: vec!["SOL".into()],
        }
    }

    fn make_tx(from: &str, value: f64, tx_type: TxType) -> Transaction {
        Transaction {
            signature: "sig1".into(),
            from: from.into(),
            to: "dest".into(),
            token_mint: "SOL".into(),
            amount: value / 100.0,
            value_usd: value,
            tx_type,
            timestamp: 1000,
        }
    }

    #[test]
    fn qualifies_profitable_wallets() {
        let tracker = SmartMoneyTracker::default();
        let profiles = vec![
            make_profile("smart1", 0.75, 50),
            make_profile("avg1", 0.45, 30),
            make_profile("new1", 0.80, 5), // too few trades
        ];
        let qualified = tracker.qualify_wallets(&profiles);
        assert_eq!(qualified.len(), 1);
        assert_eq!(qualified[0].address, "smart1");
    }

    #[test]
    fn generates_signals_from_smart_wallets() {
        let tracker = SmartMoneyTracker::new(0.6, 10, 5_000.0);
        let profiles = vec![make_profile("smart1", 0.75, 50)];
        let qualified = tracker.qualify_wallets(&profiles);
        let txs = vec![
            make_tx("smart1", 50_000.0, TxType::Swap),
            make_tx("random", 100_000.0, TxType::Swap), // not smart money
        ];
        let signals = tracker.generate_signals(&txs, &qualified);
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].wallet, "smart1");
    }

    #[test]
    fn large_swap_detected_as_new_position() {
        let tracker = SmartMoneyTracker::new(0.6, 10, 1_000.0);
        let profiles = vec![make_profile("smart1", 0.7, 30)];
        let qualified = tracker.qualify_wallets(&profiles);
        let txs = vec![make_tx("smart1", 50_000.0, TxType::Swap)]; // 5x avg
        let signals = tracker.generate_signals(&txs, &qualified);
        assert_eq!(signals[0].action, SmartMoneyAction::NewPosition);
    }

    #[test]
    fn confidence_based_on_track_record() {
        let tracker = SmartMoneyTracker::new(0.5, 5, 1_000.0);
        let profiles = vec![make_profile("whale", 0.90, 200)];
        let qualified = tracker.qualify_wallets(&profiles);
        let txs = vec![make_tx("whale", 20_000.0, TxType::Swap)];
        let signals = tracker.generate_signals(&txs, &qualified);
        assert!(signals[0].confidence > 0.8);
    }
}
