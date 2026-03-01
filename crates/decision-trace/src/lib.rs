use factor_core::{AlphaSignal, ComposedSignal, Direction};
use serde::{Deserialize, Serialize};

// ══════════════════════════════════════════════════════════════════
//  Decision Trace — full audit trail per trade
// ══════════════════════════════════════════════════════════════════

/// Complete audit trail for a single trading decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionTrace {
    pub trace_id: String,
    pub token_mint: String,
    pub timestamp: i64,
    pub factor_signals: Vec<FactorSignalRecord>,
    pub composition_result: Option<CompositionRecord>,
    pub risk_result: Option<RiskRecord>,
    pub execution_result: Option<ExecutionRecord>,
    pub final_action: FinalAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorSignalRecord {
    pub factor_name: String,
    pub direction: Direction,
    pub confidence: f64,
    pub decayed_confidence: f64,
    pub expired: bool,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompositionRecord {
    pub direction: Direction,
    pub confidence: f64,
    pub contributing_factors: Vec<String>,
    pub vetoed_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskRecord {
    pub approved: bool,
    pub reject_reason: Option<String>,
    pub position_size_sol: f64,
    pub risk_checks: Vec<RiskCheckResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskCheckResult {
    pub check_name: String,
    pub passed: bool,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRecord {
    pub success: bool,
    pub tx_signature: Option<String>,
    pub slippage_bps: u32,
    pub execution_time_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FinalAction {
    Executed,
    RiskRejected,
    Vetoed,
    NoSignal,
    Expired,
}

impl DecisionTrace {
    pub fn new(token_mint: &str) -> Self {
        Self {
            trace_id: uuid_v4(),
            token_mint: token_mint.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            factor_signals: Vec::new(),
            composition_result: None,
            risk_result: None,
            execution_result: None,
            final_action: FinalAction::NoSignal,
        }
    }

    pub fn record_factor_signals(&mut self, signals: &[AlphaSignal]) {
        self.factor_signals = signals
            .iter()
            .map(|s| FactorSignalRecord {
                factor_name: s.factor_name.clone(),
                direction: s.direction,
                confidence: s.confidence,
                decayed_confidence: s.decayed_confidence(),
                expired: s.is_expired(),
                metadata: s.metadata.clone(),
            })
            .collect();
    }

    pub fn record_composition(&mut self, composed: &ComposedSignal) {
        self.composition_result = Some(CompositionRecord {
            direction: composed.direction,
            confidence: composed.confidence,
            contributing_factors: composed.contributing_factors.clone(),
            vetoed_by: composed.vetoed_by.clone(),
        });
        if composed.vetoed_by.is_some() {
            self.final_action = FinalAction::Vetoed;
        }
    }

    pub fn record_risk_approval(&mut self, position_size_sol: f64, checks: Vec<RiskCheckResult>) {
        self.risk_result = Some(RiskRecord {
            approved: true,
            reject_reason: None,
            position_size_sol,
            risk_checks: checks,
        });
    }

    pub fn record_risk_rejection(&mut self, reason: &str, checks: Vec<RiskCheckResult>) {
        self.risk_result = Some(RiskRecord {
            approved: false,
            reject_reason: Some(reason.to_string()),
            position_size_sol: 0.0,
            risk_checks: checks,
        });
        self.final_action = FinalAction::RiskRejected;
    }

    pub fn record_execution(
        &mut self,
        success: bool,
        tx_sig: Option<String>,
        slippage: u32,
        time_ms: u64,
    ) {
        self.execution_result = Some(ExecutionRecord {
            success,
            tx_signature: tx_sig,
            slippage_bps: slippage,
            execution_time_ms: time_ms,
        });
        if success {
            self.final_action = FinalAction::Executed;
        }
    }

    /// Serialize to JSON for event-store persistence.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Store for recent decision traces (in-memory ring buffer).
pub struct TraceStore {
    traces: std::sync::Mutex<std::collections::VecDeque<DecisionTrace>>,
    capacity: usize,
}

impl TraceStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            traces: std::sync::Mutex::new(std::collections::VecDeque::with_capacity(capacity)),
            capacity,
        }
    }

    pub fn push(&self, trace: DecisionTrace) {
        let mut traces = self.traces.lock().unwrap();
        if traces.len() >= self.capacity {
            traces.pop_front();
        }
        traces.push_back(trace);
    }

    pub fn recent(&self, count: usize) -> Vec<DecisionTrace> {
        let traces = self.traces.lock().unwrap();
        traces.iter().rev().take(count).cloned().collect()
    }

    pub fn find(&self, trace_id: &str) -> Option<DecisionTrace> {
        let traces = self.traces.lock().unwrap();
        traces.iter().find(|t| t.trace_id == trace_id).cloned()
    }

    pub fn count(&self) -> usize {
        self.traces.lock().unwrap().len()
    }
}

fn uuid_v4() -> String {
    // Simple UUID v4 without external dep (for minimal footprint)
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        now.as_secs() as u32,
        (now.subsec_nanos() >> 16) & 0xFFFF,
        now.subsec_nanos() & 0xFFF,
        0x8000 | (now.as_nanos() as u16 & 0x3FFF),
        now.as_nanos() as u64 & 0xFFFF_FFFF_FFFF,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use factor_core::AlphaSignal;

    #[test]
    fn test_decision_trace_lifecycle() {
        let mut trace = DecisionTrace::new("SOL/BONK");
        assert_eq!(trace.final_action, FinalAction::NoSignal);

        // Record factor signals
        let signals = vec![AlphaSignal::new(
            "swap-momentum",
            "SOL/BONK",
            Direction::Buy,
            0.8,
            120,
        )];
        trace.record_factor_signals(&signals);
        assert_eq!(trace.factor_signals.len(), 1);

        // Record composition
        let composed = ComposedSignal {
            token_mint: "SOL/BONK".into(),
            direction: Direction::Buy,
            confidence: 0.8,
            contributing_factors: vec!["swap-momentum".into()],
            vetoed_by: None,
            timestamp: chrono::Utc::now().timestamp(),
            predictions: vec![],
            diagnostics: None,
        };
        trace.record_composition(&composed);
        assert!(trace.composition_result.is_some());

        // Record risk approval
        trace.record_risk_approval(
            1.0,
            vec![RiskCheckResult {
                check_name: "max_positions".into(),
                passed: true,
                details: "2/10 positions used".into(),
            }],
        );
        assert!(trace.risk_result.as_ref().unwrap().approved);

        // Record execution
        trace.record_execution(true, Some("tx_abc".into()), 15, 250);
        assert_eq!(trace.final_action, FinalAction::Executed);
    }

    #[test]
    fn test_decision_trace_veto() {
        let mut trace = DecisionTrace::new("SOL/BONK");

        let composed = ComposedSignal {
            token_mint: "SOL/BONK".into(),
            direction: Direction::Buy,
            confidence: 0.0,
            contributing_factors: vec!["swap-momentum".into()],
            vetoed_by: Some("depth-quality".into()),
            timestamp: chrono::Utc::now().timestamp(),
            predictions: vec![],
            diagnostics: None,
        };
        trace.record_composition(&composed);
        assert_eq!(trace.final_action, FinalAction::Vetoed);
    }

    #[test]
    fn test_decision_trace_risk_rejection() {
        let mut trace = DecisionTrace::new("SOL/BONK");
        trace.record_risk_rejection("max positions exceeded", vec![]);
        assert_eq!(trace.final_action, FinalAction::RiskRejected);
    }

    #[test]
    fn test_trace_store() {
        let store = TraceStore::new(100);

        let trace = DecisionTrace::new("SOL/BONK");
        let id = trace.trace_id.clone();
        store.push(trace);

        assert_eq!(store.count(), 1);
        assert!(store.find(&id).is_some());

        let recent = store.recent(10);
        assert_eq!(recent.len(), 1);
    }

    #[test]
    fn test_trace_store_capacity() {
        let store = TraceStore::new(3);

        for _ in 0..5 {
            store.push(DecisionTrace::new("SOL"));
        }

        assert_eq!(store.count(), 3);
    }

    #[test]
    fn test_trace_serialization() {
        let trace = DecisionTrace::new("SOL/BONK");
        let json = trace.to_json();
        assert!(json.is_object());
        assert_eq!(json["token_mint"], "SOL/BONK");
    }
}
