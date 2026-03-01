use crate::api::error::AppError;
use crate::api::DEFAULT_SYNTHETIC_MINT;
use crate::output_tier::OutputTier;
use crate::replay;
use crate::state::FactorFilters;
use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::sync::Arc;

use super::helpers::resolve_jsonl_path;

#[derive(Debug, Deserialize)]
pub(crate) struct BacktestRequest {
    file_path: Option<String>,
    scenario: Option<String>,
    token_mint: Option<String>,
    steps: Option<u64>,
}

pub(crate) async fn run_backtest_endpoint(
    State(state): State<Arc<AppState>>,
    Json(req): Json<BacktestRequest>,
) -> Result<Response, AppError> {
    let steps = req.steps.unwrap_or(120);
    if steps > 10_000 {
        return Err(AppError::validation("steps must be <= 10000"));
    }

    let token_mint = req
        .token_mint
        .unwrap_or_else(|| DEFAULT_SYNTHETIC_MINT.to_string());
    let is_generated = req.file_path.is_none();

    let jsonl_path = resolve_jsonl_path(&req.file_path, &req.scenario, &token_mint, steps)?;

    let cleanup = |path: &str, generated: bool| {
        if generated {
            std::fs::remove_file(path).ok();
        }
    };

    let strategy_path = state.strategy_path.clone();
    let no_filters = FactorFilters {
        enable: None,
        disable: None,
    };
    let backtest_state = match AppState::new_with_auto_execute(&strategy_path, &no_filters).await {
        Ok(s) => Arc::new(s),
        Err(e) => {
            cleanup(&jsonl_path, is_generated);
            return Err(AppError::internal(format!(
                "failed to init backtest state: {}",
                e
            )));
        }
    };

    let opts = replay::ReplayOpts {
        output_json: true,
        detail_log: None,
        diagnostics_file: None,
        output_tier: OutputTier::Full,
    };
    if let Err(e) = replay::run_replay(backtest_state.clone(), &jsonl_path, &opts).await {
        cleanup(&jsonl_path, is_generated);
        return Err(AppError::internal(format!("replay failed: {}", e)));
    }

    let results = replay::collect_results(&backtest_state, None, &[], &[]).await;
    cleanup(&jsonl_path, is_generated);

    Ok((StatusCode::OK, Json(results)).into_response())
}
