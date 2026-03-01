use composer::{Composer, Strategy};
use pipeline::Pipeline;
use risk::{FactorCircuitBreaker, MarketContext, PositionStore, RiskManager};
use signal_store::SignalStore;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use crate::state::LabMode;

/// Shared state used by both Lab and Engine applications.
pub struct CoreState {
    pub mode: LabMode,
    pub strategy: RwLock<Strategy>,
    pub strategy_path: String,
    pub blackboard: blackboard::SharedBlackboard,
    // Pipeline + Composition + Risk
    pub pipeline: Mutex<Pipeline>,
    pub composer: RwLock<Composer>,
    pub risk_manager: Arc<RiskManager>,
    pub risk_positions: Arc<PositionStore>,
    pub circuit_breaker: Arc<FactorCircuitBreaker>,
    pub market_context: RwLock<MarketContext>,
    /// Active signals per (factor_name, token_mint) — latest signal from each factor per token.
    pub active_signals: SignalStore,
}

impl CoreState {
    /// Collect all active (non-expired) signals for a given token.
    pub fn active_signals_for_token(&self, token_mint: &str) -> Vec<factor_core::AlphaSignal> {
        self.active_signals.signals_for_token(token_mint)
    }
}
