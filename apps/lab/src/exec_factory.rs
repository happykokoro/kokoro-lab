use std::collections::HashMap;

use anyhow::Result;
use exec_paper::{PaperBackend, PaperSlippageEstimator, SlippageModel};
use execution::{
    ConfidenceScaledSizer, DefaultPostTradeValidator, ExecutionPipeline, ExecutionPipelineConfig,
    FixedSizer, KellySizer, MinProfitFilter, VolatilityAdjustedSizer,
};
use serde::Deserialize;
use tracing::info;

// ── TOML config types ──

#[derive(Debug, Deserialize)]
pub struct ExecutionToml {
    pub execution: ExecutionSection,
}

#[derive(Debug, Deserialize)]
pub struct ExecutionSection {
    pub backend: String,
    pub auto_execute: bool,
    pub sizer: SizerConfig,
    pub slippage: SlippageConfig,
    pub costs: CostsConfig,
    pub profitability: ProfitabilityConfig,
    pub retry: RetryConfig,
}

#[derive(Debug, Deserialize)]
pub struct SizerConfig {
    pub strategy: String,
    pub base_amount_sol: f64,
    #[serde(default = "default_kelly_max")]
    pub kelly_max_fraction: f64,
    #[serde(default = "default_min_trade")]
    pub min_trade_sol: f64,
    #[serde(default = "default_target_vol")]
    pub target_volatility: f64,
}

fn default_kelly_max() -> f64 {
    0.25
}
fn default_min_trade() -> f64 {
    0.01
}
fn default_target_vol() -> f64 {
    0.02
}

#[derive(Debug, Deserialize)]
pub struct SlippageConfig {
    pub model: String,
    #[serde(default = "default_fixed_bps")]
    pub fixed_bps: f64,
    #[serde(default = "default_linear_base")]
    pub linear_base_bps: f64,
    #[serde(default = "default_linear_factor")]
    pub linear_size_factor: f64,
    #[serde(default = "default_linear_max")]
    pub linear_max_bps: f64,
    #[serde(default = "default_depth_coeff")]
    pub depth_impact_coefficient: f64,
    #[serde(default = "default_max_acceptable")]
    pub max_acceptable_bps: u32,
}

fn default_fixed_bps() -> f64 {
    30.0
}
fn default_linear_base() -> f64 {
    10.0
}
fn default_linear_factor() -> f64 {
    10.0
}
fn default_linear_max() -> f64 {
    50.0
}
fn default_depth_coeff() -> f64 {
    15.0
}
fn default_max_acceptable() -> u32 {
    200
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct CostsConfig {
    pub dex_fee_bps: f64,
    pub jito_tip_lamports: u64,
    #[serde(default = "default_priority_fee")]
    pub priority_fee_lamports: u64,
    #[serde(default)]
    pub include_priority_fee: bool,
}

fn default_priority_fee() -> u64 {
    5_000
}

#[derive(Debug, Deserialize)]
pub struct ProfitabilityConfig {
    pub min_expected_profit_bps: f64,
    #[serde(default = "default_true")]
    pub require_positive_ev: bool,
}

fn default_true() -> bool {
    true
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct RetryConfig {
    pub max_retries: u32,
    #[serde(default)]
    pub blockhash_refresh: bool,
    #[serde(default = "default_requote_dev")]
    pub requote_max_deviation_pct: f64,
}

fn default_requote_dev() -> f64 {
    2.0
}

// ── Registry ──

type SizerFactory =
    Box<dyn Fn(&SizerConfig) -> Result<Box<dyn execution::OrderSizer>> + Send + Sync>;
type SlippageFactory = Box<dyn Fn(&SlippageConfig) -> Result<SlippageModel> + Send + Sync>;
type BackendFactory =
    Box<dyn Fn(SlippageModel) -> Result<Box<dyn execution::ExecutionBackend>> + Send + Sync>;

pub struct ExecutionRegistry {
    sizers: HashMap<String, SizerFactory>,
    slippage_models: HashMap<String, SlippageFactory>,
    backends: HashMap<String, BackendFactory>,
}

impl ExecutionRegistry {
    /// Create a registry with all built-in sizers, slippage models, and backends.
    pub fn new() -> Self {
        let mut r = Self {
            sizers: HashMap::new(),
            slippage_models: HashMap::new(),
            backends: HashMap::new(),
        };

        // Built-in sizers
        r.register_sizer("fixed", |cfg| {
            Ok(Box::new(FixedSizer::new(
                cfg.base_amount_sol,
                cfg.min_trade_sol,
            )))
        });
        r.register_sizer("confidence", |cfg| {
            Ok(Box::new(ConfidenceScaledSizer::new(
                cfg.base_amount_sol,
                cfg.min_trade_sol,
            )))
        });
        r.register_sizer("kelly", |cfg| {
            Ok(Box::new(KellySizer::new(
                cfg.base_amount_sol,
                cfg.kelly_max_fraction,
                cfg.min_trade_sol,
                0.5, // default win_rate, updated dynamically from attribution
                1.5, // default win/loss ratio
            )))
        });
        r.register_sizer("volatility", |cfg| {
            Ok(Box::new(VolatilityAdjustedSizer::new(
                cfg.base_amount_sol,
                cfg.min_trade_sol,
                cfg.target_volatility,
            )))
        });

        // Built-in slippage models
        r.register_slippage("fixed", |cfg| {
            Ok(SlippageModel::Fixed { bps: cfg.fixed_bps })
        });
        r.register_slippage("linear", |cfg| {
            Ok(SlippageModel::Linear {
                base_bps: cfg.linear_base_bps,
                size_factor: cfg.linear_size_factor,
                max_bps: cfg.linear_max_bps,
            })
        });
        r.register_slippage("depth-aware", |cfg| {
            Ok(SlippageModel::DepthAware {
                base_bps: cfg.linear_base_bps,
                impact_coefficient: cfg.depth_impact_coefficient,
                max_bps: cfg.linear_max_bps,
            })
        });

        // Built-in backends
        r.register_backend("paper", |slippage| {
            Ok(Box::new(PaperBackend::new(slippage)))
        });

        // Alpaca paper trading backend
        r.register_backend("alpaca-paper", |_slippage| {
            Ok(Box::new(exec_alpaca::AlpacaPaperBackend::default()))
        });

        // IB paper trading backend
        r.register_backend("ib-paper", |_slippage| {
            Ok(Box::new(exec_ib::IbPaperBackend::default()))
        });

        // Options paper trading backend (multi-leg via exec-options)
        r.register_backend("options-paper", |_slippage| {
            Ok(Box::new(OptionsPaperBackend::new()))
        });

        // Polymarket paper trading backend
        #[cfg(feature = "polymarket")]
        r.register_backend("polymarket-paper", |_slippage| {
            Ok(Box::new(
                polymarket_execution::PolymarketPaperBackend::default(),
            ))
        });

        // Polymarket CLOB live backend (requires live-signing feature)
        #[cfg(feature = "live-signing")]
        r.register_backend("polymarket-clob", |_slippage| {
            use std::sync::Arc;
            let clob_url = std::env::var("POLYMARKET_CLOB_URL")
                .unwrap_or_else(|_| "https://clob.polymarket.com".to_string());
            let api_key = std::env::var("POLYMARKET_API_KEY")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_KEY required"))?;
            let api_secret = std::env::var("POLYMARKET_API_SECRET")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_SECRET required"))?;
            let passphrase = std::env::var("POLYMARKET_API_PASSPHRASE")
                .map_err(|_| anyhow::anyhow!("POLYMARKET_API_PASSPHRASE required"))?;

            let signer = polymarket_execution::LiveSigner::from_env()
                .map_err(|e| anyhow::anyhow!("LiveSigner: {}", e))?;
            let wallet_address = signer.address().to_string();

            Ok(Box::new(polymarket_execution::ClobExecutor::new(
                clob_url,
                api_key,
                api_secret,
                passphrase,
                wallet_address,
                Box::new(signer),
                polymarket_execution::PolymarketCostModel::default(),
                Arc::new(polymarket_execution::OrderManager::new(50)),
            )))
        });

        r
    }

    pub fn register_sizer<F>(&mut self, name: &str, factory: F)
    where
        F: Fn(&SizerConfig) -> Result<Box<dyn execution::OrderSizer>> + Send + Sync + 'static,
    {
        self.sizers.insert(name.to_string(), Box::new(factory));
    }

    pub fn register_slippage<F>(&mut self, name: &str, factory: F)
    where
        F: Fn(&SlippageConfig) -> Result<SlippageModel> + Send + Sync + 'static,
    {
        self.slippage_models
            .insert(name.to_string(), Box::new(factory));
    }

    pub fn register_backend<F>(&mut self, name: &str, factory: F)
    where
        F: Fn(SlippageModel) -> Result<Box<dyn execution::ExecutionBackend>>
            + Send
            + Sync
            + 'static,
    {
        self.backends.insert(name.to_string(), Box::new(factory));
    }

    /// Build an ExecutionPipeline from parsed TOML config using registered factories.
    pub fn build_pipeline(&self, config: &ExecutionToml) -> Result<ExecutionPipeline> {
        let sec = &config.execution;

        let sizer_factory = self
            .sizers
            .get(&sec.sizer.strategy)
            .ok_or_else(|| anyhow::anyhow!("unknown sizer strategy: {}", sec.sizer.strategy))?;
        let sizer = sizer_factory(&sec.sizer)?;

        let slippage_factory = self
            .slippage_models
            .get(&sec.slippage.model)
            .ok_or_else(|| anyhow::anyhow!("unknown slippage model: {}", sec.slippage.model))?;
        let slippage_model = slippage_factory(&sec.slippage)?;

        let backend_factory = self
            .backends
            .get(&sec.backend)
            .ok_or_else(|| anyhow::anyhow!("backend '{}' not registered", sec.backend))?;
        let backend = backend_factory(slippage_model.clone())?;

        let slippage_estimator: Box<dyn execution::SlippageEstimator> =
            Box::new(PaperSlippageEstimator::new(slippage_model));

        let profitability_filter: Box<dyn execution::ProfitabilityFilter> = Box::new(
            MinProfitFilter::new(sec.profitability.min_expected_profit_bps),
        );

        let validator: Box<dyn execution::PostTradeValidator> = Box::new(DefaultPostTradeValidator);

        let pipeline_config = ExecutionPipelineConfig {
            backend: sec.backend.clone(),
            sizer_strategy: sec.sizer.strategy.clone(),
            slippage_model: sec.slippage.model.clone(),
            base_amount_sol: sec.sizer.base_amount_sol,
            min_trade_sol: sec.sizer.min_trade_sol,
            max_slippage_bps: sec.slippage.max_acceptable_bps,
            min_expected_profit_bps: sec.profitability.min_expected_profit_bps,
            require_positive_ev: sec.profitability.require_positive_ev,
            auto_execute: sec.auto_execute,
            max_retries: sec.retry.max_retries,
            dex_fee_bps: sec.costs.dex_fee_bps,
            jito_tip_lamports: sec.costs.jito_tip_lamports,
        };

        info!(
            backend = %sec.backend,
            sizer = %sec.sizer.strategy,
            slippage_model = %sec.slippage.model,
            "execution pipeline built"
        );

        Ok(ExecutionPipeline::new(
            sizer,
            slippage_estimator,
            profitability_filter,
            backend,
            validator,
            pipeline_config,
        ))
    }
}

// ── Options paper backend adapter ──

/// Thin wrapper adapting exec-options `OptionsExecutor` to the `execution::ExecutionBackend` trait.
/// Routes single-instrument option orders as single-leg operations through the paper executor.
struct OptionsPaperBackend {
    executor: exec_options::OptionsExecutor,
}

impl OptionsPaperBackend {
    fn new() -> Self {
        Self {
            executor: exec_options::OptionsExecutor::paper(),
        }
    }
}

#[async_trait::async_trait]
impl execution::ExecutionBackend for OptionsPaperBackend {
    async fn execute(
        &self,
        order: &execution::types::ValidatedOrder,
    ) -> execution::types::BackendExecutionResult {
        // Map the validated order to a single-leg options order for the paper executor.
        // For full multi-leg strategies, callers should use OptionsExecutor directly.
        let side = match order.direction {
            factor_core::Direction::Buy => exec_options::LegSide::Buy,
            factor_core::Direction::Sell | factor_core::Direction::Hold => {
                exec_options::LegSide::Sell
            }
        };
        let expiry = chrono::Utc::now().date_naive() + chrono::Duration::days(30);
        let leg = exec_options::OptionsLeg {
            option_type: quant_core::options::OptionType::Call,
            strike: order.price_at_signal,
            expiry,
            side,
            quantity: 1,
            limit_price: Some(order.price_at_signal * 0.05),
            exchange: None,
        };
        let mut multi_order = exec_options::MultiLegOrder {
            order_id: order.order_id.clone(),
            underlying: order.token_mint.clone(),
            strategy: exec_options::OptionsStrategy::Custom,
            legs: vec![leg],
            net_debit_credit: None,
            exchange: "SMART".to_string(),
        };

        let result = self.executor.execute(&mut multi_order).await;
        execution::types::BackendExecutionResult {
            success: result.success,
            tx_signature: Some(format!("options-paper-{}", order.order_id)),
            fill_price: result.net_fill_price,
            actual_slippage_bps: Some(10.0),
            execution_time_ms: result.execution_time_ms,
            error: result.error,
        }
    }

    async fn cancel(&self, _order_id: &str) -> bool {
        true
    }

    fn name(&self) -> &str {
        "options-paper"
    }
}

// ── Public helpers (backward-compatible) ──

/// Load execution config from TOML file.
pub fn load_execution_config(path: &str) -> Result<ExecutionToml> {
    let content = std::fs::read_to_string(path)?;
    let config: ExecutionToml = toml::from_str(&content)?;
    Ok(config)
}

/// Build an ExecutionPipeline from parsed TOML config (uses default registry).
pub fn build_execution_pipeline(config: &ExecutionToml) -> Result<ExecutionPipeline> {
    let registry = ExecutionRegistry::new();
    registry.build_pipeline(config)
}
