use super::responses::{
    ExpertEntry, ExpertWeightsResponse, PredictionResult, PredictionResultsResponse,
    PredictionsResponse,
};
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

pub(crate) async fn get_predictions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let store = state.prediction_store().lock().await;
    let now = chrono::Utc::now().timestamp();
    let predictions = store.due_for_validation(now + 86400); // all within 24h
    let count = predictions.len();
    Json(PredictionsResponse { predictions, count })
}

pub(crate) async fn get_prediction_results(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let scorecards = state.attribution().all_scorecards();
    let results: Vec<_> = scorecards
        .iter()
        .filter(|c| c.predictions_made > 0)
        .map(|c| PredictionResult {
            factor: c.factor_name.clone(),
            predictions_made: c.predictions_made,
            directional_accuracy: c.directional_accuracy(),
            mae: c.mae(),
            rmse: c.rmse(),
            calibration: c.calibration(),
        })
        .collect();
    let count = results.len();
    Json(PredictionResultsResponse { results, count })
}

pub(crate) async fn get_expert_weights(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let experts = state.experts().lock().await;
    let weights = experts.weights();
    let names = experts.expert_names();
    let entries: Vec<_> = names
        .iter()
        .zip(weights.iter())
        .map(|(name, &weight)| ExpertEntry {
            expert: name.clone(),
            weight,
        })
        .collect();
    let count = entries.len();
    Json(ExpertWeightsResponse {
        experts: entries,
        count,
    })
}
