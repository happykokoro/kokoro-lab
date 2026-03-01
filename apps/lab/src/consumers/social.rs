use crate::AppState;
use factor_core::{FactorInput, FactorInputType};

/// Parse social sentiment data from stream:social-sentiment into FactorInput.
///
/// Expected payload format:
/// {
///   "symbol": "SOL",
///   "positive_ratio": 0.6,
///   "negative_ratio": 0.2,
///   "neutral_ratio": 0.2,
///   "message_volume": 150,
///   "velocity": 8.5,
///   "source": "twitter",
///   "timestamp": 1234567890
/// }
pub(crate) fn parse_social_input(
    _state: &AppState,
    value: serde_json::Value,
) -> Option<FactorInput> {
    let symbol = value
        .get("symbol")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            value
                .get("token_mint")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string())
        })?;

    let timestamp = value
        .get("timestamp")
        .and_then(|t| t.as_i64())
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    Some(FactorInput {
        input_type: FactorInputType::SocialSentiment,
        token_mint: symbol,
        timestamp,
        payload: value,
        chain: None,
    })
}
