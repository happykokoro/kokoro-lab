use crate::AppState;
use factor_core::{FactorInput, FactorInputType};

/// Parse Polymarket market data from stream:polymarket into FactorInput.
pub(crate) fn parse_polymarket_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    // Extract condition_id as the token_mint equivalent
    let condition_id = value.get("condition_id")?.as_str()?.to_string();
    let timestamp = value
        .get("timestamp_ms")
        .and_then(|t| t.as_i64())
        .or_else(|| {
            value.get("end_date").and_then(|d| {
                chrono::DateTime::parse_from_rfc3339(d.as_str()?)
                    .ok()
                    .map(|dt| dt.timestamp())
            })
        })
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    Some(FactorInput {
        input_type: FactorInputType::PredictionMarket,
        token_mint: condition_id,
        timestamp,
        payload: value,
        chain: Some("polygon".to_string()),
    })
}
