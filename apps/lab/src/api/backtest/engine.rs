use crate::api::error::AppError;
use crate::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use backtest_engine::{
    BacktestConfig as BtConfig, BacktestTrade, MonteCarloConfig, MonteCarloSimulator,
    ParameterOptimizer, ParameterRange, SearchStrategy, TradeDirection, WalkForwardAnalyzer,
    WalkForwardConfig,
};
use serde::Deserialize;
use std::sync::Arc;

use super::helpers::{build_momentum_generator, generate_price_bars};
use super::job_queue::JobStatus;

// ── Monte Carlo ──

#[derive(Debug, Deserialize)]
pub(crate) struct MonteCarloRequest {
    job_id: Option<String>,
    pnl_values: Option<Vec<f64>>,
    simulations: Option<usize>,
    _path_length: Option<usize>,
}

/// POST /api/backtest/monte-carlo — Run Monte Carlo simulation on trade results.
pub(crate) async fn monte_carlo_endpoint(
    State(state): State<Arc<AppState>>,
    Json(req): Json<MonteCarloRequest>,
) -> Result<impl IntoResponse, AppError> {
    let simulations = req.simulations.unwrap_or(1000).min(10_000);

    let trades = if let Some(values) = req.pnl_values {
        if values.is_empty() {
            return Err(AppError::bad_request("pnl_values must not be empty"));
        }
        if values.len() > 10_000 {
            return Err(AppError::bad_request(
                "pnl_values must have at most 10000 entries",
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(AppError::bad_request(
                "pnl_values must contain only finite numbers",
            ));
        }
        values
            .into_iter()
            .map(|pnl| BacktestTrade {
                entry_time: 0,
                exit_time: 0,
                direction: if pnl >= 0.0 {
                    TradeDirection::Buy
                } else {
                    TradeDirection::Sell
                },
                entry_price: 100.0,
                exit_price: 100.0 + pnl,
                size_sol: 1.0,
                pnl,
                pnl_pct: pnl / 100.0,
                factor_name: None,
            })
            .collect::<Vec<_>>()
    } else if let Some(job_id) = &req.job_id {
        extract_trades_from_job(&state, job_id)?
    } else {
        return Err(AppError::bad_request(
            "provide either 'job_id' or 'pnl_values'",
        ));
    };

    let config = MonteCarloConfig {
        num_simulations: simulations,
        initial_equity: 10.0,
        percentiles: vec![0.05, 0.25, 0.50, 0.75, 0.95],
    };
    let simulator = MonteCarloSimulator::new(config);
    let result = simulator.simulate(&trades);

    Ok(Json(serde_json::to_value(&result).unwrap_or_default()))
}

fn extract_trades_from_job(state: &AppState, job_id: &str) -> Result<Vec<BacktestTrade>, AppError> {
    let job = state
        .backtest_queue()
        .get_job_handle(job_id)
        .ok_or_else(|| AppError::not_found("job not found"))?;

    if job.status != JobStatus::Completed {
        return Err(AppError::bad_request("job must be completed"));
    }

    let result = job
        .result
        .as_ref()
        .ok_or_else(|| AppError::internal("job has no result"))?;

    let mut trades = Vec::new();

    if let Some(positions) = result.get("positions").and_then(|p| p.as_array()) {
        for pos in positions {
            if let Some(pnl) = pos.get("pnl_sol").and_then(|v| v.as_f64()) {
                trades.push(BacktestTrade {
                    entry_time: 0,
                    exit_time: 0,
                    direction: TradeDirection::Buy,
                    entry_price: 0.0,
                    exit_price: 0.0,
                    size_sol: pos
                        .get("amount_sol")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0),
                    pnl,
                    pnl_pct: 0.0,
                    factor_name: None,
                });
            }
        }
    }

    if trades.is_empty() {
        return Err(AppError::bad_request(
            "no trade P&L data found in job result",
        ));
    }

    Ok(trades)
}

// ── Parameter Optimization ──

#[derive(Debug, Deserialize)]
pub(crate) struct OptimizeRequest {
    scenario: String,
    steps: Option<usize>,
    parameters: Vec<ParamRangeInput>,
    strategy: Option<String>,
    iterations: Option<usize>,
    initial_equity: Option<f64>,
    slippage_bps: Option<u32>,
    position_size_pct: Option<f64>,
    stop_loss_pct: Option<f64>,
    take_profit_pct: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ParamRangeInput {
    name: String,
    min: f64,
    max: f64,
    step: f64,
}

/// POST /api/backtest/optimize — Run parameter optimization.
pub(crate) async fn optimize_endpoint(
    Json(req): Json<OptimizeRequest>,
) -> Result<impl IntoResponse, AppError> {
    let steps = req.steps.unwrap_or(500).min(5000);
    let bars = generate_price_bars(&req.scenario, steps)?;

    let ranges: Vec<ParameterRange> = req
        .parameters
        .into_iter()
        .map(|p| ParameterRange {
            name: p.name,
            min: p.min,
            max: p.max,
            step: p.step,
        })
        .collect();

    if ranges.is_empty() {
        return Err(AppError::bad_request(
            "at least one parameter range required",
        ));
    }

    let search_strategy = match req.strategy.as_deref() {
        Some("random") => SearchStrategy::Random {
            iterations: req.iterations.unwrap_or(100).min(1000),
        },
        _ => SearchStrategy::Grid,
    };

    let base_equity = req.initial_equity.unwrap_or(10.0);
    let base_slippage = req.slippage_bps.unwrap_or(10);
    let base_pos_size = req.position_size_pct.unwrap_or(0.05);
    let base_stop_loss = req.stop_loss_pct.unwrap_or(-0.03);
    let base_take_profit = req.take_profit_pct.unwrap_or(0.06);

    let optimizer = ParameterOptimizer::new(ranges, search_strategy);

    let result = optimizer.optimize(
        &bars,
        |params| {
            let mut config = BtConfig {
                initial_equity: base_equity,
                slippage_bps: base_slippage,
                fee_bps: 5,
                position_size_pct: base_pos_size,
                stop_loss_pct: Some(base_stop_loss),
                take_profit_pct: Some(base_take_profit),
            };
            for (name, val) in params {
                match name.as_str() {
                    "position_size_pct" => config.position_size_pct = *val,
                    "stop_loss_pct" => config.stop_loss_pct = Some(*val),
                    "take_profit_pct" => config.take_profit_pct = Some(*val),
                    "slippage_bps" => config.slippage_bps = *val as u32,
                    _ => {}
                }
            }
            config
        },
        |params| build_momentum_generator(params),
    );

    Ok(Json(serde_json::to_value(&result).unwrap_or_default()))
}

// ── Walk-Forward Analysis ──

#[derive(Debug, Deserialize)]
pub(crate) struct WalkForwardRequest {
    scenario: String,
    steps: Option<usize>,
    train_bars: Option<usize>,
    test_bars: Option<usize>,
    step_bars: Option<usize>,
    initial_equity: Option<f64>,
    position_size_pct: Option<f64>,
    stop_loss_pct: Option<f64>,
    take_profit_pct: Option<f64>,
}

/// POST /api/backtest/walk-forward — Run walk-forward analysis.
pub(crate) async fn walk_forward_endpoint(
    Json(req): Json<WalkForwardRequest>,
) -> Result<impl IntoResponse, AppError> {
    let steps = req.steps.unwrap_or(500).min(5000);
    let bars = generate_price_bars(&req.scenario, steps)?;

    let wf_config = WalkForwardConfig {
        train_bars: req.train_bars.unwrap_or(200).min(steps / 2),
        test_bars: req.test_bars.unwrap_or(50).min(steps / 4),
        step_bars: req.step_bars.unwrap_or(50).max(1),
    };

    let bt_config = BtConfig {
        initial_equity: req.initial_equity.unwrap_or(10.0),
        slippage_bps: 10,
        fee_bps: 5,
        position_size_pct: req.position_size_pct.unwrap_or(0.05),
        stop_loss_pct: req.stop_loss_pct,
        take_profit_pct: req.take_profit_pct,
    };

    let analyzer = WalkForwardAnalyzer::new(wf_config);
    let default_params = vec![
        ("short_period".to_string(), 5.0),
        ("long_period".to_string(), 20.0),
        ("threshold".to_string(), 0.6),
    ];

    let result = analyzer.analyze(&bars, &bt_config, |_train_bars| {
        build_momentum_generator(&default_params)
    });

    Ok(Json(serde_json::to_value(&result).unwrap_or_default()))
}
