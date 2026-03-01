use blackboard::Blackboard;
use factor_core::{AlphaFactor, AlphaSignal, FactorInput};
use tracing::debug;

// ══════════════════════════════════════════════════════════════════
//  Pipeline — sequential factor execution
// ══════════════════════════════════════════════════════════════════

/// Sequential pipeline that runs factors in order and collects signals.
///
/// STUB: This is the simple sequential implementation.
/// Future: reactive DAG runtime where factors subscribe to specific
/// input types and run only when their inputs change.
pub struct Pipeline {
    factors: Vec<Box<dyn AlphaFactor>>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            factors: Vec::new(),
        }
    }

    pub fn add_factor(&mut self, factor: Box<dyn AlphaFactor>) {
        self.factors.push(factor);
    }

    /// Run all factors against the input, collecting any produced signals.
    /// Factors always receive data (needed for warmup), but signals are only
    /// collected after warmup completes.
    pub fn process(&mut self, input: &FactorInput, _blackboard: &Blackboard) -> Vec<AlphaSignal> {
        let mut signals = Vec::new();

        for factor in &mut self.factors {
            let warmed = factor.warmup_complete();

            if let Some(signal) = factor.process(input) {
                if warmed {
                    debug!(
                        factor = signal.factor_name,
                        token = signal.token_mint,
                        direction = ?signal.direction,
                        confidence = signal.confidence,
                        "signal produced"
                    );
                    signals.push(signal);
                } else {
                    debug!(
                        factor = factor.name(),
                        "discarding signal (warmup incomplete)"
                    );
                }
            }
        }

        signals
    }

    /// Reset all factors.
    pub fn reset(&mut self) {
        for factor in &mut self.factors {
            factor.reset();
        }
    }

    /// Number of registered factors.
    pub fn factor_count(&self) -> usize {
        self.factors.len()
    }

    /// Names of all registered factors.
    pub fn factor_names(&self) -> Vec<&str> {
        self.factors.iter().map(|f| f.name()).collect()
    }

    /// Check if all factors have completed warmup.
    pub fn all_warmed_up(&self) -> bool {
        self.factors.iter().all(|f| f.warmup_complete())
    }

    /// Route prediction error to all factors for internal calibration.
    pub fn record_prediction_error(
        &mut self,
        token_mint: &str,
        horizon_secs: u64,
        predicted: f64,
        actual: f64,
    ) {
        for factor in &mut self.factors {
            factor.record_prediction_error(token_mint, horizon_secs, predicted, actual);
        }
    }

    /// Enable per-tick detail events on all factors that support it.
    pub fn enable_details(&mut self) {
        for factor in &mut self.factors {
            factor.enable_details();
        }
    }

    /// Drain collected detail events from all factors.
    pub fn take_detail_events(&mut self) -> Vec<serde_json::Value> {
        let mut all = Vec::new();
        for factor in &mut self.factors {
            all.append(&mut factor.take_detail_events());
        }
        all
    }
}

impl Default for Pipeline {
    fn default() -> Self {
        Self::new()
    }
}

// ══════════════════════════════════════════════════════════════════
//  Future: Reactive DAG Runtime (trait definition only)
// ══════════════════════════════════════════════════════════════════

/// Placeholder trait for a future reactive execution engine.
/// Factors would declare their input dependencies and the runtime
/// would only invoke them when relevant inputs change.
pub trait ReactiveRuntime: Send + Sync {
    fn submit(&mut self, input: FactorInput);
    fn collect_signals(&mut self) -> Vec<AlphaSignal>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use factor_core::{Direction, FactorInputType};

    struct MockFactor {
        name: String,
        warmed_up: bool,
        signal: Option<AlphaSignal>,
    }

    impl AlphaFactor for MockFactor {
        fn name(&self) -> &str {
            &self.name
        }

        fn process(&mut self, _input: &FactorInput) -> Option<AlphaSignal> {
            self.signal.clone()
        }

        fn warmup_complete(&self) -> bool {
            self.warmed_up
        }

        fn reset(&mut self) {
            self.warmed_up = false;
            self.signal = None;
        }
    }

    fn make_input() -> FactorInput {
        FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "SOL".into(),
            timestamp: 1000,
            payload: serde_json::Value::Null,
            chain: None,
        }
    }

    #[test]
    fn test_empty_pipeline() {
        let mut pipeline = Pipeline::new();
        let bb = Blackboard::new();
        let signals = pipeline.process(&make_input(), &bb);
        assert!(signals.is_empty());
        assert!(pipeline.all_warmed_up());
    }

    #[test]
    fn test_pipeline_collects_signals() {
        let mut pipeline = Pipeline::new();
        pipeline.add_factor(Box::new(MockFactor {
            name: "f1".into(),
            warmed_up: true,
            signal: Some(AlphaSignal::new("f1", "SOL", Direction::Buy, 0.8, 60)),
        }));
        pipeline.add_factor(Box::new(MockFactor {
            name: "f2".into(),
            warmed_up: true,
            signal: Some(AlphaSignal::new("f2", "SOL", Direction::Sell, 0.5, 60)),
        }));

        let bb = Blackboard::new();
        let signals = pipeline.process(&make_input(), &bb);
        assert_eq!(signals.len(), 2);
        assert_eq!(signals[0].factor_name, "f1");
        assert_eq!(signals[1].factor_name, "f2");
    }

    #[test]
    fn test_pipeline_skips_unwarmed_factors() {
        let mut pipeline = Pipeline::new();
        pipeline.add_factor(Box::new(MockFactor {
            name: "cold".into(),
            warmed_up: false,
            signal: Some(AlphaSignal::new("cold", "SOL", Direction::Buy, 0.9, 60)),
        }));
        pipeline.add_factor(Box::new(MockFactor {
            name: "hot".into(),
            warmed_up: true,
            signal: Some(AlphaSignal::new("hot", "SOL", Direction::Buy, 0.7, 60)),
        }));

        let bb = Blackboard::new();
        let signals = pipeline.process(&make_input(), &bb);
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].factor_name, "hot");
        assert!(!pipeline.all_warmed_up());
    }

    #[test]
    fn test_pipeline_reset() {
        let mut pipeline = Pipeline::new();
        pipeline.add_factor(Box::new(MockFactor {
            name: "f1".into(),
            warmed_up: true,
            signal: Some(AlphaSignal::new("f1", "SOL", Direction::Buy, 0.5, 60)),
        }));

        pipeline.reset();
        assert!(!pipeline.all_warmed_up());

        let bb = Blackboard::new();
        let signals = pipeline.process(&make_input(), &bb);
        assert!(signals.is_empty());
    }

    #[test]
    fn test_factor_names() {
        let mut pipeline = Pipeline::new();
        pipeline.add_factor(Box::new(MockFactor {
            name: "alpha".into(),
            warmed_up: true,
            signal: None,
        }));
        pipeline.add_factor(Box::new(MockFactor {
            name: "beta".into(),
            warmed_up: true,
            signal: None,
        }));
        assert_eq!(pipeline.factor_names(), vec!["alpha", "beta"]);
        assert_eq!(pipeline.factor_count(), 2);
    }
}
