use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct SignalsResponse {
    pub signals: Vec<factor_core::AlphaSignal>,
    pub count: usize,
}

#[derive(Serialize)]
pub(crate) struct PendingSignalsResponse {
    pub pending: Vec<factor_core::ComposedSignal>,
    pub count: usize,
}

#[derive(Serialize)]
pub(crate) struct ApproveResponse {
    pub approved: bool,
    pub signal: factor_core::ComposedSignal,
}
