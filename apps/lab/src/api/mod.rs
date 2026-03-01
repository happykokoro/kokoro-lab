mod alerts;
pub(crate) mod backtest;
mod chart_data;
mod consensus;
mod copilot;
mod custom_factors;
mod diagnostics;
pub(crate) mod error;
mod execution;
mod factors;
mod feature_extraction;
mod intel;
mod metrics;
mod mev;
mod microstructure;
#[cfg(feature = "polymarket")]
mod polymarket;
mod positions;
mod quant;
mod predictions;
pub(crate) mod rate_limit;
mod rebalance;
pub(crate) mod replay;
pub(crate) mod responses;
mod session;
mod signals;
mod strategy;
mod stream;
mod timeseries;
mod tradfi;
mod universe;
pub(crate) mod validation;

use crate::AppState;
use axum::{
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};
use rate_limit::RateLimitLayer;
use responses::{HealthResponse, ModeResponse};
use std::sync::Arc;
use tower_http::cors::CorsLayer;

pub(crate) const DEFAULT_SYNTHETIC_MINT: &str = "SYNTHxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";

pub fn router(state: Arc<AppState>) -> Router {
    let mut app = Router::new()
        // --- Signals ---
        .nest(
            "/api/signals",
            Router::new()
                .route("/", get(signals::get_signals))
                .route("/pending", get(signals::get_pending_signals))
                .route("/approved", get(signals::get_approved_signals))
                .route("/{id}/approve", post(signals::approve_signal))
                .route("/{id}/reject", post(signals::reject_signal)),
        )
        // --- Positions ---
        .nest(
            "/api/positions",
            Router::new()
                .route("/", get(positions::get_positions))
                .route("/summary", get(positions::get_positions_summary))
                .route("/history", get(positions::get_position_history))
                .route("/tenant", get(positions::get_tenant_positions)),
        )
        // --- Factors ---
        .nest(
            "/api/factors",
            Router::new()
                .route("/", get(factors::get_factors))
                .route("/{name}/scorecard", get(factors::get_factor_scorecard))
                .route("/{name}/accuracy", get(factors::get_factor_accuracy)),
        )
        // --- Predictions ---
        .nest(
            "/api/predictions",
            Router::new()
                .route("/", get(predictions::get_predictions))
                .route("/results", get(predictions::get_prediction_results)),
        )
        // --- Backtest ---
        .nest(
            "/api/backtest",
            Router::new()
                .route("/", post(backtest::run_backtest_endpoint))
                .route("/scenarios", get(backtest::list_scenarios))
                .route("/submit", post(backtest::submit_job))
                .route("/jobs", get(backtest::list_jobs))
                .route("/jobs/{id}", get(backtest::get_job))
                .route("/jobs/{id}", delete(backtest::cancel_job))
                .route("/monte-carlo", post(backtest::monte_carlo_endpoint))
                .route("/optimize", post(backtest::optimize_endpoint))
                .route("/walk-forward", post(backtest::walk_forward_endpoint)),
        )
        // --- Execution ---
        .nest(
            "/api/execution",
            Router::new()
                .route("/config", get(execution::get_execution_config))
                .route("/reload", post(execution::reload_execution_config))
                .route("/history", get(execution::get_execution_history)),
        )
        // --- Diagnostics ---
        .nest(
            "/api/diagnostics",
            Router::new()
                .route("/filter-state", get(diagnostics::get_filter_state))
                .route("/confidence", get(diagnostics::get_confidence))
                .route("/predictions", get(diagnostics::get_predictions))
                .route(
                    "/convergence-history",
                    get(diagnostics::get_convergence_history),
                )
                .route("/tenants", get(diagnostics::get_tenant_info)),
        )
        // --- Rebalance ---
        .nest(
            "/api/rebalance",
            Router::new()
                .route("/drift", get(rebalance::get_drift))
                .route("/plan", post(rebalance::post_plan))
                .route("/targets", get(rebalance::get_targets))
                .route("/execute", post(rebalance::execute_plan)),
        )
        // --- Session ---
        .nest(
            "/api/session",
            Router::new()
                .route("/save", post(session::save_session))
                .route("/restore", get(session::restore_session)),
        )
        // --- Alerts ---
        .nest(
            "/api/alerts",
            Router::new()
                .route("/channels", get(alerts::get_channels))
                .route("/channels", post(alerts::upsert_channel))
                .route("/channels/{id}", delete(alerts::delete_channel))
                .route("/channels/{id}/test", post(alerts::test_channel))
                .route("/preferences", get(alerts::get_preferences))
                .route("/preferences", put(alerts::update_preferences))
                .route("/history", get(alerts::get_history)),
        )
        // --- Custom WASM Factors ---
        .nest(
            "/api/custom-factors",
            Router::new()
                .route("/", get(custom_factors::list_factors))
                .route("/upload", post(custom_factors::upload_factor))
                .route("/{id}", get(custom_factors::get_factor))
                .route("/{id}", delete(custom_factors::delete_factor)),
        )
        // --- Consensus ---
        .nest(
            "/api/consensus",
            Router::new()
                .route("/", get(consensus::get_consensus))
                .route("/contribute", post(consensus::contribute))
                .route("/tokens", get(consensus::get_active_tokens)),
        )
        // --- Universe ---
        .nest(
            "/api/universe",
            Router::new()
                .route("/stats", get(universe::get_universe_stats))
                .route("/profiles", get(universe::get_profiles))
                .route("/profiles/{mint}", get(universe::get_profile)),
        )
        // --- Traditional Markets ---
        .nest(
            "/api/tradfi",
            Router::new()
                .route("/positions", get(tradfi::get_positions))
                .route("/greeks", get(tradfi::get_greeks))
                .route("/risk", get(tradfi::get_risk))
                .route("/stress-test", get(tradfi::get_stress_test)),
        )
        // --- Quant Tools ---
        .nest(
            "/api/quant",
            Router::new()
                .route("/brier-score", post(quant::brier_score_endpoint))
                .route("/gbm", post(quant::gbm_endpoint))
                .route("/mc-option", post(quant::mc_option_endpoint))
                .route("/black-scholes", post(quant::bs_endpoint))
                .route("/fit-t", post(quant::fit_t_endpoint))
                .route("/markowitz", post(quant::markowitz_endpoint))
                .route("/efficient-frontier", post(quant::frontier_endpoint))
                .route("/copula-simulate", post(quant::copula_endpoint))
                // Timeseries analysis
                .route("/garch", post(timeseries::garch_endpoint))
                .route("/hurst", post(timeseries::hurst_endpoint))
                .route("/ewma", post(timeseries::ewma_endpoint))
                .route("/jump-detection", post(timeseries::jump_detection_endpoint))
                .route("/autocorrelation", post(timeseries::autocorrelation_endpoint))
                .route("/adf", post(timeseries::adf_endpoint))
                .route("/kmeans", post(timeseries::kmeans_endpoint))
                // Feature extraction (signal-core)
                .route("/features", post(feature_extraction::features_endpoint)),
        )
        // --- MEV ---
        .nest(
            "/api/mev",
            Router::new()
                .route("/bots", get(mev::get_bots))
                .route("/deploy", post(mev::deploy_bot))
                .route("/bots/{id}/stop", post(mev::stop_bot))
                .route("/bots/{id}/status", get(mev::bot_status))
                .route("/bots/{id}/opportunities", get(mev::bot_opportunities)),
        )
        // --- Intel ---
        .nest(
            "/api/intel",
            Router::new()
                .route("/whales", get(intel::get_whales))
                .route("/whales/{address}/profile", get(intel::get_whale_profile))
                .route("/smart-money", get(intel::get_smart_money))
                .route("/smart-money/wallets", get(intel::get_smart_money_wallets))
                .route("/token/{mint}/flow", get(intel::get_token_flow))
                .route("/clusters", get(intel::get_clusters)),
        )
        // --- Copilot ---
        .nest(
            "/api/copilot",
            Router::new()
                .route("/chat", post(copilot::chat))
                .route("/history", get(copilot::get_history))
                .route("/history", delete(copilot::clear_history))
                .route("/analyze-trace/{id}", post(copilot::analyze_trace))
                .route("/suggest-factors", post(copilot::suggest_factors))
                .route("/generate-strategy", post(copilot::generate_strategy)),
        )
        // --- Strategy & related ---
        .route("/api/strategy", get(strategy::get_strategy))
        .route("/api/strategy/reload", post(strategy::reload_strategy))
        .route("/api/correlation", get(strategy::get_correlation))
        .route("/api/traces", get(strategy::get_traces))
        .route("/api/events", get(strategy::get_events))
        .route("/api/tracked-wallets", get(strategy::get_tracked_wallets))
        // --- Replay ---
        .route("/api/replay/run", post(replay::run_replay_api))
        // --- Filter config (alias for diagnostics filter-state) ---
        .route("/api/filter-config", get(diagnostics::get_filter_state))
        .route("/api/filter-config", post(filter_config_update))
        // --- Swaps ---
        .route("/api/swaps", get(get_swaps))
        // --- Position close ---
        .route("/api/positions/{id}/close", post(close_position))
        // --- Wallet metrics ---
        .route("/api/metrics/wallets", get(get_wallet_metrics))
        // --- Chains ---
        .route("/api/chains", get(get_chains))
        .route("/api/chains/{id}", get(get_chain))
        // --- Arbitrage ---
        .route("/api/arbitrage/cross-chain", get(get_cross_chain_arb))
        // --- Ungrouped ---
        .route("/api/mode", get(get_mode))
        .route("/health", get(health))
        .route("/api/stats", get(universe::get_universe_stats))
        .route("/api/metrics", get(metrics::get_metrics))
        .route("/metrics", get(metrics::get_prometheus_metrics))
        .route("/api/experts/weights", get(predictions::get_expert_weights))
        .route(
            "/api/reports/factor-transparency",
            get(factors::get_transparency_report),
        )
        .route(
            "/api/microstructure/state",
            get(microstructure::get_microstructure_state),
        )
        .route("/api/price-history", get(chart_data::get_price_history))
        .route("/api/equity-curve", get(chart_data::get_equity_curve))
        .route("/api/stream", get(stream::sse_handler));

    // --- Polymarket (conditionally compiled) ---
    #[cfg(feature = "polymarket")]
    {
        app = app.nest(
            "/api/polymarket",
            Router::new()
                .route("/markets", get(polymarket::get_markets))
                .route("/markets/{id}", get(polymarket::get_market))
                .route("/arbitrage", get(polymarket::get_arbitrage))
                .route("/copula", get(polymarket::get_copula))
                .route("/positions", get(polymarket::get_positions))
                .route("/simulate", post(polymarket::simulate))
                .route("/simulation", post(polymarket::simulate))
                .route("/quotes/{id}", get(polymarket::get_quotes))
                .route("/backtest", post(polymarket::backtest)),
        );
    }

    // --- State & middleware ---
    app.with_state(state)
        .layer(RateLimitLayer::new(20.0, 60))
        .layer(CorsLayer::permissive())
}

async fn health() -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok",
        service: "lab",
    })
}

async fn get_mode(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    Json(ModeResponse {
        mode: "lab",
        lab_mode: state.mode,
    })
}

// --- Filter config update (POST /api/filter-config) ---
async fn filter_config_update(
    axum::extract::State(_state): axum::extract::State<Arc<AppState>>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    // Accept the config but note that live filter params are read from strategy TOML
    Json(serde_json::json!({
        "status": "accepted",
        "note": "Filter config updates require strategy reload to take effect",
        "received": body,
    }))
}

// --- Swaps (GET /api/swaps) ---
async fn get_swaps(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    // Return recent signal events from event store (swap-derived signals)
    let swaps: Vec<serde_json::Value> = if let Some(es) = state.event_store() {
        es.query(Some(&event_store::EventType::Signal), None, None, Some(100))
            .unwrap_or_default()
            .into_iter()
            .map(|e| serde_json::json!({
                "id": e.id,
                "timestamp": e.timestamp,
                "payload": e.payload,
            }))
            .collect()
    } else {
        Vec::new()
    };
    let count = swaps.len();
    Json(serde_json::json!({ "swaps": swaps, "count": count }))
}

// --- Close position (POST /api/positions/{id}/close) ---
async fn close_position(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    if let Some(mut entry) = state.positions.get_mut(&id) {
        let pos = entry.value_mut();
        pos.status = shared::types::PositionStatus::Closed;
        pos.closed_at = Some(chrono::Utc::now().timestamp_millis());
        Json(serde_json::json!({
            "closed": true,
            "position_id": id,
        }))
        .into_response()
    } else {
        (
            axum::http::StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "position not found", "id": id })),
        )
            .into_response()
    }
}

// --- Wallet metrics (GET /api/metrics/wallets) ---
async fn get_wallet_metrics(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    let tracked_wallets: Vec<String> = state
        .blackboard
        .get::<Vec<String>>("tracked_wallets")
        .unwrap_or_default();
    let wallet_count = tracked_wallets.len();
    Json(serde_json::json!({
        "tracked_wallets": wallet_count,
        "wallets": tracked_wallets,
        "active_wallets": wallet_count,
        "total_swaps_detected": state.event_store().as_ref().map(|es| es.count()).unwrap_or(0),
    }))
}

// --- Chains (GET /api/chains) ---
async fn get_chains() -> impl IntoResponse {
    Json(serde_json::json!({
        "chains": [
            { "id": "solana", "name": "Solana", "status": "active", "rpc_connected": true },
            { "id": "ethereum", "name": "Ethereum", "status": "planned", "rpc_connected": false },
            { "id": "polygon", "name": "Polygon", "status": "planned", "rpc_connected": false },
        ],
        "count": 3,
    }))
}

// --- Chain detail (GET /api/chains/{id}) ---
async fn get_chain(axum::extract::Path(id): axum::extract::Path<String>) -> impl IntoResponse {
    match id.as_str() {
        "solana" => Json(serde_json::json!({
            "id": "solana",
            "name": "Solana",
            "status": "active",
            "rpc_connected": true,
            "block_time_ms": 400,
            "dexes": ["Jupiter", "Raydium", "Orca"],
        }))
        .into_response(),
        _ => Json(serde_json::json!({
            "id": id,
            "name": id,
            "status": "planned",
            "rpc_connected": false,
            "block_time_ms": null,
            "dexes": [],
        }))
        .into_response(),
    }
}

// --- Cross-chain arbitrage (GET /api/arbitrage/cross-chain) ---
async fn get_cross_chain_arb(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> impl IntoResponse {
    // Return cross-chain arb signals from the arbitrage factor
    let opportunities: Vec<_> = state
        .signals
        .iter()
        .filter(|e| {
            let name = &e.value().factor_name;
            name.contains("arb") || name.contains("arbitrage")
        })
        .take(50)
        .map(|e| {
            let s = e.value();
            serde_json::json!({
                "token": s.token_mint,
                "direction": format!("{:?}", s.direction),
                "confidence": s.confidence,
                "factor": s.factor_name,
                "timestamp": s.timestamp,
            })
        })
        .collect();
    let count = opportunities.len();
    Json(serde_json::json!({
        "opportunities": opportunities,
        "count": count,
    }))
}
