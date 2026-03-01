use std::collections::HashMap;
use std::sync::Arc;

use blackboard::SharedBlackboard;
use composer::Composer;
use factor_core::{AlphaSignal, ComposedSignal, FactorInput};
use pipeline::Pipeline;
use risk::{MarketContext, RiskManager};
use signal_store::SignalStore;
use tokio::sync::{Mutex, RwLock};

/// Outcome of running the core pipeline on a single input.
pub struct PipelineResult {
    pub new_signals: Vec<AlphaSignal>,
    pub composed: Option<ComposedSignal>,
    pub observer_signals: Vec<AlphaSignal>,
}

/// Shared components needed to run the factor pipeline.
///
/// Both Lab and Engine wrap this in their app-specific state types.
pub struct PipelineCore {
    pub pipeline: Mutex<Pipeline>,
    pub composer: RwLock<Composer>,
    pub risk_manager: Arc<RiskManager>,
    pub blackboard: SharedBlackboard,
    pub signal_store: SignalStore,
    pub market_context: RwLock<MarketContext>,
}

impl PipelineCore {
    /// Run factors on a single input, store the resulting signals, and compose.
    ///
    /// Returns `None` if no signals were produced.
    /// Does NOT run risk evaluation or execution -- that's app-specific.
    pub async fn run(&self, input: &FactorInput) -> Option<PipelineResult> {
        let token_mint = &input.token_mint;

        // Step 1: Run all factors
        let new_signals = {
            let mut pipeline = self.pipeline.lock().await;
            pipeline.process(input, &self.blackboard)
        };

        if new_signals.is_empty() {
            return None;
        }

        // Step 2: Store signals
        for signal in &new_signals {
            self.signal_store.upsert(signal);
        }

        // Step 3: Compose
        let all_signals = self.signal_store.signals_for_token(token_mint);
        let (composed, observer_signals) = {
            let composer = self.composer.read().await;
            composer.compose(token_mint, &all_signals)
        };

        Some(PipelineResult {
            new_signals,
            composed,
            observer_signals,
        })
    }

    /// Same as `run` but uses accuracy-weighted composition.
    pub async fn run_with_accuracy(
        &self,
        input: &FactorInput,
        factor_accuracy: &HashMap<String, f64>,
    ) -> Option<PipelineResult> {
        let token_mint = &input.token_mint;

        let new_signals = {
            let mut pipeline = self.pipeline.lock().await;
            pipeline.process(input, &self.blackboard)
        };

        if new_signals.is_empty() {
            return None;
        }

        for signal in &new_signals {
            self.signal_store.upsert(signal);
        }

        let all_signals = self.signal_store.signals_for_token(token_mint);
        let (composed, observer_signals) = {
            let composer = self.composer.read().await;
            composer.compose_with_accuracy(token_mint, &all_signals, factor_accuracy)
        };

        Some(PipelineResult {
            new_signals,
            composed,
            observer_signals,
        })
    }
}
