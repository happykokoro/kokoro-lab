use super::error::AppError;
use super::responses::{ApproveResponse, PendingSignalsResponse, SignalsResponse};
use super::validation::{validate_signal_id, ListQuery};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

pub(crate) async fn get_signals(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListQuery>,
) -> Result<impl IntoResponse, AppError> {
    let limit = query.validated_limit()?;
    let offset = query.validated_offset();

    let all_signals: Vec<_> = state.signals.iter().map(|e| e.value().clone()).collect();
    let count = all_signals.len();
    let signals: Vec<_> = all_signals.into_iter().skip(offset).take(limit).collect();

    Ok(Json(SignalsResponse { signals, count }))
}

pub(crate) async fn get_pending_signals(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let pending: Vec<_> = state
        .pending_signals
        .iter()
        .map(|e| e.value().clone())
        .collect();
    let count = pending.len();
    Json(PendingSignalsResponse { pending, count })
}

pub(crate) async fn approve_signal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    validate_signal_id(&id)?;

    if let Some((_, signal)) = state.pending_signals.remove(&id) {
        if let Some(es) = &state.event_store() {
            es.append(
                event_store::EventType::Signal,
                json!({"action": "approved", "token": signal.token_mint, "direction": signal.direction}),
            )
            .ok();
        }
        // TODO(#302): Publish approved signal to StreamNames::APPROVED_SIGNALS via Redis.
        // Requires a Redis publish connection on AppState (see verdict_router.rs TODO).
        Ok(Json(ApproveResponse {
            approved: true,
            signal,
        })
        .into_response())
    } else {
        Err(AppError::not_found("signal not found"))
    }
}

pub(crate) async fn reject_signal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    validate_signal_id(&id)?;

    if let Some((_, signal)) = state.pending_signals.remove(&id) {
        if let Some(es) = &state.event_store() {
            es.append(
                event_store::EventType::Signal,
                json!({"action": "rejected", "token": signal.token_mint, "direction": signal.direction}),
            )
            .ok();
        }
        Ok(Json(json!({"rejected": true, "signal_id": id})).into_response())
    } else {
        Err(AppError::not_found("signal not found"))
    }
}

pub(crate) async fn get_approved_signals(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    // Approved signals are the ones in state.signals (already approved/processed)
    let signals: Vec<_> = state
        .signals
        .iter()
        .filter(|e| e.value().confidence > 0.0)
        .take(100)
        .map(|e| e.value().clone())
        .collect();
    let count = signals.len();
    Json(SignalsResponse { signals, count })
}
