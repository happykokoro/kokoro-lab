use crate::AppState;
use factor_core::{FactorInput, FactorInputType};

/// Parse equity bar data from stream:equity-bars into FactorInput.
pub(crate) fn parse_equity_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let symbol = value.get("symbol")?.as_str()?.to_string();
    let timestamp = value
        .get("timestamp")
        .and_then(|t| t.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp())
        .or_else(|| value.get("timestamp_ms").and_then(|t| t.as_i64()))
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    Some(FactorInput {
        input_type: FactorInputType::EquityBar,
        token_mint: symbol,
        timestamp,
        payload: value,
        chain: Some("alpaca".to_string()),
    })
}
