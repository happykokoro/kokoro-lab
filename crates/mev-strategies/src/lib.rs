pub mod arb;
pub mod config;
pub mod jit_liquidity;
pub mod liquidation;
pub mod sandwich;
pub mod types;

pub use config::MevStrategyConfig;
pub use types::{
    LendingPosition, MevContext, MevOpportunity, MevOpportunityType, PendingTransaction, PoolState,
};

/// Core trait for all MEV strategy implementations.
///
/// Each strategy receives a `MevContext` containing pre-fetched market data
/// and returns a set of detected `MevOpportunity` values. This is a CIL trait —
/// no I/O happens inside `scan()`. Data fetching is the caller's responsibility.
pub trait MevStrategy: Send + Sync {
    /// Human-readable name for this strategy (e.g., "cross-dex-arb").
    fn name(&self) -> &str;

    /// Scan the current market context for opportunities.
    fn scan(&self, ctx: &MevContext) -> Vec<MevOpportunity>;

    /// Validate that an opportunity is still actionable given updated context.
    fn validate(&self, opp: &MevOpportunity, ctx: &MevContext) -> bool;
}
