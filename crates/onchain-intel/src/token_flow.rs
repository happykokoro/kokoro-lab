use crate::types::{TokenFlow, Transaction};
use std::collections::{HashMap, HashSet};

/// Analyzes net token flows across wallets and exchanges.
pub struct TokenFlowAnalyzer {
    exchange_wallets: HashSet<String>,
}

impl TokenFlowAnalyzer {
    pub fn new(exchange_wallets: Vec<String>) -> Self {
        Self {
            exchange_wallets: exchange_wallets.into_iter().collect(),
        }
    }

    /// Analyze transactions for a specific time window and produce flow data per token.
    pub fn analyze(
        &self,
        txs: &[Transaction],
        period_start: i64,
        period_end: i64,
    ) -> Vec<TokenFlow> {
        let filtered: Vec<_> = txs
            .iter()
            .filter(|tx| tx.timestamp >= period_start && tx.timestamp <= period_end)
            .collect();

        // Group by token
        let mut by_token: HashMap<&str, Vec<&&Transaction>> = HashMap::new();
        for tx in &filtered {
            by_token.entry(&tx.token_mint).or_default().push(tx);
        }

        by_token
            .into_iter()
            .map(|(mint, token_txs)| {
                let mut inflow_usd = 0.0;
                let mut outflow_usd = 0.0;
                let mut exchange_inflow_usd = 0.0;
                let mut exchange_outflow_usd = 0.0;
                let mut dex_volume_usd = 0.0;
                let mut wallets: HashSet<&str> = HashSet::new();

                for tx in &token_txs {
                    wallets.insert(&tx.from);
                    wallets.insert(&tx.to);

                    let is_dex_swap = matches!(
                        tx.tx_type,
                        crate::types::TxType::Swap
                            | crate::types::TxType::AddLiquidity
                            | crate::types::TxType::RemoveLiquidity
                    );

                    if is_dex_swap {
                        dex_volume_usd += tx.value_usd;
                    }

                    if self.exchange_wallets.contains(&tx.to) {
                        exchange_inflow_usd += tx.value_usd;
                        inflow_usd += tx.value_usd;
                    } else if self.exchange_wallets.contains(&tx.from) {
                        exchange_outflow_usd += tx.value_usd;
                        outflow_usd += tx.value_usd;
                    } else {
                        // Non-exchange transfer
                        outflow_usd += tx.value_usd;
                    }
                }

                TokenFlow {
                    token_mint: mint.to_string(),
                    token_symbol: String::new(),
                    inflow_usd,
                    outflow_usd,
                    net_flow_usd: outflow_usd - inflow_usd,
                    exchange_inflow_usd,
                    exchange_outflow_usd,
                    dex_volume_usd,
                    unique_wallets: wallets.len() as u32,
                    period_start,
                    period_end,
                }
            })
            .collect()
    }
}

impl Default for TokenFlowAnalyzer {
    fn default() -> Self {
        Self::new(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TxType;

    fn make_tx(
        from: &str,
        to: &str,
        token: &str,
        value: f64,
        tx_type: TxType,
        ts: i64,
    ) -> Transaction {
        Transaction {
            signature: format!("sig_{}", value as u64),
            from: from.into(),
            to: to.into(),
            token_mint: token.into(),
            amount: value / 100.0,
            value_usd: value,
            tx_type,
            timestamp: ts,
        }
    }

    #[test]
    fn analyzes_basic_flows() {
        let analyzer = TokenFlowAnalyzer::new(vec!["exchange1".into()]);
        let txs = vec![
            make_tx("user1", "exchange1", "SOL", 50_000.0, TxType::Transfer, 100),
            make_tx("exchange1", "user2", "SOL", 30_000.0, TxType::Transfer, 200),
        ];
        let flows = analyzer.analyze(&txs, 0, 1000);
        assert_eq!(flows.len(), 1);
        let sol = &flows[0];
        assert_eq!(sol.exchange_inflow_usd, 50_000.0);
        assert_eq!(sol.exchange_outflow_usd, 30_000.0);
    }

    #[test]
    fn tracks_dex_volume() {
        let analyzer = TokenFlowAnalyzer::default();
        let txs = vec![
            make_tx("user1", "pool", "SOL", 10_000.0, TxType::Swap, 100),
            make_tx("user2", "pool", "SOL", 20_000.0, TxType::Swap, 200),
        ];
        let flows = analyzer.analyze(&txs, 0, 1000);
        assert_eq!(flows[0].dex_volume_usd, 30_000.0);
    }

    #[test]
    fn filters_by_time_window() {
        let analyzer = TokenFlowAnalyzer::default();
        let txs = vec![
            make_tx("a", "b", "SOL", 10_000.0, TxType::Transfer, 50),
            make_tx("a", "b", "SOL", 20_000.0, TxType::Transfer, 150),
            make_tx("a", "b", "SOL", 30_000.0, TxType::Transfer, 250),
        ];
        let flows = analyzer.analyze(&txs, 100, 200);
        assert_eq!(flows.len(), 1);
        assert_eq!(flows[0].unique_wallets, 2);
    }

    #[test]
    fn groups_by_token() {
        let analyzer = TokenFlowAnalyzer::default();
        let txs = vec![
            make_tx("a", "b", "SOL", 10_000.0, TxType::Transfer, 100),
            make_tx("a", "b", "BONK", 5_000.0, TxType::Transfer, 100),
        ];
        let flows = analyzer.analyze(&txs, 0, 1000);
        assert_eq!(flows.len(), 2);
    }

    #[test]
    fn empty_transactions() {
        let analyzer = TokenFlowAnalyzer::default();
        assert!(analyzer.analyze(&[], 0, 1000).is_empty());
    }
}
