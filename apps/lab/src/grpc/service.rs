use crate::output_tier::OutputTier;
use crate::state::FactorFilters;
use crate::AppState;
use kokoro_proto::artifact as artifact_proto;
use kokoro_proto::common;
use kokoro_proto::lab::{
    lab_service_server::LabService, ExportArtifactRequest, FactorStatus, GetDiagnosticsRequest,
    GetDiagnosticsResponse, GetFactorsRequest, GetFactorsResponse, GetPositionsRequest,
    GetPositionsResponse, GetPredictionsRequest, GetPredictionsResponse, GetSignalsRequest,
    GetSignalsResponse, PredictionResult, ReloadStrategyRequest, ReloadStrategyResponse,
    RunBacktestRequest, RunBacktestResponse, StreamSignalsRequest, UploadDataChunk,
    UploadDataResponse,
};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use tonic::{Request, Response, Status};

use super::conversions;

pub struct LabServiceImpl {
    state: Arc<AppState>,
}

impl LabServiceImpl {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }
}

#[tonic::async_trait]
impl LabService for LabServiceImpl {
    async fn get_signals(
        &self,
        _request: Request<GetSignalsRequest>,
    ) -> Result<Response<GetSignalsResponse>, Status> {
        let signals: Vec<common::ComposedSignal> = self
            .state
            .pending_signals
            .iter()
            .map(|entry| conversions::composed_signal_to_proto(entry.value()))
            .collect();

        Ok(Response::new(GetSignalsResponse { signals }))
    }

    async fn get_positions(
        &self,
        request: Request<GetPositionsRequest>,
    ) -> Result<Response<GetPositionsResponse>, Status> {
        let filter = request.into_inner().status_filter;

        let positions: Vec<common::Position> = self
            .state
            .positions
            .iter()
            .filter(|entry| {
                if let Some(ref f) = filter {
                    match f.as_str() {
                        "open" => entry.value().status == shared::types::PositionStatus::Open,
                        "closed" => entry.value().status != shared::types::PositionStatus::Open,
                        _ => true,
                    }
                } else {
                    true
                }
            })
            .map(|entry| conversions::position_to_proto(entry.value()))
            .collect();

        Ok(Response::new(GetPositionsResponse { positions }))
    }

    async fn get_factors(
        &self,
        _request: Request<GetFactorsRequest>,
    ) -> Result<Response<GetFactorsResponse>, Status> {
        let strategy = self.state.strategy.read().await;
        let scorecards = self.state.attribution().all_scorecards();

        let factors: Vec<FactorStatus> = strategy
            .factors
            .iter()
            .map(|f| {
                let scorecard = scorecards.iter().find(|s| s.factor_name == f.name);
                let config = common::FactorConfig {
                    name: f.name.clone(),
                    enabled: f.enabled,
                    scope: f.scope.clone(),
                    role: conversions::factor_role_to_proto(f.role),
                    weight: f.weight,
                    ttl_seconds: f.ttl_seconds,
                    circuit_breaker_consecutive_losses: f.circuit_breaker_consecutive_losses,
                    risk_budget_pct: f.risk_budget_pct,
                    params_json: serde_json::to_string(&f.params).unwrap_or_default(),
                };
                FactorStatus {
                    config: Some(config),
                    warmup_complete: true,
                    signals_produced: scorecard.map(|s| s.total_signals).unwrap_or(0),
                    last_confidence: scorecard.map(|s| s.avg_confidence),
                    last_signal_timestamp_ms: 0,
                }
            })
            .collect();

        Ok(Response::new(GetFactorsResponse { factors }))
    }

    // ── RPC 1: get_predictions ──────────────────────────────────────

    async fn get_predictions(
        &self,
        request: Request<GetPredictionsRequest>,
    ) -> Result<Response<GetPredictionsResponse>, Status> {
        let req = request.into_inner();
        let store = self.state.prediction_store().lock().await;
        let now = chrono::Utc::now().timestamp();
        let predictions = store.due_for_validation(now + 86400);

        let results: Vec<PredictionResult> = predictions
            .iter()
            .filter(|p| {
                if let Some(ref mint) = req.token_mint {
                    p.token_mint == *mint
                } else {
                    true
                }
            })
            .filter(|p| {
                if let Some(horizon) = req.horizon_secs {
                    p.horizon_secs == Some(horizon)
                } else {
                    true
                }
            })
            .map(|p| PredictionResult {
                token_mint: p.token_mint.clone(),
                factor_name: p.factor_name.clone(),
                horizon_secs: p.horizon_secs.unwrap_or(0),
                predicted_price: p.predicted_price,
                // Validation fields are stubs until prediction validation is wired
                actual_price: 0.0,
                error_pct: 0.0,
                timestamp_ms: p.created_at * 1000,
                direction_correct: false,
            })
            .collect();

        Ok(Response::new(GetPredictionsResponse { results }))
    }

    // ── RPC 2: stream_signals ───────────────────────────────────────

    type StreamSignalsStream =
        tokio_stream::wrappers::ReceiverStream<Result<common::ComposedSignal, Status>>;

    async fn stream_signals(
        &self,
        _request: Request<StreamSignalsRequest>,
    ) -> Result<Response<Self::StreamSignalsStream>, Status> {
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        let state = self.state.clone();

        // TODO: Switch to broadcast channel for multi-subscriber support
        tokio::spawn(async move {
            const MAX_DEDUP_KEYS: usize = 1000;
            let mut seen_set = HashSet::new();
            let mut seen_order = VecDeque::new();
            loop {
                for entry in state.pending_signals.iter() {
                    let key = entry.key().clone();
                    if seen_set.insert(key.clone()) {
                        seen_order.push_back(key);
                        if seen_order.len() > MAX_DEDUP_KEYS {
                            if let Some(oldest) = seen_order.pop_front() {
                                seen_set.remove(&oldest);
                            }
                        }
                        let proto = conversions::composed_signal_to_proto(entry.value());
                        if tx.send(Ok(proto)).await.is_err() {
                            return;
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        });

        Ok(Response::new(tokio_stream::wrappers::ReceiverStream::new(
            rx,
        )))
    }

    // ── RPC 3: export_artifact ──────────────────────────────────────

    async fn export_artifact(
        &self,
        _request: Request<ExportArtifactRequest>,
    ) -> Result<Response<artifact_proto::StrategyArtifact>, Status> {
        let strategy = self.state.strategy.read().await;
        let art = artifact::strategy_to_artifact(&strategy, "latest");
        Ok(Response::new(art))
    }

    // ── RPC 4: validate_artifact ────────────────────────────────────

    async fn validate_artifact(
        &self,
        request: Request<artifact_proto::StrategyArtifact>,
    ) -> Result<Response<artifact_proto::ValidationResult>, Status> {
        let art = request.into_inner();
        let result = artifact::validate_artifact(&art);
        Ok(Response::new(result.to_proto()))
    }

    // ── RPC 5: run_backtest ─────────────────────────────────────────

    async fn run_backtest(
        &self,
        request: Request<RunBacktestRequest>,
    ) -> Result<Response<RunBacktestResponse>, Status> {
        let req = request.into_inner();
        let scenario = if req.scenario.is_empty() {
            "crash".to_string()
        } else {
            req.scenario
        };
        let steps = req.steps.unwrap_or(120) as u64;
        let token_mint = req
            .token_mint
            .unwrap_or_else(|| "SYNTHxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx".to_string());

        // Determine JSONL path: user-provided file or generated scenario
        let (jsonl_path, is_generated) = if let Some(ref data_file) = req.data_file {
            if data_file.is_empty() {
                return Err(Status::invalid_argument("data_file is empty"));
            }
            let canonical = std::fs::canonicalize(data_file)
                .map_err(|e| Status::invalid_argument(format!("invalid data_file: {}", e)))?;
            let allowed = std::path::Path::new("/tmp/lab-replay");
            if !canonical.starts_with(allowed) {
                return Err(Status::permission_denied(
                    "data_file must be within /tmp/lab-replay/",
                ));
            }
            (canonical.to_string_lossy().to_string(), false)
        } else {
            let mut tmp = tempfile::NamedTempFile::with_suffix(".jsonl")
                .map_err(|e| Status::internal(format!("failed to create temp file: {}", e)))?;
            crate::replay::generate_scenario_to(&scenario, &token_mint, steps, 60, &mut tmp, None)
                .map_err(|e| {
                    Status::invalid_argument(format!("scenario generation failed: {}", e))
                })?;
            let path = tmp
                .into_temp_path()
                .keep()
                .map_err(|e| Status::internal(format!("failed to persist temp file: {}", e)))?;
            (path.to_string_lossy().to_string(), true)
        };

        let cleanup = |path: &str, generated: bool| {
            if generated {
                std::fs::remove_file(path).ok();
            }
        };

        let strategy_path = self.state.strategy_path.clone();
        let no_filters = FactorFilters {
            enable: None,
            disable: None,
        };
        let backtest_state =
            match AppState::new_with_auto_execute(&strategy_path, &no_filters).await {
                Ok(s) => Arc::new(s),
                Err(e) => {
                    cleanup(&jsonl_path, is_generated);
                    return Err(Status::internal(format!(
                        "failed to init backtest state: {}",
                        e
                    )));
                }
            };

        let opts = crate::replay::ReplayOpts {
            output_json: true,
            detail_log: None,
            diagnostics_file: None,
            output_tier: OutputTier::Full,
        };
        if let Err(e) = crate::replay::run_replay(backtest_state.clone(), &jsonl_path, &opts).await
        {
            cleanup(&jsonl_path, is_generated);
            return Err(Status::internal(format!("replay failed: {}", e)));
        }

        let results = crate::replay::collect_results(&backtest_state, None, &[], &[]).await;
        cleanup(&jsonl_path, is_generated);

        // Extract summary fields from the JSON results
        let total_trades = results
            .get("total_trades")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let total_pnl = results
            .get("total_pnl")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let win_rate = results
            .get("win_rate")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let max_drawdown = results
            .get("max_drawdown")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let sharpe_ratio = results
            .get("sharpe_ratio")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);

        Ok(Response::new(RunBacktestResponse {
            total_trades,
            total_pnl,
            win_rate,
            max_drawdown,
            sharpe_ratio,
            trades: vec![],
        }))
    }

    // ── RPC 6: upload_data ──────────────────────────────────────────

    async fn upload_data(
        &self,
        request: Request<tonic::Streaming<UploadDataChunk>>,
    ) -> Result<Response<UploadDataResponse>, Status> {
        const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024; // 100 MB

        let mut stream = request.into_inner();
        let mut buffer = Vec::new();
        let mut filename = String::new();
        let mut total_bytes: usize = 0;

        while let Some(chunk) = stream
            .message()
            .await
            .map_err(|e| Status::internal(e.to_string()))?
        {
            if filename.is_empty() && !chunk.filename.is_empty() {
                filename = chunk.filename;
            }
            total_bytes += chunk.data.len();
            if total_bytes > MAX_UPLOAD_BYTES {
                return Err(Status::invalid_argument(format!(
                    "upload exceeds maximum size of {} MB",
                    MAX_UPLOAD_BYTES / (1024 * 1024)
                )));
            }
            buffer.extend_from_slice(&chunk.data);
        }

        let events_parsed = buffer
            .split(|&b| b == b'\n')
            .filter(|line| !line.is_empty())
            .filter(|line| serde_json::from_slice::<serde_json::Value>(line).is_ok())
            .count() as u64;

        let data_id = uuid::Uuid::new_v4().to_string();
        let save_path = format!("/tmp/lab-replay/{}.jsonl", data_id);
        std::fs::create_dir_all("/tmp/lab-replay")
            .map_err(|e| Status::internal(format!("failed to create dir: {}", e)))?;
        std::fs::write(&save_path, &buffer)
            .map_err(|e| Status::internal(format!("failed to save: {}", e)))?;

        Ok(Response::new(UploadDataResponse {
            events_parsed,
            data_id,
        }))
    }

    // ── RPC 7: reload_strategy ──────────────────────────────────────

    async fn reload_strategy(
        &self,
        request: Request<ReloadStrategyRequest>,
    ) -> Result<Response<ReloadStrategyResponse>, Status> {
        let req = request.into_inner();
        let path = req
            .strategy_path
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.state.strategy_path.clone());

        // Path traversal protection: resolve to canonical path and verify it's
        // within the strategies directory (same pattern as run_backtest).
        let strategies_dir = std::path::Path::new("strategies");
        let canonical_strategies =
            std::fs::canonicalize(strategies_dir).unwrap_or_else(|_| strategies_dir.to_path_buf());
        let canonical_path = std::fs::canonicalize(&path)
            .map_err(|e| Status::invalid_argument(format!("invalid strategy path: {}", e)))?;
        if !canonical_path.starts_with(&canonical_strategies) {
            return Err(Status::permission_denied(
                "strategy_path must be within the strategies/ directory",
            ));
        }

        match tokio::fs::read_to_string(&path).await {
            Ok(content) => match composer::Strategy::from_toml(&content) {
                Ok(new_strategy) => {
                    *self.state.strategy.write().await = new_strategy;
                    Ok(Response::new(ReloadStrategyResponse {
                        success: true,
                        message: format!("Strategy reloaded from {}", path),
                    }))
                }
                Err(e) => Ok(Response::new(ReloadStrategyResponse {
                    success: false,
                    message: format!("Invalid strategy TOML: {}", e),
                })),
            },
            Err(e) => Ok(Response::new(ReloadStrategyResponse {
                success: false,
                message: format!("Failed to read {}: {}", path, e),
            })),
        }
    }

    // ── get_diagnostics ─────────────────────────────────────────────

    async fn get_diagnostics(
        &self,
        _request: Request<GetDiagnosticsRequest>,
    ) -> Result<Response<GetDiagnosticsResponse>, Status> {
        // Extract hierarchical-filters metadata from active_signals
        let hf_meta = self
            .state
            .active_signals
            .iter()
            .find(|entry| entry.value().factor_name == "hierarchical-filters")
            .map(|entry| entry.value().metadata.clone());

        let filter_state_json = hf_meta
            .as_ref()
            .and_then(|m| m.get("filter_state_matrix"))
            .map(|v| v.to_string())
            .unwrap_or_else(|| "{}".to_string());

        let confidence_json = hf_meta
            .as_ref()
            .and_then(|m| m.get("confidence_breakdown"))
            .map(|v| v.to_string())
            .unwrap_or_else(|| "{}".to_string());

        let predictions_json = hf_meta
            .as_ref()
            .and_then(|m| m.get("prediction_diagnostics"))
            .map(|v| v.to_string())
            .unwrap_or_else(|| "[]".to_string());

        let convergence_json = {
            let history = self.state.convergence_history().lock().await;
            serde_json::to_string(&*history).unwrap_or_else(|_| "[]".to_string())
        };

        Ok(Response::new(GetDiagnosticsResponse {
            filter_state_json,
            confidence_json,
            predictions_json,
            convergence_json,
        }))
    }
}
