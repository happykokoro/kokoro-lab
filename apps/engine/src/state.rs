use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use attribution::AttributionTracker;
use dashmap::DashMap;
use prediction::PredictionStore;
use tokio::sync::{broadcast, Mutex, RwLock};

use blackboard::SharedBlackboard;
use composer::Composer;
use factor_core::AlphaSignal;
use kokoro_proto::common::Position as ProtoPosition;
use kokoro_proto::engine::TradeExecution;
use pipeline::Pipeline;
use risk::{PositionStore, RiskManager};
use shared::types::Position;
use signal_store::SignalStore;

use crate::venue::ExecutionBackend;

/// Equity curve data point (timestamp + cumulative P&L).
#[derive(Debug, Clone, serde::Serialize)]
pub struct EquityPoint {
    pub timestamp: i64,
    pub equity: f64,
}

/// Engine state -- lean, no lab-specific fields.
#[allow(dead_code)]
pub struct EngineState {
    pub pipeline: Mutex<Pipeline>,
    pub composer: RwLock<Composer>,
    pub risk_manager: Arc<RiskManager>,
    pub risk_positions: Arc<PositionStore>,
    pub active_signals: SignalStore,
    pub positions: DashMap<String, Position>,
    pub blackboard: SharedBlackboard,
    pub auto_execute: bool,
    pub venue: Option<Arc<dyn ExecutionBackend>>,
    pub position_tx: broadcast::Sender<ProtoPosition>,
    pub trade_tx: broadcast::Sender<TradeExecution>,
    pub bot_id: String,
    /// Global kill switch — when true, all pipeline processing is halted.
    pub emergency_stop: Arc<AtomicBool>,
    /// Running daily P&L in SOL.
    pub daily_pnl: Arc<RwLock<f64>>,
    /// Maximum allowed daily loss in SOL (negative value). Breaching this sets emergency_stop.
    pub max_daily_loss: f64,
    /// Maximum number of concurrent open positions.
    pub max_positions: usize,
    /// Per-factor attribution tracking (lightweight, mirrors Lab).
    pub attribution: Arc<AttributionTracker>,
    /// Prediction store for tracking pending predictions.
    pub prediction_store: Mutex<PredictionStore>,
    /// Equity curve history (cumulative PnL snapshots).
    pub equity_history: Mutex<Vec<EquityPoint>>,
}

impl EngineState {
    /// Collect all active (non-expired) signals for a given token.
    pub fn active_signals_for_token(&self, token_mint: &str) -> Vec<AlphaSignal> {
        self.active_signals.signals_for_token(token_mint)
    }
}
