use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use kokoro_proto::common::Position;
use kokoro_proto::engine::engine_service_server::EngineService;
use kokoro_proto::engine::*;
use tokio::sync::broadcast;
use tonic::{Request, Response, Status};
use tracing::info;

use crate::bot::BotManager;
use crate::runtime;

use super::streaming;

pub struct EngineServiceImpl {
    pub bot_manager: Arc<BotManager>,
    pub position_tx: broadcast::Sender<Position>,
    pub trade_tx: broadcast::Sender<TradeExecution>,
}

type PositionStream = tokio_stream::wrappers::ReceiverStream<Result<Position, Status>>;
type TradeStream = tokio_stream::wrappers::ReceiverStream<Result<TradeExecution, Status>>;

#[tonic::async_trait]
impl EngineService for EngineServiceImpl {
    async fn deploy_bot(
        &self,
        req: Request<DeployBotRequest>,
    ) -> Result<Response<DeployBotResponse>, Status> {
        let inner = req.into_inner();
        let artifact = inner
            .artifact
            .ok_or_else(|| Status::invalid_argument("artifact is required"))?;

        // Validate artifact
        let validation = artifact::validate_artifact(&artifact);
        if !validation.valid {
            return Ok(Response::new(DeployBotResponse {
                bot_id: String::new(),
                success: false,
                message: format!(
                    "Artifact validation failed: {}",
                    validation.errors.join("; ")
                ),
            }));
        }

        if inner.dry_run {
            return Ok(Response::new(DeployBotResponse {
                bot_id: String::new(),
                success: true,
                message: "Dry run: artifact is valid".to_string(),
            }));
        }

        // Hydrate pipeline
        let pipeline = runtime::hydrate_pipeline(&artifact)
            .map_err(|e| Status::internal(format!("Failed to hydrate pipeline: {}", e)))?;
        let strategy = artifact::hydrate_strategy(&artifact)
            .map_err(|e| Status::internal(format!("Failed to hydrate strategy: {}", e)))?;

        let bot_id = uuid::Uuid::new_v4().to_string();
        let bot_name = if inner.bot_name.is_empty() {
            format!("bot-{}", &bot_id[..8])
        } else {
            inner.bot_name
        };

        // Build engine state for this bot
        let risk_config = risk::RiskManagerConfig::default();
        let risk_positions = Arc::new(risk::PositionStore::new(
            risk_config.stop_loss_pct,
            risk_config.take_profit_pct,
        ));
        let risk_manager = Arc::new(risk::RiskManager::new(risk_config, risk_positions.clone()));

        // Read safety limits from the same env vars used in main.rs so that
        // bot-deployed instances respect the operator-configured boundaries.
        let max_daily_loss: f64 = std::env::var("MAX_DAILY_LOSS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(-1.0);
        let max_positions: usize = std::env::var("MAX_POSITIONS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5);

        let state = Arc::new(crate::state::EngineState {
            pipeline: tokio::sync::Mutex::new(pipeline),
            composer: tokio::sync::RwLock::new(composer::Composer::new(strategy)),
            risk_manager,
            risk_positions,
            active_signals: signal_store::SignalStore::new(),
            positions: dashmap::DashMap::new(),
            blackboard: blackboard::new_shared_blackboard(),
            auto_execute: false,
            venue: None,
            position_tx: self.position_tx.clone(),
            trade_tx: self.trade_tx.clone(),
            bot_id: bot_id.clone(),
            emergency_stop: Arc::new(AtomicBool::new(false)),
            daily_pnl: Arc::new(tokio::sync::RwLock::new(0.0)),
            max_daily_loss,
            max_positions,
            attribution: Arc::new(attribution::AttributionTracker::new()),
            prediction_store: tokio::sync::Mutex::new(prediction::PredictionStore::new()),
            equity_history: tokio::sync::Mutex::new(Vec::new()),
        });

        let version = artifact.version.clone();
        if let Err(e) = self
            .bot_manager
            .deploy(bot_id.clone(), bot_name.clone(), state, version)
        {
            return Ok(Response::new(DeployBotResponse {
                bot_id: String::new(),
                success: false,
                message: e.to_string(),
            }));
        }

        info!(bot_id = %bot_id, bot_name = %bot_name, "Bot deployed");
        Ok(Response::new(DeployBotResponse {
            bot_id,
            success: true,
            message: "Bot deployed successfully".to_string(),
        }))
    }

    async fn stop_bot(
        &self,
        req: Request<StopBotRequest>,
    ) -> Result<Response<StopBotResponse>, Status> {
        let inner = req.into_inner();
        match self.bot_manager.stop(&inner.bot_id, inner.force) {
            Ok(positions_closed) => {
                info!(bot_id = %inner.bot_id, "Bot stopped");
                Ok(Response::new(StopBotResponse {
                    success: true,
                    message: "Bot stopped".to_string(),
                    positions_closed,
                }))
            }
            Err(e) => Ok(Response::new(StopBotResponse {
                success: false,
                message: e.to_string(),
                positions_closed: 0,
            })),
        }
    }

    async fn get_bot_status(
        &self,
        req: Request<GetBotStatusRequest>,
    ) -> Result<Response<BotStatusResponse>, Status> {
        let inner = req.into_inner();
        match self.bot_manager.status(&inner.bot_id) {
            Some(status) => Ok(Response::new(status)),
            None => Err(Status::not_found(format!("bot {} not found", inner.bot_id))),
        }
    }

    type StreamPositionsStream = PositionStream;

    async fn stream_positions(
        &self,
        _req: Request<StreamPositionsRequest>,
    ) -> Result<Response<Self::StreamPositionsStream>, Status> {
        Ok(Response::new(streaming::position_stream(&self.position_tx)))
    }

    type StreamTradesStream = TradeStream;

    async fn stream_trades(
        &self,
        _req: Request<StreamTradesRequest>,
    ) -> Result<Response<Self::StreamTradesStream>, Status> {
        Ok(Response::new(streaming::trade_stream(&self.trade_tx)))
    }

    async fn get_cluster_health(
        &self,
        _req: Request<GetClusterHealthRequest>,
    ) -> Result<Response<ClusterHealthResponse>, Status> {
        let now = chrono::Utc::now().timestamp_millis();
        Ok(Response::new(ClusterHealthResponse {
            healthy: true,
            active_bots: self.bot_manager.active_count(),
            total_positions: self.bot_manager.total_positions(),
            total_aum_sol: self.bot_manager.total_aum(),
            last_heartbeat_ms: now,
            node_status: std::collections::HashMap::new(),
        }))
    }
}
