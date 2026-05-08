use anyhow::Result;
use attribution::AttributionTracker;
use blackboard::new_shared_blackboard;
use composer::{Composer, Strategy};
use correlation::CorrelationMonitor;
use decision_trace::TraceStore;
use event_store::EventStore;
use prediction::{ConformalWrapper, ExpertAggregator, PredictionStore};
use risk::{FactorCircuitBreaker, MarketContext, PositionStore, RiskManager, RiskManagerConfig};
use std::ops::Deref;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use tracing::info;

use crate::alerts::config::AlertConfigStore;
use crate::api::backtest::BacktestJobQueue;
use crate::config::LabConfig;
use crate::core_state::CoreState;
use crate::sse::SSEBus;
use crate::tenant::TenantManager;

// ══════════════════════════════════════════════════════════════════
//  Convergence History (for /api/diagnostics/convergence-history)
// ══════════════════════════════════════════════════════════════════

#[typeshare::typeshare]
#[derive(Debug, Clone, serde::Serialize)]
pub struct ConvergenceEvent {
    #[typeshare(serialized_as = "number")]
    pub timestamp: i64,
    pub model_stress: f64,
    pub spectral_magnitude: f64,
    pub gate_blocked: bool,
    #[typeshare(serialized_as = "number")]
    pub signals_suppressed: u64,
}

// ══════════════════════════════════════════════════════════════════
//  Chart Data Types (for /api/price-history and /api/equity-curve)
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, serde::Serialize)]
pub struct PricePoint {
    #[serde(rename = "time")]
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EquityPoint {
    pub timestamp: i64,
    pub equity: f64,
}

use crate::exec_factory;
use crate::factory::build_pipeline;
use crate::simulation;

// ══════════════════════════════════════════════════════════════════
//  Factor Filters (CLI → build_pipeline)
// ══════════════════════════════════════════════════════════════════

pub struct FactorFilters {
    pub enable: Option<Vec<String>>,
    pub disable: Option<Vec<String>>,
}

// ══════════════════════════════════════════════════════════════════
//  Lab Mode
// ══════════════════════════════════════════════════════════════════

#[typeshare::typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LabMode {
    Solo,
    Paired,
    #[default]
    Multi,
    Backtest,
    Simulation,
}

// ══════════════════════════════════════════════════════════════════
//  Domain Subsystem Structs
// ══════════════════════════════════════════════════════════════════

pub struct PredictionState {
    pub store: Mutex<PredictionStore>,
    pub conformal: Mutex<ConformalWrapper>,
    pub experts: Mutex<ExpertAggregator>,
}

pub struct ObservabilityState {
    pub event_store: Option<Arc<EventStore>>,
    pub trace_store: Arc<TraceStore>,
    pub correlation: Arc<CorrelationMonitor>,
    pub attribution: Arc<AttributionTracker>,
    pub convergence_history: Mutex<Vec<ConvergenceEvent>>,
    pub price_history: Mutex<Vec<PricePoint>>,
    pub equity_history: Mutex<Vec<EquityPoint>>,
}

pub struct BacktestState {
    pub queue: BacktestJobQueue,
}

pub struct ExtensionState {
    pub tenants: TenantManager,
    pub wasm_factors: factor_wasm::WasmFactorStore,
    pub consensus_store: Arc<factor_consensus::ContributionStore>,
    pub universe: Arc<universe::TokenUniverseEngine>,
    pub profiles: Arc<universe::ProfileRegistry>,
}

pub struct IntelState {
    pub whale_tracker: onchain_intel::WhaleTracker,
    pub smart_money_tracker: onchain_intel::SmartMoneyTracker,
    pub token_flow_analyzer: onchain_intel::TokenFlowAnalyzer,
    pub cluster_detector: onchain_intel::WalletClusterDetector,
    pub transactions: Mutex<Vec<onchain_intel::Transaction>>,
    pub wallet_profiles: Mutex<Vec<onchain_intel::WalletProfile>>,
}

pub struct InfraState {
    pub sse_bus: SSEBus,
    pub alert_config: Arc<AlertConfigStore>,
    pub db_pool: Option<kokoro_db::DbPool>,
}

pub struct CopilotState {
    pub api_key: Option<String>,
    pub trace_analyzer: copilot::TraceAnalyzer,
    pub factor_advisor: copilot::FactorAdvisor,
    pub strategy_generator: copilot::StrategyGenerator,
    pub risk_explainer: copilot::RiskExplainer,
    pub history: Mutex<Vec<copilot::CopilotMessage>>,
}

// ══════════════════════════════════════════════════════════════════
//  Lab State (extends CoreState with Lab-specific fields)
// ══════════════════════════════════════════════════════════════════

pub struct LabState {
    pub core: CoreState,
    pub config: LabConfig,
    // Domain subsystems
    pub prediction: PredictionState,
    pub observability: ObservabilityState,
    pub backtest: BacktestState,
    pub extensions: ExtensionState,
    pub infra: InfraState,
    pub intel: IntelState,
    pub copilot: CopilotState,
    // Trading state (flat — hot-path fields accessed every tick)
    pub signals: dashmap::DashMap<String, factor_core::AlphaSignal>,
    pub pending_signals: dashmap::DashMap<String, factor_core::ComposedSignal>,
    pub positions: dashmap::DashMap<String, shared::types::Position>,
    pub tracked_wallets: dashmap::DashMap<String, shared::types::TrackedWallet>,
    pub paper_executor: simulation::PaperExecutor,
    pub execution_pipeline: Option<execution::ExecutionPipeline>,
}

/// Deref to CoreState so existing code accessing core fields works unchanged.
impl Deref for LabState {
    type Target = CoreState;
    fn deref(&self) -> &CoreState {
        &self.core
    }
}

/// Backward-compatible type alias.
pub type AppState = LabState;

// Re-export shared SOPS helper for use within lab modules.
pub use shared::sops::decrypt_strategy_if_needed;

impl LabState {
    /// Append to event store with warning on failure (no-op if event store is None).
    pub fn log_event(&self, event_type: event_store::EventType, data: serde_json::Value) {
        if let Some(es) = &self.observability.event_store {
            if let Err(e) = es.append(event_type, data) {
                tracing::warn!("event store append failed: {e}");
            }
        }
    }

    // ── Backwards-compatible accessors (use subsystem.field in new code) ──

    pub fn prediction_store(&self) -> &Mutex<PredictionStore> {
        &self.prediction.store
    }
    pub fn conformal(&self) -> &Mutex<ConformalWrapper> {
        &self.prediction.conformal
    }
    pub fn experts(&self) -> &Mutex<ExpertAggregator> {
        &self.prediction.experts
    }
    pub fn event_store(&self) -> &Option<Arc<EventStore>> {
        &self.observability.event_store
    }
    pub fn trace_store(&self) -> &Arc<TraceStore> {
        &self.observability.trace_store
    }
    pub fn correlation(&self) -> &Arc<CorrelationMonitor> {
        &self.observability.correlation
    }
    pub fn attribution(&self) -> &Arc<AttributionTracker> {
        &self.observability.attribution
    }
    pub fn convergence_history(&self) -> &Mutex<Vec<ConvergenceEvent>> {
        &self.observability.convergence_history
    }
    pub fn price_history(&self) -> &Mutex<Vec<PricePoint>> {
        &self.observability.price_history
    }
    pub fn equity_history(&self) -> &Mutex<Vec<EquityPoint>> {
        &self.observability.equity_history
    }
    pub fn sse_bus(&self) -> &SSEBus {
        &self.infra.sse_bus
    }
    pub fn alert_config(&self) -> &Arc<AlertConfigStore> {
        &self.infra.alert_config
    }
    pub fn backtest_queue(&self) -> &BacktestJobQueue {
        &self.backtest.queue
    }
    pub fn db_pool(&self) -> &Option<kokoro_db::DbPool> {
        &self.infra.db_pool
    }
    pub fn tenants(&self) -> &TenantManager {
        &self.extensions.tenants
    }
    pub fn wasm_factors(&self) -> &factor_wasm::WasmFactorStore {
        &self.extensions.wasm_factors
    }
    pub fn consensus_store(&self) -> &Arc<factor_consensus::ContributionStore> {
        &self.extensions.consensus_store
    }
    pub fn universe(&self) -> &Arc<universe::TokenUniverseEngine> {
        &self.extensions.universe
    }
    pub fn profiles(&self) -> &Arc<universe::ProfileRegistry> {
        &self.extensions.profiles
    }
    pub fn copilot(&self) -> &CopilotState {
        &self.copilot
    }

    pub async fn new(strategy_path: &str, filters: &FactorFilters) -> Result<Self> {
        Self::build(strategy_path, false, filters).await
    }

    pub async fn new_with_auto_execute(
        strategy_path: &str,
        filters: &FactorFilters,
    ) -> Result<Self> {
        Self::build(strategy_path, true, filters).await
    }

    async fn build(
        strategy_path: &str,
        auto_execute: bool,
        filters: &FactorFilters,
    ) -> Result<Self> {
        let config = LabConfig::from_env();
        info!("Lab config: {:?}", config);

        let strategy_content = decrypt_strategy_if_needed(strategy_path).await?;
        let strategy = Strategy::from_toml(&strategy_content)?;

        let correlation_threshold = strategy.composition.correlation_warning_threshold;

        let event_store_path = std::env::var("EVENT_STORE_PATH")
            .unwrap_or_else(|_| "data/lab-events.jsonl".to_string());
        if let Some(parent) = std::path::Path::new(&event_store_path).parent() {
            if let Err(e) = tokio::fs::create_dir_all(parent).await {
                tracing::warn!(
                    "Failed to create event store directory {}: {e}",
                    parent.display()
                );
            }
        }

        // Build pipeline with factors enabled in strategy + CLI filters
        let pipeline = build_pipeline(
            &strategy,
            filters.enable.as_deref(),
            filters.disable.as_deref(),
        );
        let factor_count = pipeline.factor_count();
        let factor_names = pipeline.factor_names().join(", ");

        // Build composer
        let composer = Composer::new(strategy.clone());

        // Build risk manager from strategy risk config
        let risk_config = RiskManagerConfig {
            max_open_positions: strategy.risk.max_open_positions as usize,
            max_position_size: strategy.risk.max_position,
            denomination: "SOL".to_string(),
            max_exposure_per_token_pct: config.max_exposure_per_token_pct,
            max_trades_per_hour: config.max_trades_per_hour,
            min_confidence_override: config.min_confidence_override,
            auto_execute,
            approval_ttl_secs: config.approval_ttl_secs as i64,
            stop_loss_pct: strategy.risk.stop_loss_pct / 100.0, // strategy uses -15.0, risk uses -0.15
            take_profit_pct: strategy.risk.take_profit_pct / 100.0,
            slippage_tolerance_pct: config.slippage_tolerance_pct,
            adaptive: Default::default(),
            asset_class_limits: Default::default(),
        };
        let risk_positions = Arc::new(PositionStore::new(
            risk_config.stop_loss_pct,
            risk_config.take_profit_pct,
        ));
        let risk_manager = Arc::new(RiskManager::new(risk_config, risk_positions.clone()));

        let circuit_breaker = Arc::new(FactorCircuitBreaker::new(config.circuit_breaker_threshold));

        // Build execution pipeline from TOML (optional — falls back to paper_executor if not found)
        let exec_config_path = std::env::var("EXECUTION_CONFIG_PATH")
            .unwrap_or_else(|_| "strategies/lab/execution.toml".to_string());
        let execution_pipeline = match exec_factory::load_execution_config(&exec_config_path) {
            Ok(config) => {
                match exec_factory::build_execution_pipeline(&config) {
                    Ok(pipeline) => {
                        info!("Execution pipeline loaded from {}", exec_config_path);
                        Some(pipeline)
                    }
                    Err(e) => {
                        tracing::warn!("Failed to build execution pipeline: {}, falling back to paper executor", e);
                        None
                    }
                }
            }
            Err(e) => {
                tracing::warn!(
                    "No execution config at {}: {}, using paper executor",
                    exec_config_path,
                    e
                );
                None
            }
        };

        // Initialize PostgreSQL pool (optional)
        let db_pool = match kokoro_db::create_pool().await {
            Ok(pool) => {
                if let Some(ref p) = pool {
                    if let Err(e) = kokoro_db::pool::run_migrations(p).await {
                        tracing::warn!("Failed to run DB migrations: {e}");
                    }
                }
                pool
            }
            Err(e) => {
                tracing::warn!("Failed to connect to PostgreSQL: {e}");
                None
            }
        };

        info!(
            "Pipeline initialized: {} factors [{}]{}",
            factor_count,
            factor_names,
            if db_pool.is_some() {
                " + PostgreSQL"
            } else {
                ""
            }
        );

        let profiles = Arc::new(universe::ProfileRegistry::new());
        let universe_engine = Arc::new(universe::TokenUniverseEngine::new(
            profiles.clone(),
            universe::UniverseConfig::default(),
        ));

        let copilot_api_key = std::env::var("COPILOT_API_KEY").ok();
        if copilot_api_key.is_some() {
            info!("Copilot API key configured — AI chat enabled");
        }

        Ok(Self {
            core: CoreState {
                mode: LabMode::Multi,
                strategy: RwLock::new(strategy),
                strategy_path: strategy_path.to_string(),
                blackboard: new_shared_blackboard(),
                pipeline: Mutex::new(pipeline),
                composer: RwLock::new(composer),
                risk_manager,
                risk_positions,
                circuit_breaker,
                market_context: RwLock::new(MarketContext::default()),
                active_signals: signal_store::SignalStore::new(),
            },
            prediction: PredictionState {
                store: Mutex::new(PredictionStore::new()),
                conformal: Mutex::new(ConformalWrapper::default()),
                experts: Mutex::new(ExpertAggregator::new(vec![], config.expert_learning_rate)),
            },
            observability: ObservabilityState {
                event_store: Some(Arc::new(EventStore::open(&event_store_path)?)),
                trace_store: Arc::new(TraceStore::new(config.trace_capacity)),
                correlation: Arc::new(CorrelationMonitor::new(correlation_threshold)),
                attribution: Arc::new(AttributionTracker::new()),
                convergence_history: Mutex::new(Vec::new()),
                price_history: Mutex::new(Vec::new()),
                equity_history: Mutex::new(Vec::new()),
            },
            backtest: BacktestState {
                queue: BacktestJobQueue::new(config.backtest_workers),
            },
            extensions: ExtensionState {
                tenants: TenantManager::new(correlation_threshold),
                wasm_factors: factor_wasm::WasmFactorStore::new(Default::default()),
                consensus_store: Arc::new(factor_consensus::ContributionStore::new(
                    config.consensus_window_secs as i64,
                )),
                universe: universe_engine,
                profiles,
            },
            config,
            intel: IntelState {
                whale_tracker: onchain_intel::WhaleTracker::default(),
                smart_money_tracker: onchain_intel::SmartMoneyTracker::default(),
                token_flow_analyzer: onchain_intel::TokenFlowAnalyzer::default(),
                cluster_detector: onchain_intel::WalletClusterDetector::default(),
                transactions: Mutex::new(Vec::new()),
                wallet_profiles: Mutex::new(Vec::new()),
            },
            infra: InfraState {
                sse_bus: SSEBus::new(),
                alert_config: Arc::new(AlertConfigStore::load().await),
                db_pool,
            },
            copilot: CopilotState {
                api_key: copilot_api_key,
                trace_analyzer: copilot::TraceAnalyzer::new(),
                factor_advisor: copilot::FactorAdvisor::new(),
                strategy_generator: copilot::StrategyGenerator::new(),
                risk_explainer: copilot::RiskExplainer::new(),
                history: Mutex::new(Vec::new()),
            },
            signals: dashmap::DashMap::new(),
            pending_signals: dashmap::DashMap::new(),
            positions: dashmap::DashMap::new(),
            tracked_wallets: dashmap::DashMap::new(),
            paper_executor: simulation::PaperExecutor::new(),
            execution_pipeline,
        })
    }
}
