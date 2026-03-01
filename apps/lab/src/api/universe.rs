use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

pub(crate) async fn get_universe_stats(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    Json(state.universe().stats())
}

pub(crate) async fn get_profiles(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let profiles = state.profiles().list_all();
    Json(profiles)
}

pub(crate) async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(mint): Path<String>,
) -> impl IntoResponse {
    match state.profiles().get(&mint) {
        Some(profile) => Json(profile).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
