use super::error::AppError;
use super::responses::{
    CorrelationResponse, EventsErrorResponse, EventsResponse, StrategyReloadResponse,
    StrategyResponse, TracesResponse, WalletsResponse,
};
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub(crate) struct ReloadRequest {
    toml_content: Option<String>,
    patches: Option<Vec<serde_json::Value>>,
}

pub(crate) async fn get_strategy(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let strategy = state.strategy.read().await;
    Json(StrategyResponse {
        strategy: strategy.clone(),
        path: state.strategy_path.clone(),
    })
}

pub(crate) async fn reload_strategy(
    State(state): State<Arc<AppState>>,
    body: Option<Json<ReloadRequest>>,
) -> Result<Response, AppError> {
    let req = body.map(|b| b.0);
    let has_patches = req.as_ref().is_some_and(|r| r.patches.is_some());
    let toml_content = req.and_then(|r| r.toml_content);

    if has_patches && toml_content.is_none() {
        return Err(AppError::bad_request(
            "patch-based param updates are not yet supported; send full toml_content instead"
                .to_string(),
        ));
    }

    let content = match toml_content {
        Some(inline) => inline,
        None => tokio::fs::read_to_string(&state.strategy_path)
            .await
            .map_err(|e| AppError::internal(format!("failed to read file: {}", e)))?,
    };

    let new_strategy = composer::Strategy::from_toml(&content)
        .map_err(|e| AppError::bad_request(format!("invalid strategy: {}", e)))?;

    let old_name = {
        let old = state.strategy.read().await;
        old.metadata.name.clone()
    };
    let new_name = new_strategy.metadata.name.clone();

    *state.strategy.write().await = new_strategy;

    state.log_event(
        event_store::EventType::StrategyReload,
        json!({"old": old_name, "new": new_name}),
    );

    Ok(Json(StrategyReloadResponse {
        reloaded: true,
        strategy: new_name,
    })
    .into_response())
}

pub(crate) async fn get_events(State(state): State<Arc<AppState>>) -> Result<Response, AppError> {
    let Some(es) = &state.event_store() else {
        return Ok(Json(EventsResponse {
            events: vec![],
            count: 0,
        })
        .into_response());
    };
    match es.query(None, None, None, Some(100)) {
        Ok(events) => {
            let count = events.len();
            Ok(Json(EventsResponse { events, count }).into_response())
        }
        Err(e) => Ok(Json(EventsErrorResponse {
            error: format!("{}", e),
            events: vec![],
            count: 0,
        })
        .into_response()),
    }
}

pub(crate) async fn get_tracked_wallets(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let wallets: Vec<_> = state
        .tracked_wallets
        .iter()
        .map(|e| e.value().clone())
        .collect();
    let count = wallets.len();
    Json(WalletsResponse { wallets, count })
}

pub(crate) async fn get_correlation(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let bb_keys = state.blackboard.keys();
    let token_mints: Vec<String> = bb_keys
        .iter()
        .filter(|k| k.starts_with("token:"))
        .map(|k| k.strip_prefix("token:").unwrap_or(k).to_string())
        .collect();

    let matrices: Vec<_> = token_mints
        .iter()
        .map(|t| state.correlation().matrix(t))
        .filter(|m| !m.entries.is_empty())
        .collect();

    Json(CorrelationResponse { matrices })
}

pub(crate) async fn get_traces(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let traces = state.trace_store().recent(50);
    let count = traces.len();
    Json(TracesResponse { traces, count })
}
