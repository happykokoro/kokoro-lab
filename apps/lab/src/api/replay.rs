use crate::api::backtest::helpers::resolve_jsonl_path;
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
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub(crate) struct ReplayRunRequest {
    /// Strategy TOML content (inline from canvas serializer)
    pub toml_content: String,
    /// Data source configuration
    pub source: ReplaySource,
    /// Max ticks to process (0 = all)
    pub max_ticks: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum ReplaySource {
    #[serde(rename = "file")]
    File { path: String },
    #[serde(rename = "scenario")]
    Scenario {
        name: String,
        steps: u64,
        token_mint: Option<String>,
    },
}

#[derive(Debug, Serialize)]
pub(crate) struct ReplayRunResponse {
    pub ticks: Vec<TickSnapshot>,
    pub summary: ReplaySummary,
}

#[derive(Debug, Serialize)]
pub(crate) struct TickSnapshot {
    pub tick: usize,
    pub timestamp: f64,
    pub price: f64,
    pub direction: Option<String>,
    pub confidence: f64,
    pub model_stress: Option<f64>,
    pub spectral_magnitude: Option<f64>,
    pub gate_blocked: bool,
    pub order_flow_momentum: Option<f64>,
    pub whale_pressure: Option<f64>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ReplaySummary {
    pub total_ticks: usize,
    pub total_events: usize,
}

pub(crate) async fn run_replay_api(
    State(_state): State<Arc<AppState>>,
    Json(req): Json<ReplayRunRequest>,
) -> Result<Response, AppError> {
    let max_ticks = req.max_ticks.unwrap_or(0);
    if max_ticks > 10_000 {
        return Err(AppError::validation("max_ticks must be <= 10000"));
    }
    let steps_limit: u64 = if max_ticks > 0 {
        max_ticks as u64
    } else {
        10_000
    };

    // Write inline TOML to a temp file for AppState initialization
    let tmp_dir = std::env::temp_dir();
    let unique_id = Uuid::new_v4();
    let tmp_strategy = tmp_dir.join(format!("canvas_replay_{}.toml", unique_id));
    tokio::fs::write(&tmp_strategy, &req.toml_content)
        .await
        .map_err(|e| AppError::internal(format!("failed to write temp strategy: {}", e)))?;

    let strategy_path = tmp_strategy.to_string_lossy().to_string();

    // Resolve JSONL path from source
    let allowed_dir = std::path::Path::new("/tmp/lab-replay");
    let (jsonl_path, is_generated) = match req.source {
        ReplaySource::File { ref path } => {
            let canonical = std::fs::canonicalize(path)
                .map_err(|e| AppError::bad_request(format!("invalid file path: {}", e)))?;
            if !canonical.starts_with(allowed_dir) {
                return Err(AppError::bad_request(
                    "file path must be within /tmp/lab-replay/".to_string(),
                ));
            }
            (canonical.to_string_lossy().to_string(), false)
        }
        ReplaySource::Scenario {
            ref name,
            steps,
            ref token_mint,
        } => {
            let capped_steps = steps.min(steps_limit);
            let mint = token_mint.as_deref().unwrap_or(DEFAULT_SYNTHETIC_MINT);
            let path = resolve_jsonl_path(&None, &Some(name.clone()), mint, capped_steps)
                .map_err(|e| AppError::internal(format!("failed to resolve scenario: {}", e)))?;
            (path, true)
        }
    };

    let cleanup = |strategy: &str, jsonl: &str, generated: bool| {
        std::fs::remove_file(strategy).ok();
        if generated {
            std::fs::remove_file(jsonl).ok();
        }
    };

    // Create fresh state with inline strategy
    let no_filters = FactorFilters {
        enable: None,
        disable: None,
    };
    let replay_state = match AppState::new_with_auto_execute(&strategy_path, &no_filters).await {
        Ok(s) => Arc::new(s),
        Err(e) => {
            cleanup(&strategy_path, &jsonl_path, is_generated);
            return Err(AppError::internal(format!(
                "failed to init replay state: {}",
                e
            )));
        }
    };

    // Set up diagnostics collection via temp file
    let diag_path = tmp_dir.join(format!("canvas_diag_{}.jsonl", unique_id));
    let diag_path_str = diag_path.to_string_lossy().to_string();

    let opts = replay::ReplayOpts {
        output_json: true,
        detail_log: None,
        diagnostics_file: Some(diag_path_str.clone()),
        output_tier: OutputTier::Full,
    };

    if let Err(e) = replay::run_replay(replay_state.clone(), &jsonl_path, &opts).await {
        cleanup(&strategy_path, &jsonl_path, is_generated);
        std::fs::remove_file(&diag_path).ok();
        return Err(AppError::internal(format!("replay failed: {}", e)));
    }

    // Read diagnostics JSONL and convert to tick snapshots
    let ticks = parse_diagnostics_file(&diag_path_str, max_ticks);
    let total_ticks = ticks.len();

    // Cleanup temp files
    cleanup(&strategy_path, &jsonl_path, is_generated);
    std::fs::remove_file(&diag_path).ok();

    let response = ReplayRunResponse {
        summary: ReplaySummary {
            total_ticks,
            total_events: total_ticks,
        },
        ticks,
    };

    Ok((StatusCode::OK, Json(response)).into_response())
}

fn parse_diagnostics_file(path: &str, max_ticks: usize) -> Vec<TickSnapshot> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let reader = std::io::BufReader::new(file);
    use std::io::BufRead;

    let mut ticks = Vec::new();
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };
        let value: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let tick = TickSnapshot {
            tick: value
                .get("tick_num")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
            timestamp: value
                .get("timestamp")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            price: value.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0),
            direction: value
                .get("direction")
                .and_then(|v| v.as_str())
                .map(String::from),
            confidence: value
                .get("confidence")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            model_stress: value
                .get("signal_model_stress")
                .and_then(|v| v.as_f64()),
            spectral_magnitude: value
                .get("signal_spectral_magnitude")
                .and_then(|v| v.as_f64()),
            gate_blocked: value
                .get("convergence_block")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            order_flow_momentum: value
                .get("signal_order_flow_momentum")
                .and_then(|v| v.as_f64()),
            whale_pressure: value
                .get("signal_whale_pressure")
                .and_then(|v| v.as_f64()),
        };
        ticks.push(tick);

        if max_ticks > 0 && ticks.len() >= max_ticks {
            break;
        }
    }
    ticks
}
