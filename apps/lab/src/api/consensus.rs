use super::error::AppError;
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use factor_consensus::{ConfidenceBucket, SignalContribution};
use serde::Deserialize;
use std::sync::Arc;

/// POST /api/consensus/contribute — Submit an anonymized signal contribution.
/// Users opt-in by calling this endpoint with their signal direction for a token.
pub(crate) async fn contribute(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ContributeRequest>,
) -> Result<impl IntoResponse, AppError> {
    // Validate direction
    let direction = match body.direction.to_lowercase().as_str() {
        "buy" | "bullish" => factor_core::Direction::Buy,
        "sell" | "bearish" => factor_core::Direction::Sell,
        "hold" | "neutral" => factor_core::Direction::Hold,
        _ => {
            return Err(AppError::bad_request(
                "direction must be buy, sell, or hold",
            ))
        }
    };

    // Bucket the confidence to preserve privacy
    let confidence = body.confidence.unwrap_or(0.5).clamp(0.0, 1.0);
    let bucket = ConfidenceBucket::from_confidence(confidence);

    // Generate anonymous hash from contributor_id + daily salt
    let daily_salt = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let contributor_hash = format!(
        "{:x}",
        md5_hash(&format!("{}:{}", body.contributor_id, daily_salt))
    );

    let contribution = SignalContribution {
        contributor_hash,
        token_mint: body.token_mint.clone(),
        direction,
        confidence_bucket: bucket,
        timestamp: chrono::Utc::now().timestamp(),
    };

    state.consensus_store().add(contribution);

    Ok(Json(serde_json::json!({
        "contributed": true,
        "token_mint": body.token_mint,
    })))
}

/// GET /api/consensus — Get current consensus for all tokens.
pub(crate) async fn get_consensus(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let config = factor_consensus::ConsensusConfig::default();
    let all = state.consensus_store().all_consensus(&config);

    Json(serde_json::json!({
        "tokens": all,
        "active_tokens": all.len(),
    }))
}

/// GET /api/consensus/tokens — Get list of tokens with active contributions.
pub(crate) async fn get_active_tokens(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let tokens = state.consensus_store().active_tokens();
    Json(serde_json::json!({
        "tokens": tokens,
        "count": tokens.len(),
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ContributeRequest {
    /// Opaque contributor identifier (will be hashed for privacy).
    contributor_id: String,
    /// Token mint address.
    token_mint: String,
    /// Signal direction: "buy", "sell", or "hold".
    direction: String,
    /// Optional confidence (0.0-1.0). Bucketed into low/medium/high.
    confidence: Option<f64>,
}

/// Simple hash for anonymization (not cryptographic — just for dedup/privacy).
fn md5_hash(input: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    input.hash(&mut hasher);
    hasher.finish()
}
