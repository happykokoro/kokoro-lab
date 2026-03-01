mod defaults;
mod legacy;
pub mod pipeline;
pub mod router;
pub mod sizers;
pub mod traits;
pub mod types;

// Re-export key types for convenience
pub use defaults::*;
pub use legacy::*;
pub use pipeline::{ExecutionPipeline, ExecutionPipelineConfig, PipelineRejection, PipelineResult};
pub use router::ExecutionRouter;
pub use sizers::*;
pub use traits::*;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cost_model_total() {
        let model = CostModel {
            dex_fee_bps: 30.0,
            jito_tip_lamports: 10_000,
            priority_fee_lamports: 5_000,
            estimated_slippage_bps: 25.0,
        };
        assert!((model.total_bps() - 55.0).abs() < 1e-10);
    }

    #[test]
    fn test_execution_attribution_tracking() {
        let mut attr = ExecutionAttribution::default();
        let report1 = PostTradeReport {
            intended_price: 100.0,
            actual_price: Some(100.1),
            slippage_bps: 10.0,
            total_cost_bps: 40.0,
            fill_quality: 0.9,
            latency_ms: 200,
        };
        let report2 = PostTradeReport {
            intended_price: 100.0,
            actual_price: Some(100.2),
            slippage_bps: 20.0,
            total_cost_bps: 50.0,
            fill_quality: 0.8,
            latency_ms: 300,
        };

        attr.record(&report1);
        assert_eq!(attr.total_executions, 1);
        assert!((attr.avg_slippage_bps - 10.0).abs() < 1e-10);

        attr.record(&report2);
        assert_eq!(attr.total_executions, 2);
        assert!((attr.avg_slippage_bps - 15.0).abs() < 1e-10);
        assert!((attr.avg_fill_quality - 0.85).abs() < 1e-10);
        assert!((attr.avg_latency_ms - 250.0).abs() < 1e-10);
    }
}
