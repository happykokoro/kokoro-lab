use crate::traits::*;
use crate::types::*;
use shared_types::types::TradingSignal;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

/// Orchestrates the full execution pipeline:
/// Signal → Size → Slippage → Profitability → Execute → Validate
pub struct ExecutionPipeline {
    pub sizer: Box<dyn OrderSizer>,
    pub slippage_estimator: Box<dyn SlippageEstimator>,
    pub profitability_filter: Box<dyn ProfitabilityFilter>,
    pub backend: Box<dyn ExecutionBackend>,
    pub validator: Box<dyn PostTradeValidator>,
    pub config: Arc<RwLock<ExecutionPipelineConfig>>,
    pub attribution: Arc<RwLock<ExecutionAttribution>>,
    history: Arc<RwLock<Vec<ExecutionHistoryEntry>>>,
}

/// Pipeline configuration loaded from TOML.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExecutionPipelineConfig {
    pub backend: String,
    pub sizer_strategy: String,
    pub slippage_model: String,
    pub base_amount_sol: f64,
    pub min_trade_sol: f64,
    pub max_slippage_bps: u32,
    pub min_expected_profit_bps: f64,
    pub require_positive_ev: bool,
    pub auto_execute: bool,
    pub max_retries: u32,
    pub dex_fee_bps: f64,
    #[serde(default)]
    pub jito_tip_lamports: u64,
}

impl ExecutionPipelineConfig {
    pub fn into_cost_model(&self) -> CostModel {
        CostModel {
            dex_fee_bps: self.dex_fee_bps,
            jito_tip_lamports: self.jito_tip_lamports,
            priority_fee_lamports: 5_000,
            estimated_slippage_bps: 30.0,
        }
    }
}

impl Default for ExecutionPipelineConfig {
    fn default() -> Self {
        Self {
            backend: "paper".into(),
            sizer_strategy: "confidence".into(),
            slippage_model: "fixed".into(),
            base_amount_sol: 1.0,
            min_trade_sol: 0.01,
            max_slippage_bps: 200,
            min_expected_profit_bps: 10.0,
            require_positive_ev: true,
            auto_execute: false,
            max_retries: 2,
            dex_fee_bps: 30.0,
            jito_tip_lamports: 10_000,
        }
    }
}

/// The result of the full pipeline execution.
#[derive(Debug)]
pub struct PipelineResult {
    pub order: ValidatedOrder,
    pub execution: BackendExecutionResult,
    pub report: PostTradeReport,
    pub history_entry: ExecutionHistoryEntry,
}

/// Reason the pipeline rejected a trade before execution.
#[derive(Debug)]
pub enum PipelineRejection {
    SizeTooSmall {
        amount: f64,
        min: f64,
    },
    NotProfitable {
        expected_profit_bps: f64,
        threshold: f64,
    },
    BackendError(String),
}

impl std::fmt::Display for PipelineRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SizeTooSmall { amount, min } => {
                write!(f, "trade size {:.4} SOL below minimum {:.4}", amount, min)
            }
            Self::NotProfitable {
                expected_profit_bps,
                threshold,
            } => {
                write!(
                    f,
                    "expected profit {:.1} bps below threshold {:.1}",
                    expected_profit_bps, threshold
                )
            }
            Self::BackendError(e) => write!(f, "backend error: {}", e),
        }
    }
}

impl ExecutionPipeline {
    pub fn new(
        sizer: Box<dyn OrderSizer>,
        slippage_estimator: Box<dyn SlippageEstimator>,
        profitability_filter: Box<dyn ProfitabilityFilter>,
        backend: Box<dyn ExecutionBackend>,
        validator: Box<dyn PostTradeValidator>,
        config: ExecutionPipelineConfig,
    ) -> Self {
        Self {
            sizer,
            slippage_estimator,
            profitability_filter,
            backend,
            validator,
            config: Arc::new(RwLock::new(config)),
            attribution: Arc::new(RwLock::new(ExecutionAttribution::default())),
            history: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Execute the full pipeline for a trading signal.
    pub async fn execute(
        &self,
        signal: &TradingSignal,
        ctx: &ExecutionContext,
        contributing_factors: &[String],
    ) -> Result<PipelineResult, PipelineRejection> {
        let config = self.config.read().await.clone();
        let now = chrono::Utc::now().timestamp();

        // Step 1: Compute position size
        let size = self.sizer.compute_size(signal, ctx);
        debug!(amount = size.amount.value, reason = %size.reasoning, "sized order");

        if size.amount.value < config.min_trade_sol {
            return Err(PipelineRejection::SizeTooSmall {
                amount: size.amount.value,
                min: config.min_trade_sol,
            });
        }

        // Step 2: Estimate slippage
        let slippage = self.slippage_estimator.estimate(
            &signal.token_mint,
            &size.amount,
            match signal.action {
                shared_types::types::SignalAction::Buy => factor_core::Direction::Buy,
                shared_types::types::SignalAction::Sell => factor_core::Direction::Sell,
                _ => factor_core::Direction::Hold,
            },
        );
        debug!(estimated_bps = slippage.estimated_bps, model = %slippage.model, "slippage estimated");

        // Step 3: Check profitability
        let profitability =
            self.profitability_filter
                .is_profitable(signal, &slippage, &ctx.cost_model);

        if !profitability.is_profitable && config.require_positive_ev {
            return Err(PipelineRejection::NotProfitable {
                expected_profit_bps: profitability.expected_profit_bps,
                threshold: config.min_expected_profit_bps,
            });
        }

        // Step 4: Build validated order
        let order = ValidatedOrder {
            order_id: uuid::Uuid::new_v4().to_string(),
            token_mint: signal.token_mint.clone(),
            token_symbol: signal.token_symbol.clone(),
            direction: match signal.action {
                shared_types::types::SignalAction::Buy => factor_core::Direction::Buy,
                shared_types::types::SignalAction::Sell => factor_core::Direction::Sell,
                _ => factor_core::Direction::Hold,
            },
            amount: Amount::sol(size.amount.value),
            price_at_signal: signal.price_at_signal,
            confidence: signal.confidence,
            estimated_slippage_bps: slippage.estimated_bps,
            estimated_total_cost_bps: profitability.total_cost_bps,
            profitability_margin_bps: profitability.expected_profit_bps,
            max_slippage_bps: config.max_slippage_bps,
            urgency: signal.urgency,
            execution_backend: self.backend.name().to_string(),
            signal_id: signal.signal_id.clone(),
            contributing_factors: contributing_factors.to_vec(),
            chain: None,
        };

        // Step 5: Execute
        let exec_result = self.backend.execute(&order).await;

        if !exec_result.success {
            let error = exec_result.error.clone().unwrap_or_default();
            warn!(order_id = %order.order_id, error = %error, "execution failed");

            // Record failed execution in history
            let entry = ExecutionHistoryEntry {
                order_id: order.order_id.clone(),
                timestamp: now,
                token_mint: order.token_mint.clone(),
                direction: order.direction,
                intended_price: order.price_at_signal,
                fill_price: None,
                slippage_bps: 0.0,
                total_cost_bps: 0.0,
                fill_quality: 0.0,
                latency_ms: exec_result.execution_time_ms,
                tx_signature: None,
                status: ExecutionStatus::Failed,
                amount: Amount::sol(order.amount.value),
                backend: order.execution_backend.clone(),
            };
            self.history.write().await.push(entry);

            return Err(PipelineRejection::BackendError(error));
        }

        // Step 6: Post-trade validation
        let report = self.validator.validate(&order, &exec_result);

        info!(
            order_id = %order.order_id,
            fill_quality = report.fill_quality,
            slippage_bps = report.slippage_bps,
            latency_ms = report.latency_ms,
            "trade executed"
        );

        // Step 7: Record attribution and history
        self.attribution.write().await.record(&report);

        let entry = ExecutionHistoryEntry {
            order_id: order.order_id.clone(),
            timestamp: now,
            token_mint: order.token_mint.clone(),
            direction: order.direction,
            intended_price: order.price_at_signal,
            fill_price: exec_result.fill_price,
            slippage_bps: report.slippage_bps,
            total_cost_bps: report.total_cost_bps,
            fill_quality: report.fill_quality,
            latency_ms: report.latency_ms,
            tx_signature: exec_result.tx_signature.clone(),
            status: ExecutionStatus::Filled,
            amount: Amount::sol(order.amount.value),
            backend: order.execution_backend.clone(),
        };
        self.history.write().await.push(entry.clone());

        Ok(PipelineResult {
            order,
            execution: exec_result,
            report,
            history_entry: entry,
        })
    }

    /// Get execution history (most recent first).
    pub async fn history(&self, limit: usize) -> Vec<ExecutionHistoryEntry> {
        let h = self.history.read().await;
        h.iter().rev().take(limit).cloned().collect()
    }

    /// Get aggregated execution quality metrics.
    pub async fn attribution(&self) -> ExecutionAttribution {
        self.attribution.read().await.clone()
    }

    /// Get current config.
    pub async fn get_config(&self) -> ExecutionPipelineConfig {
        self.config.read().await.clone()
    }

    /// Hot-reload config.
    pub async fn update_config(&self, config: ExecutionPipelineConfig) {
        *self.config.write().await = config;
    }

    /// Backend name.
    pub fn backend_name(&self) -> &str {
        self.backend.name()
    }
}
