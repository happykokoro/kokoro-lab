use super::responses::{EquityCurveResponse, PriceHistoryResponse};
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use std::sync::Arc;

pub(crate) async fn get_price_history(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let candles = state.price_history().lock().await;
    Json(PriceHistoryResponse {
        candles: candles.clone(),
    })
}

pub(crate) async fn get_equity_curve(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let points = state.equity_history().lock().await;
    Json(EquityCurveResponse {
        points: points.clone(),
    })
}
