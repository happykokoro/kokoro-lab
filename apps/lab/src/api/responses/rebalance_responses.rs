use serde::Serialize;
use typeshare::typeshare;

// ── Drift ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct DriftResponse {
    pub drift: rebalance::DriftAnalysis,
}

// ── Trade Plan ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct TradePlanResponse {
    pub plan: rebalance::TradePlan,
}

// ── Targets / Config ──

#[typeshare]
#[derive(Serialize)]
pub(crate) struct RebalanceConfigResponse {
    pub config: rebalance::RebalanceConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation_error: Option<String>,
}
