use crate::types::{FlowDirection, Transaction, WhaleAlert};

/// Detects and tracks large (whale) transactions.
///
/// Pure analysis — takes pre-fetched transactions and identifies
/// those exceeding configurable thresholds.
pub struct WhaleTracker {
    /// Minimum USD value to classify as whale transaction
    min_whale_usd: f64,
    /// Known exchange wallets (inflow/outflow tracking)
    exchange_wallets: Vec<String>,
}

impl WhaleTracker {
    pub fn new(min_whale_usd: f64) -> Self {
        Self {
            min_whale_usd,
            exchange_wallets: vec![],
        }
    }

    pub fn with_exchange_wallets(mut self, wallets: Vec<String>) -> Self {
        self.exchange_wallets = wallets;
        self
    }

    /// Scan transactions for whale activity.
    pub fn scan(&self, txs: &[Transaction]) -> Vec<WhaleAlert> {
        txs.iter()
            .filter(|tx| tx.value_usd >= self.min_whale_usd)
            .map(|tx| {
                let direction = if self.is_exchange(&tx.to) {
                    FlowDirection::Inflow // sending TO exchange = selling pressure
                } else {
                    FlowDirection::Outflow // withdrawing FROM exchange or wallet-to-wallet
                };

                WhaleAlert {
                    id: format!("whale-{}", &tx.signature[..8.min(tx.signature.len())]),
                    wallet: tx.from.clone(),
                    token_mint: tx.token_mint.clone(),
                    token_symbol: String::new(), // caller fills in
                    amount: tx.amount,
                    value_usd: tx.value_usd,
                    direction,
                    tx_signature: tx.signature.clone(),
                    timestamp: tx.timestamp,
                }
            })
            .collect()
    }

    fn is_exchange(&self, addr: &str) -> bool {
        self.exchange_wallets.iter().any(|e| e == addr)
    }
}

impl Default for WhaleTracker {
    fn default() -> Self {
        Self::new(100_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TxType;

    fn make_tx(from: &str, to: &str, value_usd: f64) -> Transaction {
        Transaction {
            signature: format!("sig_{}", value_usd as u64),
            from: from.into(),
            to: to.into(),
            token_mint: "SOL".into(),
            amount: value_usd / 100.0,
            value_usd,
            tx_type: TxType::Transfer,
            timestamp: 1000,
        }
    }

    #[test]
    fn detects_whale_transactions() {
        let tracker = WhaleTracker::new(50_000.0);
        let txs = vec![
            make_tx("whale1", "user1", 200_000.0),
            make_tx("user2", "user3", 1_000.0), // below threshold
            make_tx("whale2", "user4", 80_000.0),
        ];
        let alerts = tracker.scan(&txs);
        assert_eq!(alerts.len(), 2);
    }

    #[test]
    fn classifies_exchange_inflow() {
        let tracker = WhaleTracker::new(10_000.0).with_exchange_wallets(vec!["binance_hot".into()]);
        let txs = vec![make_tx("whale", "binance_hot", 500_000.0)];
        let alerts = tracker.scan(&txs);
        assert_eq!(alerts[0].direction, FlowDirection::Inflow);
    }

    #[test]
    fn classifies_exchange_outflow() {
        let tracker = WhaleTracker::new(10_000.0).with_exchange_wallets(vec!["binance_hot".into()]);
        let txs = vec![make_tx("binance_hot", "whale", 500_000.0)];
        let alerts = tracker.scan(&txs);
        assert_eq!(alerts[0].direction, FlowDirection::Outflow);
    }

    #[test]
    fn empty_input() {
        let tracker = WhaleTracker::default();
        assert!(tracker.scan(&[]).is_empty());
    }
}
