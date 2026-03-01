//! Cross-strategy portfolio orchestration.
//!
//! Provides:
//! - `Orchestrator`: manages multiple strategies as a unified portfolio
//! - `CorrelationMonitor`: real-time cross-strategy correlation tracking
//! - `HeatManager`: portfolio-level heat aggregation and circuit breakers
//! - `PositionAggregator`: cross-strategy position deduplication

mod aggregator;
mod correlation;
mod heat;

pub use aggregator::{AggregatedPosition, PositionAggregator, StrategyAllocation};
pub use correlation::{CorrelationEntry, CorrelationMonitor};
pub use heat::{HeatConfig, HeatLevel, HeatManager, PortfolioHeatSnapshot};

use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A strategy slot managed by the orchestrator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategySlot {
    pub strategy_id: String,
    pub name: String,
    pub risk_budget_pct: f64,
    pub max_drawdown_pct: f64,
    pub enabled: bool,
    pub current_pnl: f64,
    pub peak_pnl: f64,
    pub open_positions: usize,
}

impl StrategySlot {
    pub fn drawdown_pct(&self) -> f64 {
        if self.peak_pnl <= 0.0 {
            return 0.0;
        }
        (self.peak_pnl - self.current_pnl) / self.peak_pnl
    }

    pub fn is_breached(&self) -> bool {
        self.drawdown_pct() >= self.max_drawdown_pct
    }
}

/// Orchestrator verdict for a proposed trade.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OrchestratorVerdict {
    Approve,
    Reject { reason: String },
    ReduceSize { max_size_sol: f64, reason: String },
}

/// Cross-strategy portfolio orchestrator.
pub struct Orchestrator {
    strategies: DashMap<String, StrategySlot>,
    heat_manager: HeatManager,
    correlation_monitor: CorrelationMonitor,
    aggregator: PositionAggregator,
}

impl Orchestrator {
    pub fn new(heat_config: HeatConfig) -> Self {
        Self {
            strategies: DashMap::new(),
            heat_manager: HeatManager::new(heat_config),
            correlation_monitor: CorrelationMonitor::new(20),
            aggregator: PositionAggregator::new(),
        }
    }

    /// Register a strategy with the orchestrator.
    pub fn register_strategy(&self, slot: StrategySlot) {
        self.strategies.insert(slot.strategy_id.clone(), slot);
    }

    /// Remove a strategy from the orchestrator.
    pub fn unregister_strategy(&self, strategy_id: &str) {
        self.strategies.remove(strategy_id);
        self.aggregator.remove_strategy(strategy_id);
    }

    /// Check whether a proposed trade from a strategy is allowed.
    pub fn evaluate_trade(
        &self,
        strategy_id: &str,
        token_mint: &str,
        direction: &str,
        proposed_size_sol: f64,
    ) -> OrchestratorVerdict {
        // 1. Check strategy exists and is enabled
        let slot = match self.strategies.get(strategy_id) {
            Some(s) => s.clone(),
            None => {
                return OrchestratorVerdict::Reject {
                    reason: format!("unknown strategy: {}", strategy_id),
                }
            }
        };

        if !slot.enabled {
            return OrchestratorVerdict::Reject {
                reason: "strategy is disabled".into(),
            };
        }

        // 2. Check strategy-level drawdown circuit breaker
        if slot.is_breached() {
            return OrchestratorVerdict::Reject {
                reason: format!(
                    "strategy drawdown {:.1}% exceeds max {:.1}%",
                    slot.drawdown_pct() * 100.0,
                    slot.max_drawdown_pct * 100.0,
                ),
            };
        }

        // 3. Check portfolio heat
        let heat = self.heat_manager.current_heat();
        if heat.level == HeatLevel::Critical {
            return OrchestratorVerdict::Reject {
                reason: format!("portfolio heat critical: {:.1}%", heat.heat_pct * 100.0),
            };
        }

        // 4. Check cross-strategy conflict (buying in A while selling in B)
        if self
            .aggregator
            .has_opposing_position(strategy_id, token_mint, direction)
        {
            return OrchestratorVerdict::Reject {
                reason: format!("opposing position on {} in another strategy", token_mint,),
            };
        }

        // 5. If heat is elevated, reduce size
        if heat.level == HeatLevel::Elevated {
            let max_size = proposed_size_sol * 0.5;
            return OrchestratorVerdict::ReduceSize {
                max_size_sol: max_size,
                reason: format!("portfolio heat elevated: {:.1}%", heat.heat_pct * 100.0),
            };
        }

        OrchestratorVerdict::Approve
    }

    /// Update a strategy's P&L tracking.
    pub fn update_strategy_pnl(&self, strategy_id: &str, pnl: f64) {
        if let Some(mut slot) = self.strategies.get_mut(strategy_id) {
            slot.current_pnl = pnl;
            if pnl > slot.peak_pnl {
                slot.peak_pnl = pnl;
            }
        }
    }

    /// Record a return value for correlation monitoring.
    pub fn record_return(&self, strategy_id: &str, return_pct: f64) {
        self.correlation_monitor.push(strategy_id, return_pct);
    }

    /// Get cross-strategy correlation matrix.
    pub fn correlation_matrix(&self) -> Vec<CorrelationEntry> {
        let ids: Vec<String> = self.strategies.iter().map(|e| e.key().clone()).collect();
        self.correlation_monitor.compute_matrix(&ids)
    }

    /// Get all strategy slots.
    pub fn strategies(&self) -> Vec<StrategySlot> {
        self.strategies.iter().map(|e| e.value().clone()).collect()
    }

    /// Get portfolio summary.
    pub fn summary(&self) -> PortfolioSummary {
        let strategies: Vec<StrategySlot> = self.strategies();
        let total_pnl: f64 = strategies.iter().map(|s| s.current_pnl).sum();
        let total_positions: usize = strategies.iter().map(|s| s.open_positions).sum();
        let active_strategies = strategies.iter().filter(|s| s.enabled).count();
        let heat = self.heat_manager.current_heat();
        let allocations = self.aggregator.allocations();

        PortfolioSummary {
            total_pnl,
            total_positions,
            active_strategies,
            heat_pct: heat.heat_pct,
            heat_level: heat.level,
            strategies,
            allocations,
        }
    }

    /// Access heat manager for updates.
    pub fn heat_manager(&self) -> &HeatManager {
        &self.heat_manager
    }

    /// Access position aggregator.
    pub fn aggregator(&self) -> &PositionAggregator {
        &self.aggregator
    }
}

/// Portfolio summary data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioSummary {
    pub total_pnl: f64,
    pub total_positions: usize,
    pub active_strategies: usize,
    pub heat_pct: f64,
    pub heat_level: HeatLevel,
    pub strategies: Vec<StrategySlot>,
    pub allocations: HashMap<String, f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_orchestrator() -> Orchestrator {
        Orchestrator::new(HeatConfig::default())
    }

    #[test]
    fn test_register_and_evaluate() {
        let orch = make_orchestrator();
        orch.register_strategy(StrategySlot {
            strategy_id: "s1".into(),
            name: "Test Strategy".into(),
            risk_budget_pct: 0.30,
            max_drawdown_pct: 0.20,
            enabled: true,
            current_pnl: 0.0,
            peak_pnl: 0.0,
            open_positions: 0,
        });

        let verdict = orch.evaluate_trade("s1", "SOL", "Buy", 1.0);
        assert!(matches!(verdict, OrchestratorVerdict::Approve));
    }

    #[test]
    fn test_unknown_strategy_rejected() {
        let orch = make_orchestrator();
        let verdict = orch.evaluate_trade("nonexistent", "SOL", "Buy", 1.0);
        assert!(matches!(verdict, OrchestratorVerdict::Reject { .. }));
    }

    #[test]
    fn test_disabled_strategy_rejected() {
        let orch = make_orchestrator();
        orch.register_strategy(StrategySlot {
            strategy_id: "s1".into(),
            name: "Disabled".into(),
            risk_budget_pct: 0.30,
            max_drawdown_pct: 0.20,
            enabled: false,
            current_pnl: 0.0,
            peak_pnl: 0.0,
            open_positions: 0,
        });

        let verdict = orch.evaluate_trade("s1", "SOL", "Buy", 1.0);
        assert!(matches!(verdict, OrchestratorVerdict::Reject { .. }));
    }

    #[test]
    fn test_drawdown_circuit_breaker() {
        let orch = make_orchestrator();
        orch.register_strategy(StrategySlot {
            strategy_id: "s1".into(),
            name: "Breached".into(),
            risk_budget_pct: 0.30,
            max_drawdown_pct: 0.10,
            enabled: true,
            current_pnl: -0.5,
            peak_pnl: 1.0,
            open_positions: 0,
        });

        let verdict = orch.evaluate_trade("s1", "SOL", "Buy", 1.0);
        assert!(matches!(verdict, OrchestratorVerdict::Reject { .. }));
    }

    #[test]
    fn test_summary() {
        let orch = make_orchestrator();
        orch.register_strategy(StrategySlot {
            strategy_id: "s1".into(),
            name: "Alpha".into(),
            risk_budget_pct: 0.50,
            max_drawdown_pct: 0.20,
            enabled: true,
            current_pnl: 0.5,
            peak_pnl: 0.5,
            open_positions: 2,
        });
        orch.register_strategy(StrategySlot {
            strategy_id: "s2".into(),
            name: "Beta".into(),
            risk_budget_pct: 0.50,
            max_drawdown_pct: 0.20,
            enabled: true,
            current_pnl: -0.1,
            peak_pnl: 0.3,
            open_positions: 1,
        });

        let summary = orch.summary();
        assert_eq!(summary.active_strategies, 2);
        assert_eq!(summary.total_positions, 3);
        assert!((summary.total_pnl - 0.4).abs() < 1e-6);
    }
}
