pub mod alerts;
mod api;
mod autotune;
pub mod config;
mod consumers;
pub mod core_state;
mod exec_factory;
mod factory;
mod grpc;
mod output_tier;
mod replay;
mod simulation;
pub mod sse;
mod state;
pub mod tenant;

pub use config::LabConfig;
pub use state::{AppState, LabMode};

use anyhow::Result;
use clap::Parser;
use std::sync::Arc;
use tracing::info;

// ══════════════════════════════════════════════════════════════════
//  CLI
// ══════════════════════════════════════════════════════════════════

#[derive(Parser, Debug)]
#[command(name = "lab", about = "Alpha signal research lab")]
struct Cli {
    /// Replay a JSONL file through the pipeline instead of live Redis
    #[arg(long)]
    replay: Option<String>,

    /// Generate synthetic JSONL to stdout (crash | ramp | sideways)
    #[arg(long)]
    generate: Option<String>,

    /// Output replay results as JSON instead of a table
    #[arg(long)]
    output_json: bool,

    /// Write per-tick detail log (JSONL) from hierarchical-filters
    #[arg(long)]
    detail_log: Option<String>,

    /// Write per-tick full diagnostics JSONL (all pipeline variables)
    #[arg(long)]
    diagnostics_file: Option<String>,

    /// Token mint to use for generated scenarios
    #[arg(long, default_value = "SYNTHxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")]
    token_mint: String,

    /// Number of steps in generated scenario
    #[arg(long, default_value_t = 120)]
    steps: u64,

    /// Seconds between ticks for generated scenarios (0 = variable/realistic)
    #[arg(long, default_value_t = 60)]
    tick_secs: u64,

    /// Base price for generated scenarios (default: 100.0). Scales all price levels.
    /// Use 0.001 for microcap, 1.0 for mid-cap, 50000 for BTC-scale.
    #[arg(long)]
    base_price: Option<f64>,

    /// Only run these factors (comma-separated)
    #[arg(long, value_delimiter = ',')]
    enable_factors: Option<Vec<String>>,

    /// Skip these factors (comma-separated)
    #[arg(long, value_delimiter = ',')]
    disable_factors: Option<Vec<String>>,

    /// List compiled-in factors and exit
    #[arg(long)]
    list_factors: bool,

    /// Output verbosity tier: minimal | standard | detailed | full
    #[arg(long, default_value = "standard")]
    output_tier: String,

    /// Use DataSourceAdapter registry instead of hardcoded Redis consumers
    #[arg(long)]
    use_adapters: bool,

    /// Start HTTP server and stream replay events live (use with --replay)
    #[arg(long)]
    serve_replay: bool,

    /// Replay speed multiplier for --serve-replay (default: 1.0 = real-time)
    #[arg(long, default_value_t = 1.0)]
    replay_speed: f64,
}

// ══════════════════════════════════════════════════════════════════
//  Main
// ══════════════════════════════════════════════════════════════════

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "lab=info,tower_http=info".into()),
        )
        .init();

    // List compiled-in factors and exit
    if cli.list_factors {
        let registry = factory::FactorRegistry::new();
        println!("Compiled-in factors:");
        for name in registry.available_factors() {
            println!("  {}", name);
        }
        return Ok(());
    }

    // Generate mode: write synthetic JSONL to stdout and exit
    if let Some(scenario) = &cli.generate {
        return replay::generate_scenario(
            scenario,
            &cli.token_mint,
            cli.steps,
            cli.tick_secs,
            cli.base_price,
        );
    }

    let strategy_path = std::env::var("STRATEGY_PATH")
        .unwrap_or_else(|_| "strategies/lab/solo-swap-test.toml".to_string());

    info!("Loading strategy from: {}", strategy_path);
    let is_replay = cli.replay.is_some();
    let factor_filters = state::FactorFilters {
        enable: cli.enable_factors.clone(),
        disable: cli.disable_factors.clone(),
    };
    let state = if is_replay {
        Arc::new(AppState::new_with_auto_execute(&strategy_path, &factor_filters).await?)
    } else {
        Arc::new(AppState::new(&strategy_path, &factor_filters).await?)
    };

    {
        let strategy = state.strategy.read().await;
        info!(
            "Strategy '{}' loaded: {} factors ({} enabled)",
            strategy.metadata.name,
            strategy.factors.len(),
            strategy.factors.iter().filter(|f| f.enabled).count()
        );
    }

    // Replay mode: run JSONL through pipeline and exit
    if let Some(path) = &cli.replay {
        // Serve-replay: start HTTP server + stream events live
        if cli.serve_replay {
            let port: u16 = std::env::var("PORT")
                .unwrap_or_else(|_| "4100".into())
                .parse()
                .unwrap_or(4100);

            let replay_state = state.clone();
            let replay_path = path.clone();
            let replay_speed = cli.replay_speed;
            tokio::spawn(async move {
                if let Err(e) =
                    replay::run_replay_live(replay_state, &replay_path, replay_speed).await
                {
                    tracing::error!("Live replay failed: {}", e);
                }
            });

            let app = api::router(state);
            let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{}", port)).await?;
            info!(
                "Serve-replay listening on port {} (speed={:.1}x)",
                port, cli.replay_speed
            );
            axum::serve(listener, app).await?;
            return Ok(());
        }

        let opts = replay::ReplayOpts {
            output_json: cli.output_json,
            detail_log: cli.detail_log.clone(),
            diagnostics_file: cli.diagnostics_file.clone(),
            output_tier: output_tier::OutputTier::parse(&cli.output_tier),
        };
        return replay::run_replay(state, path, &opts).await;
    }

    // Normal live mode: Redis consumers + HTTP server
    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into());
    if cli.use_adapters {
        // Adapter registry path: uses DataSourceAdapter trait from data-source crate
        let registry = consumers::build_redis_adapters(&redis_url);
        registry.spawn_all(state.clone());
        info!("Started adapter-based consumers");
    } else {
        // Legacy path: hardcoded Redis stream consumers
        let consumer_state = state.clone();
        tokio::spawn(async move {
            if let Err(e) = consumers::start_consumers(&redis_url, consumer_state).await {
                tracing::warn!("Redis consumers failed (running without live data): {}", e);
            }
        });
    }

    // Equity data adapter (Alpaca REST + WebSocket, env-gated)
    {
        let equity_registry = consumers::adapter_registry::build_equity_adapters();
        equity_registry.spawn_all(state.clone());
    }

    // Options data adapter (synthetic B-S chains, env-gated)
    {
        let options_registry = consumers::adapter_registry::build_options_adapters();
        options_registry.spawn_all(state.clone());
    }

    // Polymarket adapter (runs in both paths — polls Gamma API directly, no Redis needed)
    #[cfg(feature = "polymarket")]
    if std::env::var("POLYMARKET_ENABLED").unwrap_or_default() == "true" {
        let min_liq: f64 = std::env::var("POLYMARKET_MIN_LIQUIDITY")
            .ok().and_then(|v| v.parse().ok()).unwrap_or(1000.0);
        let scan_secs: u64 = std::env::var("POLYMARKET_SCAN_INTERVAL")
            .ok().and_then(|v| v.parse().ok()).unwrap_or(120);
        let poly_adapter = std::sync::Arc::new(polymarket_data::PolymarketAdapter::new(min_liq, scan_secs));
        let poly_state = state.clone();
        tokio::spawn(async move {
            consumers::adapter_bridge::run_adapter(poly_state, poly_adapter).await;
        });
        info!("Polymarket adapter started (scan every {}s, min liquidity: {})", scan_secs, min_liq);
    }

    // Polymarket CLOB WebSocket order book streaming
    #[cfg(feature = "polymarket")]
    if std::env::var("POLYMARKET_WS_ENABLED").unwrap_or_default() == "true" {
        if let Ok(token_ids_str) = std::env::var("POLYMARKET_TOKEN_IDS") {
            let token_ids: Vec<String> = token_ids_str
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !token_ids.is_empty() {
                let ws_config = polymarket_data::ws_task::WsTaskConfig {
                    token_ids: token_ids.clone(),
                    reconnect_delay: std::time::Duration::from_secs(5),
                };
                let bb = state.blackboard.clone();
                polymarket_data::ws_task::spawn_ws_task(ws_config, bb);
                info!(
                    "Polymarket CLOB WebSocket started for {} tokens",
                    token_ids.len()
                );
            }
        }
    }

    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "4100".into())
        .parse()
        .unwrap_or(4100);

    // Universe maintenance background task (runs every 5 minutes)
    {
        let universe = state.universe().clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(300));
            loop {
                interval.tick().await;
                let result = universe.run_maintenance();
                if !result.promoted.is_empty()
                    || !result.demoted.is_empty()
                    || !result.pruned.is_empty()
                {
                    info!(
                        promoted = result.promoted.len(),
                        demoted = result.demoted.len(),
                        pruned = result.pruned.len(),
                        flagged = result.flagged_pump_dump.len(),
                        "Universe maintenance complete"
                    );
                }
            }
        });
        info!("Universe maintenance task started (5min interval)");
    }

    // Start alert dispatcher (subscribes to SSE bus, routes to Telegram/Discord/webhook)
    {
        let alert_bus = state.sse_bus().clone();
        let alert_config = state.alert_config().clone();
        tokio::spawn(async move {
            alerts::dispatcher::run_alert_dispatcher(alert_bus, alert_config).await;
        });
        info!("Alert dispatcher started");
    }

    // Autotune background task (runs every AUTOTUNE_INTERVAL_HOURS, default: 6h)
    {
        let autotune_state = state.clone();
        let interval_hours: u64 = std::env::var("AUTOTUNE_INTERVAL_HOURS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(6);
        tokio::spawn(async move {
            let duration = std::time::Duration::from_secs(interval_hours * 3600);
            // Use interval_at so the first tick fires after `duration`, not immediately.
            let start = tokio::time::Instant::now() + duration;
            let mut interval = tokio::time::interval_at(start, duration);
            loop {
                interval.tick().await;
                autotune::run_autotune_cycle(&autotune_state).await;
            }
        });
        info!("Autotune task started (interval: {}h)", interval_hours);
    }

    let app = api::router(state.clone());

    // Start gRPC server on port 50051 alongside HTTP server
    let grpc_port: u16 = std::env::var("GRPC_PORT")
        .unwrap_or_else(|_| "50051".into())
        .parse()
        .unwrap_or(50051);
    let grpc_addr = format!("0.0.0.0:{}", grpc_port).parse()?;
    let lab_service = grpc::LabServiceImpl::new(state);
    tokio::spawn(async move {
        info!("Lab gRPC server listening on port {}", grpc_port);
        if let Err(e) = tonic::transport::Server::builder()
            .add_service(kokoro_proto::lab::lab_service_server::LabServiceServer::new(lab_service))
            .serve(grpc_addr)
            .await
        {
            tracing::error!("gRPC server failed: {}", e);
        }
    });

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{}", port)).await?;
    info!("Lab HTTP server listening on port {}", port);

    axum::serve(listener, app).await?;

    Ok(())
}
