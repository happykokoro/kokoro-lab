use crate::context::RiskState;
use crate::types::{AnalysisResult, Recommendation, RecommendationPriority};

/// Explains risk manager decisions in human-readable terms.
pub struct RiskExplainer;

/// A simplified risk decision for analysis.
#[derive(Debug, Clone)]
pub struct RiskDecisionData {
    pub approved: bool,
    pub reject_reason: Option<String>,
    pub signal_direction: String,
    pub signal_confidence: f64,
    pub position_size_sol: f64,
    pub checks: Vec<RiskCheckData>,
}

#[derive(Debug, Clone)]
pub struct RiskCheckData {
    pub name: String,
    pub passed: bool,
    pub details: String,
}

impl RiskExplainer {
    pub fn new() -> Self {
        Self
    }

    /// Explain a risk decision.
    pub fn explain_decision(&self, decision: &RiskDecisionData) -> AnalysisResult {
        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        if decision.approved {
            details.push(format!(
                "Signal approved: {} at {:.0}% confidence, size {:.2} SOL",
                decision.signal_direction,
                decision.signal_confidence * 100.0,
                decision.position_size_sol,
            ));
        } else {
            details.push(format!(
                "Signal rejected: {}",
                decision
                    .reject_reason
                    .as_deref()
                    .unwrap_or("unknown reason")
            ));
        }

        // Explain each check
        let failed_checks: Vec<_> = decision.checks.iter().filter(|c| !c.passed).collect();
        let passed_checks: Vec<_> = decision.checks.iter().filter(|c| c.passed).collect();

        details.push(format!(
            "{}/{} risk checks passed",
            passed_checks.len(),
            decision.checks.len()
        ));

        for check in &failed_checks {
            details.push(format!("FAILED: {} — {}", check.name, check.details));

            // Generate specific recommendations based on failed check
            let rec = match check.name.as_str() {
                "confidence_gate" => Some(Recommendation {
                    action: "Improve signal quality".into(),
                    reason: "Signal confidence below minimum threshold".into(),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({
                        "confidence": decision.signal_confidence,
                    }),
                }),
                "max_positions" => Some(Recommendation {
                    action: "Close existing positions or increase limit".into(),
                    reason: "Maximum open positions reached".into(),
                    priority: RecommendationPriority::Low,
                    params: serde_json::json!({}),
                }),
                "rate_limit" => Some(Recommendation {
                    action: "Wait for rate limit cooldown".into(),
                    reason: "Trading frequency limit exceeded".into(),
                    priority: RecommendationPriority::Low,
                    params: serde_json::json!({}),
                }),
                "circuit_breaker" => Some(Recommendation {
                    action: "Review portfolio drawdown".into(),
                    reason: "Circuit breaker triggered — portfolio at risk threshold".into(),
                    priority: RecommendationPriority::Critical,
                    params: serde_json::json!({}),
                }),
                "exposure_limit" => Some(Recommendation {
                    action: "Reduce exposure to this token".into(),
                    reason: "Per-token exposure limit reached".into(),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({}),
                }),
                _ => None,
            };

            if let Some(r) = rec {
                recommendations.push(r);
            }
        }

        let summary = if decision.approved {
            format!(
                "Approved {} signal ({:.0}% confidence)",
                decision.signal_direction,
                decision.signal_confidence * 100.0
            )
        } else {
            format!("Rejected: {} check(s) failed", failed_checks.len())
        };

        AnalysisResult {
            summary,
            details,
            recommendations,
            confidence: 0.9,
        }
    }

    /// Explain the current risk state.
    pub fn explain_state(&self, state: &RiskState) -> AnalysisResult {
        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        details.push(format!(
            "Portfolio heat: {:.1}%, Drawdown: {:.1}%, Open positions: {}",
            state.portfolio_heat * 100.0,
            state.current_drawdown * 100.0,
            state.open_positions
        ));

        details.push(format!("Market regime: {}", state.regime));

        if state.circuit_breaker_active {
            details.push("CIRCUIT BREAKER ACTIVE — no new trades allowed".into());
            recommendations.push(Recommendation {
                action: "Wait for drawdown recovery".into(),
                reason: "Circuit breaker will release when drawdown improves".into(),
                priority: RecommendationPriority::Critical,
                params: serde_json::json!({"drawdown": state.current_drawdown}),
            });
        }

        if state.portfolio_heat > 0.8 {
            recommendations.push(Recommendation {
                action: "Reduce portfolio exposure".into(),
                reason: format!(
                    "Portfolio heat at {:.0}% — close some positions",
                    state.portfolio_heat * 100.0
                ),
                priority: RecommendationPriority::High,
                params: serde_json::json!({"heat": state.portfolio_heat}),
            });
        }

        if state.current_drawdown > 0.2 {
            recommendations.push(Recommendation {
                action: "Review risk parameters".into(),
                reason: format!(
                    "Drawdown at {:.0}% — approaching circuit breaker threshold",
                    state.current_drawdown * 100.0
                ),
                priority: RecommendationPriority::High,
                params: serde_json::json!({"drawdown": state.current_drawdown}),
            });
        }

        let summary = if state.circuit_breaker_active {
            "Circuit breaker active — trading paused".into()
        } else if state.portfolio_heat > 0.8 {
            format!(
                "High exposure: {:.0}% portfolio heat",
                state.portfolio_heat * 100.0
            )
        } else {
            format!(
                "Normal: {:.0}% heat, {:.0}% drawdown",
                state.portfolio_heat * 100.0,
                state.current_drawdown * 100.0
            )
        };

        AnalysisResult {
            summary,
            details,
            recommendations,
            confidence: 0.9,
        }
    }
}

impl Default for RiskExplainer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explain_decision_approved_and_rejected() {
        let explainer = RiskExplainer::new();

        // Approved decision
        let approved = RiskDecisionData {
            approved: true,
            reject_reason: None,
            signal_direction: "Buy".into(),
            signal_confidence: 0.75,
            position_size_sol: 1.0,
            checks: vec![
                RiskCheckData {
                    name: "confidence_gate".into(),
                    passed: true,
                    details: "above threshold".into(),
                },
                RiskCheckData {
                    name: "max_positions".into(),
                    passed: true,
                    details: "2/5 positions".into(),
                },
            ],
        };
        let result = explainer.explain_decision(&approved);
        assert!(result.summary.contains("Approved"));
        assert!(result.recommendations.is_empty());

        // Rejected decision
        let rejected = RiskDecisionData {
            approved: false,
            reject_reason: Some("circuit breaker active".into()),
            signal_direction: "Buy".into(),
            signal_confidence: 0.6,
            position_size_sol: 1.0,
            checks: vec![RiskCheckData {
                name: "circuit_breaker".into(),
                passed: false,
                details: "drawdown -36%".into(),
            }],
        };
        let result = explainer.explain_decision(&rejected);
        assert!(result.summary.contains("Rejected"));
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.priority == RecommendationPriority::Critical));
    }

    #[test]
    fn explain_state_regimes() {
        let explainer = RiskExplainer::new();

        // Normal state
        let normal = RiskState {
            portfolio_heat: 0.3,
            current_drawdown: 0.05,
            open_positions: 2,
            circuit_breaker_active: false,
            regime: "Trending".into(),
        };
        assert!(explainer.explain_state(&normal).summary.contains("Normal"));

        // Circuit breaker active
        let cb = RiskState {
            portfolio_heat: 0.9,
            current_drawdown: 0.36,
            open_positions: 5,
            circuit_breaker_active: true,
            regime: "Volatile".into(),
        };
        let result = explainer.explain_state(&cb);
        assert!(result.summary.contains("Circuit breaker"));
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.priority == RecommendationPriority::Critical));

        // High heat
        let hot = RiskState {
            portfolio_heat: 0.85,
            current_drawdown: 0.15,
            open_positions: 4,
            circuit_breaker_active: false,
            regime: "Ranging".into(),
        };
        assert!(explainer
            .explain_state(&hot)
            .summary
            .contains("High exposure"));
    }
}
