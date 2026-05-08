use crate::api::error::AppError;
use crate::api::DEFAULT_SYNTHETIC_MINT;
use crate::output_tier::OutputTier;
use crate::replay;
use crate::state::FactorFilters;
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::helpers::{cleanup_file, resolve_jsonl_path};

// ── Types ──

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub struct BacktestJob {
    pub id: String,
    pub status: JobStatus,
    pub scenario: Option<String>,
    pub token_mint: String,
    pub steps: u64,
    pub progress_current: u64,
    pub progress_total: u64,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
}

struct JobHandle {
    status: std::sync::RwLock<JobStatus>,
    scenario: Option<String>,
    token_mint: String,
    steps: u64,
    progress_current: AtomicU64,
    progress_total: AtomicU64,
    created_at: DateTime<Utc>,
    started_at: std::sync::RwLock<Option<DateTime<Utc>>>,
    completed_at: std::sync::RwLock<Option<DateTime<Utc>>>,
    error: std::sync::RwLock<Option<String>>,
    result: std::sync::RwLock<Option<serde_json::Value>>,
    cancel_token: CancellationToken,
}

impl JobHandle {
    fn to_job(&self, id: &str, include_result: bool) -> BacktestJob {
        BacktestJob {
            id: id.to_string(),
            status: *self.status.read().unwrap_or_else(|p| p.into_inner()),
            scenario: self.scenario.clone(),
            token_mint: self.token_mint.clone(),
            steps: self.steps,
            progress_current: self.progress_current.load(Ordering::Relaxed),
            progress_total: self.progress_total.load(Ordering::Relaxed),
            created_at: self.created_at,
            started_at: *self.started_at.read().unwrap_or_else(|p| p.into_inner()),
            completed_at: *self.completed_at.read().unwrap_or_else(|p| p.into_inner()),
            error: self.error.read().unwrap_or_else(|p| p.into_inner()).clone(),
            result: if include_result {
                self.result
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
            } else {
                None
            },
        }
    }
}

// ── Queue ──

pub struct BacktestJobQueue {
    jobs: DashMap<String, Arc<JobHandle>>,
    semaphore: Arc<Semaphore>,
    max_jobs_per_list: usize,
}

impl BacktestJobQueue {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            jobs: DashMap::new(),
            semaphore: Arc::new(Semaphore::new(max_concurrent)),
            max_jobs_per_list: 50,
        }
    }

    fn submit(&self, scenario: Option<String>, token_mint: String, steps: u64) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let handle = Arc::new(JobHandle {
            status: std::sync::RwLock::new(JobStatus::Queued),
            scenario,
            token_mint,
            steps,
            progress_current: AtomicU64::new(0),
            progress_total: AtomicU64::new(steps),
            created_at: Utc::now(),
            started_at: std::sync::RwLock::new(None),
            completed_at: std::sync::RwLock::new(None),
            error: std::sync::RwLock::new(None),
            result: std::sync::RwLock::new(None),
            cancel_token: CancellationToken::new(),
        });
        self.jobs.insert(id.clone(), handle);
        id
    }

    pub(super) fn get_job_handle(&self, id: &str) -> Option<BacktestJob> {
        self.jobs.get(id).map(|h| h.to_job(id, true))
    }

    fn list_jobs(&self) -> Vec<BacktestJob> {
        let mut jobs: Vec<BacktestJob> = self
            .jobs
            .iter()
            .map(|entry| entry.value().to_job(entry.key(), false))
            .collect();
        jobs.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        jobs.truncate(self.max_jobs_per_list);
        jobs
    }

    fn cancel_job(&self, id: &str) -> bool {
        if let Some(handle) = self.jobs.get(id) {
            let status = *handle.status.read().unwrap_or_else(|p| p.into_inner());
            if status == JobStatus::Queued || status == JobStatus::Running {
                handle.cancel_token.cancel();
                *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Cancelled;
                *handle
                    .completed_at
                    .write()
                    .unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());
                return true;
            }
        }
        false
    }
}

// ── Endpoints ──

#[derive(Debug, Deserialize)]
pub(crate) struct SubmitJobRequest {
    scenario: Option<String>,
    token_mint: Option<String>,
    steps: Option<u64>,
    file_path: Option<String>,
}

/// POST /api/backtest/submit — Submit a backtest job for async execution.
pub(crate) async fn submit_job(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SubmitJobRequest>,
) -> Result<impl IntoResponse, AppError> {
    let steps = req.steps.unwrap_or(120);
    if steps > 10_000 {
        return Err(AppError::validation("steps must be <= 10000"));
    }

    let token_mint = req
        .token_mint
        .unwrap_or_else(|| DEFAULT_SYNTHETIC_MINT.to_string());

    if req.scenario.is_none() && req.file_path.is_none() {
        return Err(AppError::bad_request(
            "provide either 'scenario' or 'file_path'",
        ));
    }

    let queue = state.backtest_queue();
    let job_id = queue.submit(req.scenario.clone(), token_mint.clone(), steps);

    let state_clone = state.clone();
    let job_id_clone = job_id.clone();
    let scenario = req.scenario.clone();
    let file_path = req.file_path.clone();
    let semaphore = queue.semaphore.clone();

    tokio::spawn(async move {
        run_job_worker(
            state_clone,
            job_id_clone,
            scenario,
            file_path,
            token_mint,
            steps,
            semaphore,
        )
        .await;
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "job_id": job_id })),
    ))
}

/// GET /api/backtest/jobs — List all backtest jobs.
pub(crate) async fn list_jobs(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(serde_json::json!({ "jobs": state.backtest_queue().list_jobs() }))
}

/// GET /api/backtest/jobs/{id} — Get a specific job with full results.
pub(crate) async fn get_job(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    match state.backtest_queue().get_job_handle(&id) {
        Some(job) => Ok(Json(job)),
        None => Err(AppError::not_found("job not found")),
    }
}

/// DELETE /api/backtest/jobs/{id} — Cancel a running or queued job.
pub(crate) async fn cancel_job(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    if state.backtest_queue().cancel_job(&id) {
        Ok(Json(serde_json::json!({ "cancelled": true })))
    } else {
        Err(AppError::bad_request("job not found or already completed"))
    }
}

// ── Worker ──

async fn run_job_worker(
    state: Arc<AppState>,
    job_id: String,
    scenario: Option<String>,
    file_path: Option<String>,
    token_mint: String,
    steps: u64,
    semaphore: Arc<Semaphore>,
) {
    let handle = match state.backtest_queue().jobs.get(&job_id) {
        Some(h) => h.clone(),
        None => return,
    };

    let _permit = match semaphore.acquire().await {
        Ok(p) => p,
        Err(_) => {
            *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Failed;
            *handle.error.write().unwrap_or_else(|p| p.into_inner()) =
                Some("semaphore closed".into());
            *handle
                .completed_at
                .write()
                .unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());
            return;
        }
    };

    if handle.cancel_token.is_cancelled() {
        return;
    }

    *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Running;
    *handle.started_at.write().unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());

    let is_generated = file_path.is_none();
    let jsonl_path = match resolve_jsonl_path(&file_path, &scenario, &token_mint, steps) {
        Ok(p) => p,
        Err(e) => {
            *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Failed;
            *handle.error.write().unwrap_or_else(|p| p.into_inner()) = Some(e.to_string());
            *handle
                .completed_at
                .write()
                .unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());
            return;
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
            cleanup_file(&jsonl_path, is_generated);
            *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Failed;
            *handle.error.write().unwrap_or_else(|p| p.into_inner()) =
                Some(format!("init failed: {e}"));
            *handle
                .completed_at
                .write()
                .unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());
            return;
        }
    };

    let opts = replay::ReplayOpts {
        output_json: true,
        detail_log: None,
        diagnostics_file: None,
        output_tier: OutputTier::Full,
    };

    let cancel = handle.cancel_token.clone();
    let replay_result = tokio::select! {
        result = async {
            let r = replay::run_replay(backtest_state.clone(), &jsonl_path, &opts).await;
            let price_len = backtest_state.price_history().lock().await.len() as u64;
            handle.progress_current.store(price_len.max(steps), Ordering::Relaxed);
            r
        } => result,
        _ = cancel.cancelled() => {
            cleanup_file(&jsonl_path, is_generated);
            return;
        }
    };

    match replay_result {
        Ok(()) => {
            let results = replay::collect_results(&backtest_state, None, &[], &[]).await;
            *handle.result.write().unwrap_or_else(|p| p.into_inner()) = Some(results);
            *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Completed;
            handle.progress_current.store(steps, Ordering::Relaxed);
        }
        Err(e) => {
            *handle.status.write().unwrap_or_else(|p| p.into_inner()) = JobStatus::Failed;
            *handle.error.write().unwrap_or_else(|p| p.into_inner()) =
                Some(format!("replay failed: {e}"));
        }
    }

    cleanup_file(&jsonl_path, is_generated);
    *handle
        .completed_at
        .write()
        .unwrap_or_else(|p| p.into_inner()) = Some(Utc::now());
}
