mod api;
mod artifact_loader;
mod bot;
mod consumer;
mod grpc;
mod runtime;
mod state;
mod venue;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

// Global Jito metrics counters (updated by the JitoBackend at runtime via venue adapter).
// Exposed on GET /metrics as Prometheus counters.
pub(crate) static JITO_BUNDLES_SUBMITTED: AtomicU64 = AtomicU64::new(0);
pub(crate) static JITO_BUNDLES_LANDED: AtomicU64 = AtomicU64::new(0);
pub(crate) static JITO_BUNDLES_FAILED: AtomicU64 = AtomicU64::new(0);

use anyhow::Result;
use axum::response::IntoResponse;
use clap::Parser;
use shared::prometheus::PrometheusBuffer;
use tracing::info;

use crate::venue::ExecutionBackend;
use crate::venue::jito::JitoBackend;
use crate::venue::jupiter::JupiterBackend;

/// Auth middleware: validates `Authorization: Bearer <ADMIN_TOKEN>` on all
/// routes this layer is applied to. When `token` is `None` (dev mode with no
/// ADMIN_TOKEN set), all requests pass through.
async fn auth_middleware(
    token: Option<String>,
    req: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if let Some(expected) = &token {
        let authorized = req
            .headers()
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|provided| provided == expected.as_str())
            .unwrap_or(false);

        if !authorized {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({"error": "unauthorized"})),
            )
                .into_response();
        }
    }
    next.run(req).await
}

/// Production trading engine.
///
/// Loads a frozen strategy artifact, hydrates the pipeline via FactorRegistry,
/// consumes Redis events, runs signal composition + risk, and optionally
/// auto-executes through venue adapters. No replay, no diagnostics, no
/// attribution -- a lean trading robot.

#[derive(Parser)]
#[command(name = "engine", about = "Kokoro production trading engine")]
struct Cli {
    /// Path to strategy artifact (.binpb, .json, or .toml)
    #[arg(long, env = "ARTIFACT_PATH")]
    artifact: Option<String>,

    /// Legacy: path to strategy TOML file
    #[arg(long, env = "STRATEGY_PATH")]
    strategy: Option<String>,

    /// gRPC server port
    #[arg(long, default_value = "50052", env = "GRPC_PORT")]
    grpc_port: u16,

    /// HTTP server port (health, metrics)
    #[arg(long, default_value = "4200", env = "PORT")]
    http_port: u16,

    /// Redis connection URL
    #[arg(long, default_value = "redis://127.0.0.1:6379", env = "REDIS_URL")]
    redis_url: String,

    /// Enable auto-execution (default: false for safety)
    #[arg(long, default_value = "false", env = "AUTO_EXECUTE")]
    auto_execute: bool,

    /// Maximum number of bots
    #[arg(long, default_value = "10", env = "MAX_BOTS")]
    max_bots: usize,
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "engine=info".into()),
        )
        .init();

    let cli = Cli::parse();

    // Resolve artifact path (prefer --artifact, fall back to --strategy)
    let artifact_path = cli
        .artifact
        .or(cli.strategy)
        .unwrap_or_else(|| "strategies/engine/production-v1.toml".to_string());

    info!("Engine loading artifact from: {}", artifact_path);

    let art = artifact_loader::load_artifact(&artifact_path).await?;
    info!(
        "Artifact '{}' v{} loaded ({} factors)",
        art.name,
        art.version,
        art.pipeline.as_ref().map(|p| p.factors.len()).unwrap_or(0)
    );

    // Hydrate pipeline
    let pipeline = runtime::hydrate_pipeline(&art)?;
    info!(
        "Pipeline hydrated: {} factors ({})",
        pipeline.factor_count(),
        pipeline.factor_names().join(", ")
    );

    // Build strategy for composer
    let strategy = artifact::hydrate_strategy(&art)?;

    // Build risk manager
    let risk_config = risk::RiskManagerConfig::default();
    let risk_positions = Arc::new(risk::PositionStore::new(
        risk_config.stop_loss_pct,
        risk_config.take_profit_pct,
    ));
    let risk_manager = Arc::new(risk::RiskManager::new(risk_config, risk_positions.clone()));

    // Broadcast channels for gRPC streaming
    let (position_tx, _) = tokio::sync::broadcast::channel(256);
    let (trade_tx, _) = tokio::sync::broadcast::channel(256);

    // Build venue adapter from EXECUTION_VENUE env var
    // Values: "jupiter", "jito", "paper" (default: "paper" = None)
    let venue: Option<Arc<dyn ExecutionBackend>> = {
        let venue_name = std::env::var("EXECUTION_VENUE")
            .unwrap_or_else(|_| "paper".to_string())
            .to_lowercase();
        // Require RPC_URL for Solana venues. Non-Solana venues (IB, Alpaca)
        // handle their own connectivity.
        let rpc_url = match venue_name.as_str() {
            "paper" => std::env::var("RPC_URL")
                .unwrap_or_else(|_| "https://api.devnet.solana.com".to_string()),
            "jupiter" | "jito" => std::env::var("RPC_URL").unwrap_or_else(|_| {
                panic!(
                    "RPC_URL must be set when EXECUTION_VENUE is '{}'. \
                     Set RPC_URL to a valid Solana RPC endpoint.",
                    venue_name
                )
            }),
            _ => std::env::var("RPC_URL")
                .unwrap_or_else(|_| "https://api.devnet.solana.com".to_string()),
        };
        let keypair_path = std::env::var("KEYPAIR_PATH").ok();
        let slippage_bps: u32 = std::env::var("SLIPPAGE_BPS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(100);

        match venue_name.as_str() {
            "jupiter" => {
                let config = venue::jupiter::JupiterConfig {
                    rpc_url,
                    keypair_path,
                    default_slippage_bps: slippage_bps,
                    ..Default::default()
                };
                let backend = JupiterBackend::with_config(config)?;
                info!("Venue adapter: Jupiter (slippage_bps={})", slippage_bps);
                Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
            }
            "jito" => {
                let tip_lamports: u64 = std::env::var("JITO_TIP_LAMPORTS")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(10_000);
                let config = venue::jito::JitoConfig {
                    rpc_url,
                    keypair_path,
                    slippage_bps,
                    tip_lamports,
                    ..Default::default()
                };
                let backend = JitoBackend::with_config(config)?;
                info!(
                    "Venue adapter: Jito (slippage_bps={}, tip_lamports={})",
                    slippage_bps, tip_lamports
                );
                Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
            }
            "ib" => {
                let live = std::env::var("IB_LIVE_MODE")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
                if live {
                    let config = exec_ib::IbConfig::default();
                    let backend = venue::ib::IbVenueAdapter::live(config)
                        .await
                        .map_err(|e| anyhow::anyhow!("IB live connect failed: {}", e))?;
                    info!("Venue adapter: IB live");
                    Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
                } else {
                    let backend = venue::ib::IbVenueAdapter::paper();
                    info!("Venue adapter: IB paper");
                    Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
                }
            }
            "alpaca" => {
                let backend = venue::alpaca::AlpacaVenueAdapter::paper();
                info!("Venue adapter: Alpaca paper");
                Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
            }
            #[cfg(feature = "polymarket")]
            "polymarket" => {
                let backend = venue::polymarket::PolymarketVenueAdapter::from_env()?;
                info!("Venue adapter: {}", backend.name());
                Some(Arc::new(backend) as Arc<dyn ExecutionBackend>)
            }
            _ => {
                info!("Venue adapter: paper (no execution)");
                None
            }
        }
    };

    // Safety limits from env
    let max_daily_loss: f64 = std::env::var("MAX_DAILY_LOSS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(-50.0);
    let max_positions: usize = std::env::var("MAX_POSITIONS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);

    // Build engine state
    let engine_state = Arc::new(state::EngineState {
        pipeline: tokio::sync::Mutex::new(pipeline),
        composer: tokio::sync::RwLock::new(composer::Composer::new(strategy)),
        risk_manager,
        risk_positions,
        active_signals: signal_store::SignalStore::new(),
        positions: dashmap::DashMap::new(),
        blackboard: blackboard::new_shared_blackboard(),
        auto_execute: cli.auto_execute,
        venue,
        position_tx: position_tx.clone(),
        trade_tx: trade_tx.clone(),
        bot_id: String::from("default"),
        emergency_stop: Arc::new(AtomicBool::new(false)),
        daily_pnl: Arc::new(tokio::sync::RwLock::new(0.0)),
        max_daily_loss,
        max_positions,
        attribution: Arc::new(attribution::AttributionTracker::new()),
        prediction_store: tokio::sync::Mutex::new(prediction::PredictionStore::new()),
        equity_history: tokio::sync::Mutex::new(Vec::new()),
    });

    // Bot manager for gRPC-deployed bots
    let bot_manager = Arc::new(bot::BotManager::new(cli.max_bots));

    // --- Start gRPC server ---
    let grpc_service = grpc::service::EngineServiceImpl {
        bot_manager: bot_manager.clone(),
        position_tx,
        trade_tx,
    };
    let grpc_addr = format!("0.0.0.0:{}", cli.grpc_port).parse()?;
    info!("Engine gRPC server listening on {}", grpc_addr);

    let grpc_handle = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(
                kokoro_proto::engine::engine_service_server::EngineServiceServer::new(grpc_service),
            )
            .serve(grpc_addr)
            .await
    });

    // --- Start HTTP server (health, metrics) ---
    let start_time = Instant::now();
    let bm_http = bot_manager.clone();
    let es_stop = engine_state.clone();
    let es_resume = engine_state.clone();
    let es_safety = engine_state.clone();

    // Engine API sub-router (positions, signals, bots, trades)
    let api_state = api::EngineApiState {
        engine: engine_state.clone(),
        bots: bot_manager.clone(),
    };
    let api_router = api::router(api_state);

    // Read ADMIN_TOKEN once at startup. In release builds, panic if unset.
    let admin_token: Option<String> = std::env::var("ADMIN_TOKEN").ok();
    #[cfg(not(debug_assertions))]
    {
        if admin_token.is_none() {
            panic!(
                "FATAL: ADMIN_TOKEN not set — refusing to start without auth in release mode. \
                 Set ADMIN_TOKEN to a secure random string."
            );
        }
    }
    if admin_token.is_some() {
        info!("ADMIN_TOKEN is set — all API routes require auth (except /health, /metrics)");
    } else {
        tracing::warn!("ADMIN_TOKEN is not set — API routes have no auth (dev mode)");
    }

    // Build authenticated API sub-router: all /api/* routes require Bearer token
    let authenticated_api = axum::Router::new()
        .merge(api_router)
        .route(
            "/api/mode",
            axum::routing::get(|| async { axum::Json(serde_json::json!({"mode": "engine"})) }),
        )
        .route(
            "/api/stop",
            axum::routing::post(move || {
                let state = es_stop.clone();
                async move {
                    state.emergency_stop.store(true, Ordering::Relaxed);
                    info!("Emergency stop activated via HTTP");
                    axum::Json(serde_json::json!({"ok": true, "emergency_stop": true}))
                }
            }),
        )
        .route(
            "/api/resume",
            axum::routing::post(move || {
                let state = es_resume.clone();
                async move {
                    state.emergency_stop.store(false, Ordering::Relaxed);
                    info!("Emergency stop cleared via HTTP");
                    axum::Json(serde_json::json!({"ok": true, "emergency_stop": false}))
                }
            }),
        )
        .route(
            "/api/safety",
            axum::routing::get(move || {
                let state = es_safety.clone();
                async move {
                    let stopped = state.emergency_stop.load(Ordering::Relaxed);
                    let pnl = *state.daily_pnl.read().await;
                    axum::Json(serde_json::json!({
                        "emergency_stop": stopped,
                        "daily_pnl_sol": pnl,
                        "max_daily_loss_sol": state.max_daily_loss,
                        "max_positions": state.max_positions,
                        "open_positions": state.positions.len(),
                    }))
                }
            }),
        )
        .layer(axum::middleware::from_fn(move |req, next| {
            let token = admin_token.clone();
            auth_middleware(token, req, next)
        }));

    // Unauthenticated routes: /health, /metrics (for monitoring)
    let app = axum::Router::new()
        .merge(authenticated_api)
        .route(
            "/health",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({"status": "ok", "service": "engine"}))
            }),
        )
        .route(
            "/metrics",
            axum::routing::get(move || {
                let bm = bm_http.clone();
                async move {
                    let mut buf = PrometheusBuffer::new();
                    buf.gauge_f64(
                        "app_uptime_seconds",
                        "Engine uptime in seconds",
                        start_time.elapsed().as_secs_f64(),
                    );
                    buf.gauge_u64(
                        "engine_active_bots",
                        "Number of active bots",
                        bm.active_count() as u64,
                    );
                    buf.gauge_u64(
                        "engine_total_positions",
                        "Total open positions across all bots",
                        bm.total_positions() as u64,
                    );
                    buf.gauge_f64("engine_total_aum_sol", "Total AUM in SOL", bm.total_aum());

                    // Jito MEV counters (read from global atomics)
                    buf.counter(
                        "engine_jito_bundles_submitted_total",
                        "Total Jito bundles submitted",
                        JITO_BUNDLES_SUBMITTED.load(Ordering::Relaxed),
                    );
                    buf.counter(
                        "engine_jito_bundles_landed_total",
                        "Total Jito bundles that landed on-chain",
                        JITO_BUNDLES_LANDED.load(Ordering::Relaxed),
                    );
                    buf.counter(
                        "engine_jito_bundles_failed_total",
                        "Total Jito bundles that failed or timed out",
                        JITO_BUNDLES_FAILED.load(Ordering::Relaxed),
                    );

                    (
                        [(
                            axum::http::header::CONTENT_TYPE,
                            "text/plain; version=0.0.4",
                        )],
                        buf.finish(),
                    )
                }
            }),
        )
        .layer({
            let cors = match std::env::var("CORS_ALLOWED_ORIGIN") {
                Ok(origin) => {
                    match origin.parse::<axum::http::HeaderValue>() {
                        Ok(header_value) => {
                            tower_http::cors::CorsLayer::new()
                                .allow_origin(header_value)
                                .allow_methods([
                                    axum::http::Method::GET,
                                    axum::http::Method::POST,
                                    axum::http::Method::PUT,
                                    axum::http::Method::DELETE,
                                    axum::http::Method::OPTIONS,
                                ])
                                .allow_headers(tower_http::cors::Any)
                                .allow_credentials(true)
                        }
                        Err(e) => {
                            #[cfg(not(debug_assertions))]
                            panic!("FATAL: Invalid CORS_ALLOWED_ORIGIN '{origin}': {e} — refusing to start with open CORS in release mode");
                            #[cfg(debug_assertions)]
                            {
                                tracing::error!("Invalid CORS_ALLOWED_ORIGIN '{origin}': {e} — using permissive CORS (debug only)");
                                tower_http::cors::CorsLayer::permissive()
                            }
                        }
                    }
                }
                Err(_) => {
                    #[cfg(not(debug_assertions))]
                    panic!("FATAL: CORS_ALLOWED_ORIGIN not set — refusing to start with open CORS in release mode. Set CORS_ALLOWED_ORIGIN=https://your-domain.com");
                    #[cfg(debug_assertions)]
                    {
                        tracing::warn!("CORS_ALLOWED_ORIGIN not set — using permissive CORS (debug only)");
                        tower_http::cors::CorsLayer::permissive()
                    }
                }
            };
            cors
        });

    let bind_addr = std::env::var("ENGINE_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1".to_string());
    let http_addr = format!("{}:{}", bind_addr, cli.http_port);
    let listener = tokio::net::TcpListener::bind(&http_addr).await?;
    info!("Engine HTTP server listening on {}", http_addr);

    let http_handle = tokio::spawn(async move { axum::serve(listener, app).await });

    // --- Start Redis consumer ---
    let consumer_state = engine_state.clone();
    let redis_url = cli.redis_url.clone();
    let consumer_handle = tokio::spawn(async move {
        if let Err(e) = consumer::consumer_loop(&redis_url, consumer_state).await {
            tracing::error!("Consumer loop exited with error: {}", e);
        }
    });

    // --- Daily PnL reset task: fires at each UTC midnight ---
    let pnl_reset_state = engine_state.clone();
    tokio::spawn(async move {
        loop {
            let now = chrono::Utc::now();
            let tomorrow = (now + chrono::Duration::days(1))
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("valid midnight");
            let next_midnight = chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(
                tomorrow,
                chrono::Utc,
            );
            let secs_until = (next_midnight - now).num_seconds().max(0) as u64;
            tokio::time::sleep(tokio::time::Duration::from_secs(secs_until)).await;

            let mut pnl = pnl_reset_state.daily_pnl.write().await;
            let prev = *pnl;
            *pnl = 0.0;
            // Clear emergency stop so the new day can trade (if loss limit was the trigger).
            pnl_reset_state.emergency_stop.store(false, Ordering::Relaxed);
            info!(prev_daily_pnl = prev, "Daily PnL reset to 0.0 at UTC midnight");
        }
    });

    // Wait for any task to complete (or error)
    tokio::select! {
        r = grpc_handle => {
            if let Err(e) = r {
                tracing::error!("gRPC server error: {}", e);
            }
        }
        r = http_handle => {
            if let Err(e) = r {
                tracing::error!("HTTP server error: {}", e);
            }
        }
        r = consumer_handle => {
            if let Err(e) = r {
                tracing::error!("Consumer error: {}", e);
            }
        }
    }

    Ok(())
}
