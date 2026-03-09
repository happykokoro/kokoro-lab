//! # Social Consensus Factor
//!
//! Aggregates anonymized signal contributions from the user community
//! into a consensus direction per token. Privacy-preserving: only
//! direction + confidence bucket are stored, never strategy details.

use chrono::Utc;
use dashmap::DashMap;
use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;

// ══════════════════════════════════════════════════════════════════
//  Configuration
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsensusConfig {
    /// Minimum number of contributors before emitting a signal.
    #[serde(default = "default_min_contributors")]
    pub min_contributors: usize,

    /// Minimum agreement ratio to emit a signal (0.0 - 1.0).
    #[serde(default = "default_min_agreement")]
    pub min_agreement_ratio: f64,

    /// Time window for contributions (seconds).
    #[serde(default = "default_window_secs")]
    pub window_secs: i64,

    /// Weight contributions by confidence bucket.
    #[serde(default = "default_true")]
    pub confidence_weighted: bool,

    /// Number of ticks before warmup is complete.
    #[serde(default = "default_warmup")]
    pub warmup_ticks: usize,
}

fn default_min_contributors() -> usize {
    5
}
fn default_min_agreement() -> f64 {
    0.6
}
fn default_window_secs() -> i64 {
    300
}
fn default_true() -> bool {
    true
}
fn default_warmup() -> usize {
    10
}

impl Default for ConsensusConfig {
    fn default() -> Self {
        Self {
            min_contributors: default_min_contributors(),
            min_agreement_ratio: default_min_agreement(),
            window_secs: default_window_secs(),
            confidence_weighted: default_true(),
            warmup_ticks: default_warmup(),
        }
    }
}

// ══════════════════════════════════════════════════════════════════
//  Anonymized Contribution
// ══════════════════════════════════════════════════════════════════

/// A privacy-preserving signal contribution.
/// Only direction and bucketed confidence are stored.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalContribution {
    /// Anonymized contributor ID (hash of user_id + salt, rotated daily).
    pub contributor_hash: String,
    /// Token this signal is for.
    pub token_mint: String,
    /// Signal direction.
    pub direction: Direction,
    /// Confidence bucket: low (0-0.3), medium (0.3-0.6), high (0.6-1.0).
    pub confidence_bucket: ConfidenceBucket,
    /// Timestamp of contribution.
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfidenceBucket {
    Low,
    Medium,
    High,
}

impl ConfidenceBucket {
    pub fn from_confidence(c: f64) -> Self {
        if c >= 0.6 {
            ConfidenceBucket::High
        } else if c >= 0.3 {
            ConfidenceBucket::Medium
        } else {
            ConfidenceBucket::Low
        }
    }

    pub fn weight(&self) -> f64 {
        match self {
            ConfidenceBucket::Low => 0.5,
            ConfidenceBucket::Medium => 1.0,
            ConfidenceBucket::High => 1.5,
        }
    }
}

// ══════════════════════════════════════════════════════════════════
//  Contribution Store (shared across tenants)
// ══════════════════════════════════════════════════════════════════

/// Thread-safe store for signal contributions, keyed by token.
pub struct ContributionStore {
    /// Per-token contribution window.
    contributions: DashMap<String, VecDeque<SignalContribution>>,
    window_secs: i64,
}

impl ContributionStore {
    pub fn new(window_secs: i64) -> Self {
        Self {
            contributions: DashMap::new(),
            window_secs,
        }
    }

    /// Add a contribution. Automatically prunes expired entries.
    pub fn add(&self, contribution: SignalContribution) {
        let cutoff = Utc::now().timestamp() - self.window_secs;
        let token = contribution.token_mint.clone();

        let mut entry = self.contributions.entry(token).or_default();
        // Prune expired
        while entry.front().map(|c| c.timestamp < cutoff).unwrap_or(false) {
            entry.pop_front();
        }
        // Remove previous contribution from same contributor (dedup)
        entry.retain(|c| c.contributor_hash != contribution.contributor_hash);
        entry.push_back(contribution);
    }

    /// Get current consensus for a token.
    pub fn consensus(&self, token_mint: &str, config: &ConsensusConfig) -> Option<ConsensusResult> {
        let cutoff = Utc::now().timestamp() - self.window_secs;
        let entry = self.contributions.get(token_mint)?;
        let active: Vec<_> = entry.iter().filter(|c| c.timestamp >= cutoff).collect();

        if active.len() < config.min_contributors {
            return None;
        }

        let mut buy_weight = 0.0;
        let mut sell_weight = 0.0;
        let mut hold_count = 0usize;

        for c in &active {
            let w = if config.confidence_weighted {
                c.confidence_bucket.weight()
            } else {
                1.0
            };
            match c.direction {
                Direction::Buy => buy_weight += w,
                Direction::Sell => sell_weight += w,
                Direction::Hold => hold_count += 1,
            }
        }

        let total = buy_weight + sell_weight;
        if total == 0.0 {
            return None;
        }

        let (direction, winner_weight) = if buy_weight > sell_weight {
            (Direction::Buy, buy_weight)
        } else {
            (Direction::Sell, sell_weight)
        };

        let agreement_ratio = winner_weight / total;
        if agreement_ratio < config.min_agreement_ratio {
            return None;
        }

        Some(ConsensusResult {
            direction,
            agreement_ratio,
            contributor_count: active.len(),
            buy_weight,
            sell_weight,
            hold_count,
        })
    }

    /// Get all tokens with active contributions.
    pub fn active_tokens(&self) -> Vec<String> {
        self.contributions
            .iter()
            .filter(|e| !e.value().is_empty())
            .map(|e| e.key().clone())
            .collect()
    }

    /// Get summary for all tokens (for dashboard visualization).
    pub fn all_consensus(&self, _config: &ConsensusConfig) -> Vec<TokenConsensus> {
        let cutoff = Utc::now().timestamp() - self.window_secs;
        self.contributions
            .iter()
            .filter_map(|entry| {
                let token = entry.key().clone();
                let active: Vec<_> = entry
                    .value()
                    .iter()
                    .filter(|c| c.timestamp >= cutoff)
                    .collect();
                if active.is_empty() {
                    return None;
                }

                let mut buy = 0usize;
                let mut sell = 0usize;
                let mut hold = 0usize;
                for c in &active {
                    match c.direction {
                        Direction::Buy => buy += 1,
                        Direction::Sell => sell += 1,
                        Direction::Hold => hold += 1,
                    }
                }

                let total = buy + sell + hold;
                let sentiment = if total == 0 {
                    0.5
                } else {
                    buy as f64 / total as f64
                };

                Some(TokenConsensus {
                    token_mint: token,
                    contributors: total,
                    buy_count: buy,
                    sell_count: sell,
                    hold_count: hold,
                    sentiment,
                })
            })
            .collect()
    }
}

// ══════════════════════════════════════════════════════════════════
//  Result Types
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
pub struct ConsensusResult {
    pub direction: Direction,
    pub agreement_ratio: f64,
    pub contributor_count: usize,
    pub buy_weight: f64,
    pub sell_weight: f64,
    pub hold_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenConsensus {
    pub token_mint: String,
    pub contributors: usize,
    pub buy_count: usize,
    pub sell_count: usize,
    pub hold_count: usize,
    /// 0.0 = all bearish, 0.5 = neutral, 1.0 = all bullish.
    pub sentiment: f64,
}

// ══════════════════════════════════════════════════════════════════
//  AlphaFactor Implementation
// ══════════════════════════════════════════════════════════════════

pub struct ConsensusFactor {
    config: ConsensusConfig,
    store: Arc<ContributionStore>,
    tick_count: usize,
}

impl ConsensusFactor {
    pub fn new(config: ConsensusConfig, store: Arc<ContributionStore>) -> Self {
        Self {
            config,
            store,
            tick_count: 0,
        }
    }
}

impl AlphaFactor for ConsensusFactor {
    fn name(&self) -> &str {
        "consensus"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        // Process on any input type to check consensus
        // (consensus is based on stored contributions, not the input itself)
        self.tick_count += 1;

        // Only check consensus on price updates (to avoid redundant checks)
        if input.input_type != FactorInputType::PriceUpdate {
            return None;
        }

        let result = self.store.consensus(&input.token_mint, &self.config)?;

        Some(AlphaSignal {
            factor_name: self.name().to_string(),
            token_mint: input.token_mint.clone(),
            direction: result.direction,
            confidence: result.agreement_ratio,
            metadata: serde_json::json!({
                "contributor_count": result.contributor_count,
                "buy_weight": result.buy_weight,
                "sell_weight": result.sell_weight,
                "agreement_ratio": result.agreement_ratio,
                "source": "social_consensus",
            }),
            timestamp: input.timestamp,
            ttl_seconds: self.config.window_secs as u64,
            predicted_price: None,
            prediction_horizon_secs: None,
            prediction_bounds: None,
            predictions: vec![],
            chain: None,
        })
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.config.warmup_ticks
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_contribution(
        hash: &str,
        token: &str,
        dir: Direction,
        bucket: ConfidenceBucket,
    ) -> SignalContribution {
        SignalContribution {
            contributor_hash: hash.to_string(),
            token_mint: token.to_string(),
            direction: dir,
            confidence_bucket: bucket,
            timestamp: Utc::now().timestamp(),
        }
    }

    #[test]
    fn test_consensus_requires_min_contributors() {
        let store = ContributionStore::new(300);
        let config = ConsensusConfig {
            min_contributors: 3,
            ..Default::default()
        };

        store.add(make_contribution(
            "a",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        store.add(make_contribution(
            "b",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));

        // Only 2 contributors, need 3
        assert!(store.consensus("SOL", &config).is_none());

        store.add(make_contribution(
            "c",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::Medium,
        ));
        let result = store.consensus("SOL", &config).unwrap();
        assert_eq!(result.direction, Direction::Buy);
        assert_eq!(result.contributor_count, 3);
    }

    #[test]
    fn test_consensus_agreement_threshold() {
        let store = ContributionStore::new(300);
        let config = ConsensusConfig {
            min_contributors: 2,
            min_agreement_ratio: 0.7,
            confidence_weighted: false,
            ..Default::default()
        };

        // 50/50 split — below 0.7 threshold
        store.add(make_contribution(
            "a",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        store.add(make_contribution(
            "b",
            "SOL",
            Direction::Sell,
            ConfidenceBucket::High,
        ));
        assert!(store.consensus("SOL", &config).is_none());

        // 2/3 = 66% — still below 70%
        store.add(make_contribution(
            "c",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        assert!(store.consensus("SOL", &config).is_none());

        // 3/4 = 75% — above threshold
        store.add(make_contribution(
            "d",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        let result = store.consensus("SOL", &config).unwrap();
        assert_eq!(result.direction, Direction::Buy);
    }

    #[test]
    fn test_dedup_same_contributor() {
        let store = ContributionStore::new(300);
        let config = ConsensusConfig {
            min_contributors: 1,
            min_agreement_ratio: 0.5,
            confidence_weighted: false,
            ..Default::default()
        };

        // Same contributor changes mind
        store.add(make_contribution(
            "a",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        store.add(make_contribution(
            "a",
            "SOL",
            Direction::Sell,
            ConfidenceBucket::High,
        ));

        let result = store.consensus("SOL", &config).unwrap();
        assert_eq!(result.contributor_count, 1);
        assert_eq!(result.direction, Direction::Sell); // Latest wins
    }

    #[test]
    fn test_confidence_weighting() {
        let store = ContributionStore::new(300);
        let config = ConsensusConfig {
            min_contributors: 2,
            min_agreement_ratio: 0.5,
            confidence_weighted: true,
            ..Default::default()
        };

        // 1 high-confidence buy (1.5) vs 1 low-confidence sell (0.5)
        store.add(make_contribution(
            "a",
            "SOL",
            Direction::Buy,
            ConfidenceBucket::High,
        ));
        store.add(make_contribution(
            "b",
            "SOL",
            Direction::Sell,
            ConfidenceBucket::Low,
        ));

        let result = store.consensus("SOL", &config).unwrap();
        assert_eq!(result.direction, Direction::Buy);
        assert!(result.agreement_ratio > 0.7); // 1.5 / 2.0 = 0.75
    }
}
