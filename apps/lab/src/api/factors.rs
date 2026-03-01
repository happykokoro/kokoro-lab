use super::error::AppError;
use super::responses::{FactorAccuracyResponse, FactorSummary, FactorsResponse, ScorecardResponse};
use super::validation::validate_factor_name;
use crate::AppState;
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};
use serde::Serialize;
use std::sync::Arc;

pub(crate) async fn get_factors(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let strategy = state.strategy.read().await;
    let scorecards = state.attribution().all_scorecards();
    let factors: Vec<_> = strategy
        .factors
        .iter()
        .map(|f| {
            let sc = scorecards.iter().find(|s| s.factor_name == f.name);
            FactorSummary {
                name: f.name.clone(),
                enabled: f.enabled,
                role: f.role,
                weight: f.weight,
                win_rate: sc.map(|s| s.win_rate()).unwrap_or(0.0),
                total_pnl: sc.map(|s| s.total_pnl_sol).unwrap_or(0.0),
                consecutive_losses: sc.map(|s| s.current_consecutive_losses).unwrap_or(0),
                total_signals: sc.map(|s| s.total_signals).unwrap_or(0),
                avg_confidence: sc.map(|s| s.avg_confidence).unwrap_or(0.0),
            }
        })
        .collect();
    Json(FactorsResponse { factors })
}

pub(crate) async fn get_factor_scorecard(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    validate_factor_name(&name)?;
    match state.attribution().scorecard(&name) {
        Some(card) => Ok(Json(ScorecardResponse { scorecard: card })),
        None => Err(AppError::not_found("factor not found")),
    }
}

pub(crate) async fn get_factor_accuracy(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    validate_factor_name(&name)?;
    match state.attribution().scorecard(&name) {
        Some(card) => Ok(Json(FactorAccuracyResponse {
            factor: name,
            predictions_made: card.predictions_made,
            directional_accuracy: card.directional_accuracy(),
            mae: card.mae(),
            rmse: card.rmse(),
            calibration: card.calibration(),
            predictions_correct_direction: card.predictions_correct_direction,
            predictions_within_bounds: card.predictions_within_bounds,
        })),
        None => Err(AppError::not_found("factor not found")),
    }
}

// ─── Factor Transparency Report ───────────────────────────────

#[derive(Serialize)]
struct TransparencyReport {
    factors: Vec<FactorTransparencyEntry>,
    correlation_matrix: Vec<CorrelationPair>,
    portfolio_summary: PortfolioSummary,
}

#[derive(Serialize)]
struct FactorTransparencyEntry {
    name: String,
    enabled: bool,
    role: String,
    weight: f64,
    total_pnl: f64,
    win_rate: f64,
    winning_trades: u64,
    losing_trades: u64,
    best_trade_pnl: f64,
    worst_trade_pnl: f64,
    total_signals: u64,
    signals_acted_on: u64,
    avg_confidence: f64,
    max_consecutive_losses: u32,
    predictions_made: u64,
    directional_accuracy: f64,
    mae: f64,
    calibration: f64,
    pnl_contribution_pct: f64,
    signal_volume_pct: f64,
}

#[derive(Serialize)]
struct CorrelationPair {
    factor_a: String,
    factor_b: String,
    correlation: f64,
    warning: bool,
}

#[derive(Serialize)]
struct PortfolioSummary {
    total_pnl: f64,
    total_trades: u64,
    total_signals: u64,
    overall_win_rate: f64,
    factors_enabled: usize,
    factors_total: usize,
}

pub(crate) async fn get_transparency_report(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let strategy = state.strategy.read().await;
    let scorecards = state.attribution().all_scorecards();

    let total_pnl: f64 = scorecards.iter().map(|s| s.total_pnl_sol.abs()).sum();
    let total_signals: u64 = scorecards.iter().map(|s| s.total_signals).sum();
    let total_wins: u64 = scorecards.iter().map(|s| s.winning_trades).sum();
    let total_losses: u64 = scorecards.iter().map(|s| s.losing_trades).sum();

    let factors: Vec<FactorTransparencyEntry> = strategy
        .factors
        .iter()
        .map(|f| {
            let sc = scorecards.iter().find(|s| s.factor_name == f.name);
            let pnl = sc.map(|s| s.total_pnl_sol).unwrap_or(0.0);
            let sigs = sc.map(|s| s.total_signals).unwrap_or(0);
            FactorTransparencyEntry {
                name: f.name.clone(),
                enabled: f.enabled,
                role: format!("{:?}", f.role),
                weight: f.weight,
                total_pnl: pnl,
                win_rate: sc.map(|s| s.win_rate()).unwrap_or(0.0),
                winning_trades: sc.map(|s| s.winning_trades).unwrap_or(0),
                losing_trades: sc.map(|s| s.losing_trades).unwrap_or(0),
                best_trade_pnl: sc.map(|s| s.best_trade_pnl).unwrap_or(0.0),
                worst_trade_pnl: sc.map(|s| s.worst_trade_pnl).unwrap_or(0.0),
                total_signals: sigs,
                signals_acted_on: sc.map(|s| s.signals_acted_on).unwrap_or(0),
                avg_confidence: sc.map(|s| s.avg_confidence).unwrap_or(0.0),
                max_consecutive_losses: sc.map(|s| s.max_consecutive_losses).unwrap_or(0),
                predictions_made: sc.map(|s| s.predictions_made).unwrap_or(0),
                directional_accuracy: sc.map(|s| s.directional_accuracy()).unwrap_or(0.0),
                mae: sc.map(|s| s.mae()).unwrap_or(0.0),
                calibration: sc.map(|s| s.calibration()).unwrap_or(0.0),
                pnl_contribution_pct: if total_pnl > 0.0 {
                    pnl.abs() / total_pnl * 100.0
                } else {
                    0.0
                },
                signal_volume_pct: if total_signals > 0 {
                    sigs as f64 / total_signals as f64 * 100.0
                } else {
                    0.0
                },
            }
        })
        .collect();

    let mut corr_pairs: Vec<CorrelationPair> = Vec::new();
    for token_mint in state.blackboard.keys() {
        let matrix = state.correlation().matrix(&token_mint);
        for entry in &matrix.entries {
            if entry.factor_a < entry.factor_b {
                corr_pairs.push(CorrelationPair {
                    factor_a: entry.factor_a.clone(),
                    factor_b: entry.factor_b.clone(),
                    correlation: entry.correlation,
                    warning: entry.warning,
                });
            }
        }
    }

    let portfolio_summary = PortfolioSummary {
        total_pnl: scorecards.iter().map(|s| s.total_pnl_sol).sum(),
        total_trades: total_wins + total_losses,
        total_signals,
        overall_win_rate: if total_wins + total_losses > 0 {
            total_wins as f64 / (total_wins + total_losses) as f64
        } else {
            0.0
        },
        factors_enabled: strategy.factors.iter().filter(|f| f.enabled).count(),
        factors_total: strategy.factors.len(),
    };

    Json(TransparencyReport {
        factors,
        correlation_matrix: corr_pairs,
        portfolio_summary,
    })
}
