use crate::types::*;
use shared_types::types::TradingSignal;

/// Determines position size from signal + context.
pub trait OrderSizer: Send + Sync {
    fn compute_size(&self, signal: &TradingSignal, ctx: &ExecutionContext) -> SizeResult;
}

/// Estimates slippage before committing capital.
pub trait SlippageEstimator: Send + Sync {
    fn estimate(
        &self,
        token: &str,
        amount: &Amount,
        direction: factor_core::Direction,
    ) -> SlippageEstimate;
}

/// Validates whether execution is profitable after all costs.
pub trait ProfitabilityFilter: Send + Sync {
    fn is_profitable(
        &self,
        signal: &TradingSignal,
        slippage: &SlippageEstimate,
        costs: &dyn CostEstimate,
    ) -> ProfitabilityResult;
}

/// Constructs and submits the actual transaction.
#[async_trait::async_trait]
pub trait ExecutionBackend: Send + Sync {
    async fn execute(&self, order: &ValidatedOrder) -> BackendExecutionResult;
    async fn cancel(&self, order_id: &str) -> bool;
    fn name(&self) -> &str;
}

/// Post-execution validation and attribution.
pub trait PostTradeValidator: Send + Sync {
    fn validate(&self, order: &ValidatedOrder, result: &BackendExecutionResult) -> PostTradeReport;
}
