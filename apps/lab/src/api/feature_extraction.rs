use super::error::AppError;
use super::responses::{FeatureExtractionRequest, FeatureExtractionResponse, FeatureSummary};
use axum::{response::IntoResponse, Json};
use signal_core::features::FeatureExtractor;

const MAX_PRICES_LEN: usize = 10_000;

// POST /api/quant/features
pub(crate) async fn features_endpoint(
    Json(body): Json<FeatureExtractionRequest>,
) -> Result<impl IntoResponse, AppError> {
    let window = body.window.unwrap_or(20);
    let roc_lookback = body.roc_lookback.unwrap_or(5);
    let entropy_bins = body.entropy_bins.unwrap_or(10);

    if body.prices.len() > MAX_PRICES_LEN {
        return Err(AppError::bad_request(format!(
            "prices length {} exceeds maximum {MAX_PRICES_LEN}",
            body.prices.len()
        )));
    }

    let min_required = window.max(roc_lookback + 1);
    if body.prices.len() < min_required {
        return Err(AppError::bad_request(format!(
            "prices must contain at least {} observations (max(window={}, roc_lookback+1={}))",
            min_required,
            window,
            roc_lookback + 1,
        )));
    }

    let mut extractor = FeatureExtractor::new(window, roc_lookback, entropy_bins);
    let mut features = Vec::new();

    for &price in &body.prices {
        if let Some(fv) = extractor.update(price) {
            features.push(fv);
        }
    }

    if features.is_empty() {
        return Err(AppError::bad_request(
            "not enough data to produce feature vectors after warmup",
        ));
    }

    let n = features.len() as f64;
    let mean_entropy = features.iter().map(|f| f.normalized_entropy).sum::<f64>() / n;
    let mean_z_score = features.iter().map(|f| f.z_score).sum::<f64>() / n;
    let trend_strength = features.iter().map(|f| f.roc.abs()).sum::<f64>() / n;

    Ok(Json(FeatureExtractionResponse {
        features,
        summary: FeatureSummary {
            mean_entropy,
            mean_z_score,
            trend_strength,
        },
    }))
}
