use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// An aggregated position across strategies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedPosition {
    pub token_mint: String,
    pub net_direction: String,
    pub total_size_sol: f64,
    pub strategy_count: usize,
    pub strategies: Vec<String>,
}

/// Per-strategy allocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyAllocation {
    pub strategy_id: String,
    pub total_sol: f64,
    pub position_count: usize,
}

/// Position key for tracking cross-strategy positions.
#[derive(Debug, Clone)]
struct PositionRecord {
    strategy_id: String,
    token_mint: String,
    direction: String,
    size_sol: f64,
}

/// Aggregates positions across multiple strategies.
pub struct PositionAggregator {
    positions: DashMap<String, Vec<PositionRecord>>,
}

impl PositionAggregator {
    pub fn new() -> Self {
        Self {
            positions: DashMap::new(),
        }
    }

    /// Record a position for a strategy.
    pub fn record_position(
        &self,
        strategy_id: &str,
        token_mint: &str,
        direction: &str,
        size_sol: f64,
    ) {
        let key = format!("{}:{}", strategy_id, token_mint);
        self.positions.entry(key).or_default().push(PositionRecord {
            strategy_id: strategy_id.to_string(),
            token_mint: token_mint.to_string(),
            direction: direction.to_string(),
            size_sol,
        });
    }

    /// Remove all positions for a strategy.
    pub fn remove_strategy(&self, strategy_id: &str) {
        let keys_to_remove: Vec<String> = self
            .positions
            .iter()
            .filter(|e| e.key().starts_with(&format!("{}:", strategy_id)))
            .map(|e| e.key().clone())
            .collect();
        for key in keys_to_remove {
            self.positions.remove(&key);
        }
    }

    /// Check if another strategy has an opposing position on the same token.
    pub fn has_opposing_position(
        &self,
        strategy_id: &str,
        token_mint: &str,
        direction: &str,
    ) -> bool {
        let opposite = match direction {
            "Buy" => "Sell",
            "Sell" => "Buy",
            _ => return false,
        };

        self.positions.iter().any(|entry| {
            entry.value().iter().any(|p| {
                p.strategy_id != strategy_id
                    && p.token_mint == token_mint
                    && p.direction == opposite
            })
        })
    }

    /// Get aggregated positions by token.
    pub fn aggregated_positions(&self) -> Vec<AggregatedPosition> {
        let mut by_token: HashMap<String, (f64, f64, Vec<String>)> = HashMap::new();

        for entry in self.positions.iter() {
            for pos in entry.value() {
                let record = by_token
                    .entry(pos.token_mint.clone())
                    .or_insert((0.0, 0.0, vec![]));
                match pos.direction.as_str() {
                    "Buy" => record.0 += pos.size_sol,
                    "Sell" => record.1 += pos.size_sol,
                    _ => {}
                }
                if !record.2.contains(&pos.strategy_id) {
                    record.2.push(pos.strategy_id.clone());
                }
            }
        }

        by_token
            .into_iter()
            .map(|(token, (buy, sell, strategies))| {
                let net = buy - sell;
                AggregatedPosition {
                    token_mint: token,
                    net_direction: if net > 0.0 {
                        "Buy".into()
                    } else if net < 0.0 {
                        "Sell".into()
                    } else {
                        "Neutral".into()
                    },
                    total_size_sol: net.abs(),
                    strategy_count: strategies.len(),
                    strategies,
                }
            })
            .collect()
    }

    /// Get per-strategy allocations.
    pub fn allocations(&self) -> HashMap<String, f64> {
        let mut allocs: HashMap<String, f64> = HashMap::new();
        for entry in self.positions.iter() {
            for pos in entry.value() {
                *allocs.entry(pos.strategy_id.clone()).or_insert(0.0) += pos.size_sol;
            }
        }
        allocs
    }
}

impl Default for PositionAggregator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_and_aggregate() {
        let agg = PositionAggregator::new();
        agg.record_position("s1", "SOL", "Buy", 1.0);
        agg.record_position("s2", "SOL", "Buy", 0.5);
        agg.record_position("s1", "RAY", "Sell", 0.3);

        let positions = agg.aggregated_positions();
        assert_eq!(positions.len(), 2);

        let sol = positions.iter().find(|p| p.token_mint == "SOL").unwrap();
        assert_eq!(sol.net_direction, "Buy");
        assert!((sol.total_size_sol - 1.5).abs() < 1e-10);
        assert_eq!(sol.strategy_count, 2);
    }

    #[test]
    fn test_opposing_position_detection() {
        let agg = PositionAggregator::new();
        agg.record_position("s1", "SOL", "Buy", 1.0);
        agg.record_position("s2", "SOL", "Sell", 0.5);

        assert!(agg.has_opposing_position("s1", "SOL", "Buy")); // s2 has sell
        assert!(agg.has_opposing_position("s2", "SOL", "Sell")); // s1 has buy
        assert!(!agg.has_opposing_position("s1", "RAY", "Buy")); // no RAY positions
    }

    #[test]
    fn test_remove_strategy() {
        let agg = PositionAggregator::new();
        agg.record_position("s1", "SOL", "Buy", 1.0);
        agg.record_position("s2", "SOL", "Buy", 0.5);
        agg.remove_strategy("s1");

        let allocs = agg.allocations();
        assert!(!allocs.contains_key("s1"));
        assert!(allocs.contains_key("s2"));
    }

    #[test]
    fn test_allocations() {
        let agg = PositionAggregator::new();
        agg.record_position("s1", "SOL", "Buy", 1.0);
        agg.record_position("s1", "RAY", "Buy", 0.5);
        agg.record_position("s2", "SOL", "Sell", 0.3);

        let allocs = agg.allocations();
        assert!((allocs["s1"] - 1.5).abs() < 1e-10);
        assert!((allocs["s2"] - 0.3).abs() < 1e-10);
    }
}
