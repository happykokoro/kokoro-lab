use super::error::AppError;
use super::responses::{
    ExecutionConfigResponse, ExecutionHistoryResponse, ExecutionReloadResponse, ExecutionSummary,
};
use super::validation;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use std::sync::Arc;

pub(crate) async fn get_execution_config(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match &state.execution_pipeline {
        Some(pipeline) => {
            let config = pipeline.get_config().await;
            Json(ExecutionConfigResponse {
                config: Some(config),
                backend: pipeline.backend_name().to_string(),
                note: None,
            })
        }
        None => Json(ExecutionConfigResponse {
            config: None,
            backend: "paper (legacy)".to_string(),
            note: Some("no execution pipeline configured, using legacy paper executor".to_string()),
        }),
    }
}

pub(crate) async fn reload_execution_config(
    State(state): State<Arc<AppState>>,
) -> Result<Response, AppError> {
    match &state.execution_pipeline {
        Some(pipeline) => {
            let exec_config_path = std::env::var("EXECUTION_CONFIG_PATH")
                .unwrap_or_else(|_| "strategies/lab/execution.toml".to_string());
            match crate::exec_factory::load_execution_config(&exec_config_path) {
                Ok(config) => {
                    let sec = &config.execution;
                    let new_config = execution::ExecutionPipelineConfig {
                        backend: sec.backend.clone(),
                        sizer_strategy: sec.sizer.strategy.clone(),
                        slippage_model: sec.slippage.model.clone(),
                        base_amount_sol: sec.sizer.base_amount_sol,
                        min_trade_sol: sec.sizer.min_trade_sol,
                        max_slippage_bps: sec.slippage.max_acceptable_bps,
                        min_expected_profit_bps: sec.profitability.min_expected_profit_bps,
                        require_positive_ev: sec.profitability.require_positive_ev,
                        auto_execute: sec.auto_execute,
                        max_retries: sec.retry.max_retries,
                        dex_fee_bps: sec.costs.dex_fee_bps,
                        jito_tip_lamports: sec.costs.jito_tip_lamports,
                    };
                    pipeline.update_config(new_config).await;
                    Ok(Json(ExecutionReloadResponse {
                        reloaded: true,
                        note: None,
                    })
                    .into_response())
                }
                Err(e) => Err(AppError::bad_request(format!(
                    "failed to load config: {}",
                    e
                ))),
            }
        }
        None => Ok(Json(ExecutionReloadResponse {
            reloaded: false,
            note: Some("no execution pipeline to reload".to_string()),
        })
        .into_response()),
    }
}

pub(crate) async fn get_execution_history(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<validation::ExecutionHistoryQuery>,
) -> Result<impl IntoResponse, AppError> {
    let limit = query.validated_limit()?;
    Ok(match &state.execution_pipeline {
        Some(pipeline) => {
            let history = pipeline.history(limit).await;
            let attr = pipeline.attribution().await;
            let count = history.len();
            Json(ExecutionHistoryResponse {
                orders: history,
                count,
                summary: Some(ExecutionSummary {
                    avg_slippage_bps: attr.avg_slippage_bps,
                    avg_latency_ms: attr.avg_latency_ms,
                    avg_fill_quality: attr.avg_fill_quality,
                    total_executed: attr.total_executions,
                    total_cost_bps: attr.total_cost_bps,
                }),
            })
        }
        None => Json(ExecutionHistoryResponse {
            orders: vec![],
            count: 0,
            summary: None,
        }),
    })
}
