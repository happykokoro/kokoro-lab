use crate::types::{Transaction, WalletCluster};
use std::collections::{HashMap, HashSet};

/// Detects coordinated wallet clusters from transaction patterns.
///
/// Two wallets are considered "coordinated" if they frequently trade
/// the same tokens within a short time window.
pub struct WalletClusterDetector {
    /// Time window (seconds) within which transactions are considered coordinated
    time_window_secs: i64,
    /// Minimum shared tokens to form a cluster
    min_shared_tokens: usize,
    /// Minimum coordination score (0-1) to report
    min_coordination_score: f64,
}

impl WalletClusterDetector {
    pub fn new(
        time_window_secs: i64,
        min_shared_tokens: usize,
        min_coordination_score: f64,
    ) -> Self {
        Self {
            time_window_secs,
            min_shared_tokens,
            min_coordination_score,
        }
    }

    /// Detect clusters from a set of transactions.
    pub fn detect(&self, txs: &[Transaction]) -> Vec<WalletCluster> {
        // Build wallet → token activity map
        let mut wallet_tokens: HashMap<&str, HashMap<&str, Vec<i64>>> = HashMap::new();

        for tx in txs {
            wallet_tokens
                .entry(&tx.from)
                .or_default()
                .entry(&tx.token_mint)
                .or_default()
                .push(tx.timestamp);
        }

        let wallets: Vec<&str> = wallet_tokens.keys().copied().collect();
        let mut clusters: Vec<WalletCluster> = Vec::new();
        let mut clustered: HashSet<&str> = HashSet::new();

        // Pairwise comparison
        for i in 0..wallets.len() {
            if clustered.contains(wallets[i]) {
                continue;
            }

            let mut cluster_members = vec![wallets[i]];

            for j in (i + 1)..wallets.len() {
                if clustered.contains(wallets[j]) {
                    continue;
                }

                let (score, shared) =
                    self.compute_coordination(wallets[i], wallets[j], &wallet_tokens);

                if score >= self.min_coordination_score && shared.len() >= self.min_shared_tokens {
                    cluster_members.push(wallets[j]);
                }
            }

            if cluster_members.len() >= 2 {
                for &member in &cluster_members {
                    clustered.insert(member);
                }

                // Compute cluster-level metrics
                let shared_tokens = self.find_shared_tokens(&cluster_members, &wallet_tokens);
                let total_volume: f64 = txs
                    .iter()
                    .filter(|tx| cluster_members.contains(&tx.from.as_str()))
                    .map(|tx| tx.value_usd)
                    .sum();

                let coordination_score =
                    self.cluster_coordination_score(&cluster_members, &wallet_tokens);

                clusters.push(WalletCluster {
                    cluster_id: format!("cluster-{}", clusters.len()),
                    wallets: cluster_members.iter().map(|s| s.to_string()).collect(),
                    coordination_score,
                    total_volume_usd: total_volume,
                    shared_tokens: shared_tokens.into_iter().map(String::from).collect(),
                    detected_at: chrono::Utc::now().timestamp(),
                });
            }
        }

        clusters
    }

    fn compute_coordination<'a>(
        &self,
        w1: &str,
        w2: &str,
        wallet_tokens: &HashMap<&str, HashMap<&'a str, Vec<i64>>>,
    ) -> (f64, Vec<&'a str>) {
        let tokens1 = match wallet_tokens.get(w1) {
            Some(t) => t,
            None => return (0.0, vec![]),
        };
        let tokens2 = match wallet_tokens.get(w2) {
            Some(t) => t,
            None => return (0.0, vec![]),
        };

        let mut shared = Vec::new();
        let mut time_matches = 0u32;
        let mut total_comparisons = 0u32;

        for (token, times1) in tokens1 {
            if let Some(times2) = tokens2.get(token) {
                shared.push(*token);

                for t1 in times1 {
                    for t2 in times2 {
                        total_comparisons += 1;
                        if (t1 - t2).abs() <= self.time_window_secs {
                            time_matches += 1;
                        }
                    }
                }
            }
        }

        let score = if total_comparisons > 0 {
            time_matches as f64 / total_comparisons as f64
        } else {
            0.0
        };

        (score, shared)
    }

    fn find_shared_tokens<'a>(
        &self,
        members: &[&str],
        wallet_tokens: &HashMap<&str, HashMap<&'a str, Vec<i64>>>,
    ) -> Vec<&'a str> {
        if members.is_empty() {
            return vec![];
        }

        let first = match wallet_tokens.get(members[0]) {
            Some(t) => t.keys().copied().collect::<HashSet<_>>(),
            None => return vec![],
        };

        let shared: HashSet<&str> = members[1..].iter().fold(first, |acc, &member| {
            if let Some(tokens) = wallet_tokens.get(member) {
                acc.intersection(&tokens.keys().copied().collect())
                    .copied()
                    .collect()
            } else {
                HashSet::new()
            }
        });

        shared.into_iter().collect()
    }

    fn cluster_coordination_score(
        &self,
        members: &[&str],
        wallet_tokens: &HashMap<&str, HashMap<&str, Vec<i64>>>,
    ) -> f64 {
        let mut total_score = 0.0;
        let mut pairs = 0u32;

        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let (score, _) = self.compute_coordination(members[i], members[j], wallet_tokens);
                total_score += score;
                pairs += 1;
            }
        }

        if pairs > 0 {
            total_score / pairs as f64
        } else {
            0.0
        }
    }
}

impl Default for WalletClusterDetector {
    fn default() -> Self {
        Self::new(300, 2, 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TxType;

    fn make_tx(from: &str, token: &str, ts: i64) -> Transaction {
        Transaction {
            signature: format!("sig_{}_{}", from, ts),
            from: from.into(),
            to: "dest".into(),
            token_mint: token.into(),
            amount: 100.0,
            value_usd: 10_000.0,
            tx_type: TxType::Swap,
            timestamp: ts,
        }
    }

    #[test]
    fn detects_coordinated_cluster() {
        let detector = WalletClusterDetector::new(60, 2, 0.5);
        let txs = vec![
            // Wallet A and B trade same tokens within 30 seconds
            make_tx("wallet_a", "SOL", 100),
            make_tx("wallet_b", "SOL", 120),
            make_tx("wallet_a", "BONK", 200),
            make_tx("wallet_b", "BONK", 210),
            // Wallet C trades different tokens
            make_tx("wallet_c", "ETH", 100),
        ];
        let clusters = detector.detect(&txs);
        assert_eq!(clusters.len(), 1);
        assert!(clusters[0].wallets.contains(&"wallet_a".to_string()));
        assert!(clusters[0].wallets.contains(&"wallet_b".to_string()));
        assert!(!clusters[0].wallets.contains(&"wallet_c".to_string()));
    }

    #[test]
    fn no_cluster_when_uncoordinated() {
        let detector = WalletClusterDetector::new(10, 2, 0.5);
        let txs = vec![
            make_tx("wallet_a", "SOL", 100),
            make_tx("wallet_b", "SOL", 500), // too far apart
            make_tx("wallet_a", "BONK", 200),
            make_tx("wallet_b", "BONK", 800),
        ];
        let clusters = detector.detect(&txs);
        assert!(clusters.is_empty());
    }

    #[test]
    fn empty_input() {
        let detector = WalletClusterDetector::default();
        assert!(detector.detect(&[]).is_empty());
    }

    #[test]
    fn coordination_score_is_normalized() {
        let detector = WalletClusterDetector::new(60, 1, 0.0);
        let txs = vec![make_tx("a", "SOL", 100), make_tx("b", "SOL", 110)];
        let clusters = detector.detect(&txs);
        if !clusters.is_empty() {
            assert!(clusters[0].coordination_score <= 1.0);
            assert!(clusters[0].coordination_score >= 0.0);
        }
    }
}
