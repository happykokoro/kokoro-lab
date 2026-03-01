use serde::Serialize;
use typeshare::typeshare;

use crate::state::{EquityPoint, LabMode, PricePoint};

// ── Health & Mode ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ModeResponse {
    pub mode: &'static str,
    pub lab_mode: LabMode,
}

// ── Metrics ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct MetricsResponse {
    #[typeshare(serialized_as = "number")]
    pub signals_count: usize,
    #[typeshare(serialized_as = "number")]
    pub pending_count: usize,
    #[typeshare(serialized_as = "number")]
    pub positions_count: usize,
    #[typeshare(serialized_as = "number")]
    pub events_count: u64,
    #[typeshare(serialized_as = "number")]
    pub traces_count: usize,
}

// ── Correlation ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct CorrelationResponse {
    pub matrices: Vec<correlation::CorrelationMatrix>,
}

// ── Traces ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct TracesResponse {
    pub traces: Vec<decision_trace::DecisionTrace>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

// ── Events ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct EventsResponse {
    pub events: Vec<event_store::Event>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct EventsErrorResponse {
    pub error: String,
    pub events: Vec<event_store::Event>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

// ── Wallets ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct WalletsResponse {
    pub wallets: Vec<shared::types::TrackedWallet>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
}

// ── Strategy ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct StrategyResponse {
    pub strategy: composer::Strategy,
    pub path: String,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct StrategyReloadResponse {
    pub reloaded: bool,
    pub strategy: String,
}

// ── Execution ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExecutionConfigResponse {
    pub config: Option<execution::ExecutionPipelineConfig>,
    pub backend: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExecutionReloadResponse {
    pub reloaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExecutionHistoryResponse {
    pub orders: Vec<execution::ExecutionHistoryEntry>,
    #[typeshare(serialized_as = "number")]
    pub count: usize,
    pub summary: Option<ExecutionSummary>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ExecutionSummary {
    pub avg_slippage_bps: f64,
    pub avg_latency_ms: f64,
    pub avg_fill_quality: f64,
    #[typeshare(serialized_as = "number")]
    pub total_executed: u64,
    pub total_cost_bps: f64,
}

// ── Microstructure ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct MicrostructureResponse {
    pub order_flow: serde_json::Value,
    pub whales: serde_json::Value,
    pub clusters: serde_json::Value,
    pub convergence: serde_json::Value,
    pub momentum_consensus: serde_json::Value,
}

// ── Chart Data ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct PriceHistoryResponse {
    pub candles: Vec<PricePoint>,
}

#[typeshare]
#[derive(Serialize)]
pub(crate) struct EquityCurveResponse {
    pub points: Vec<EquityPoint>,
}

// ── Backtest ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct ScenariosResponse {
    pub scenarios: Vec<super::super::backtest::ScenarioInfo>,
}

// ── Error ──

#[allow(dead_code)]
#[typeshare]
#[derive(Serialize)]
pub(crate) struct ErrorResponse {
    pub error: String,
}
