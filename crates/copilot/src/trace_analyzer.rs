use crate::types::{AnalysisResult, Recommendation, RecommendationPriority};

/// Analyzes decision traces to explain why specific trading decisions were made.
///
/// This is pure analysis logic — it does NOT call an LLM. Instead, it produces
/// structured explanations from trace data that can be:
/// 1. Displayed directly to the user
/// 2. Fed into an LLM prompt at the app layer for natural language generation
pub struct TraceAnalyzer;

/// Simplified trace representation for analysis (avoids depending on decision-trace crate).
#[derive(Debug, Clone)]
pub struct TraceData {
    pub trace_id: String,
    pub token_mint: String,
    pub timestamp: i64,
    pub factor_signals: Vec<FactorSignalData>,
    pub composed_direction: Option<String>,
    pub composed_confidence: Option<f64>,
    pub contributing_factors: Vec<String>,
    pub vetoed_by: Option<String>,
    pub risk_approved: Option<bool>,
    pub risk_reject_reason: Option<String>,
    pub final_action: String,
    pub execution_success: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct FactorSignalData {
    pub factor_name: String,
    pub direction: String,
    pub confidence: f64,
    pub expired: bool,
}

impl TraceAnalyzer {
    pub fn new() -> Self {
        Self
    }

    /// Analyze a single decision trace and produce a structured explanation.
    pub fn analyze_trace(&self, trace: &TraceData) -> AnalysisResult {
        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        // 1. Summarize factor signals
        let active_signals: Vec<_> = trace.factor_signals.iter().filter(|s| !s.expired).collect();
        let expired_signals: Vec<_> = trace.factor_signals.iter().filter(|s| s.expired).collect();

        details.push(format!(
            "{} active factor signals, {} expired",
            active_signals.len(),
            expired_signals.len()
        ));

        // Classify signal agreement
        let buy_count = active_signals
            .iter()
            .filter(|s| s.direction == "Buy")
            .count();
        let sell_count = active_signals
            .iter()
            .filter(|s| s.direction == "Sell")
            .count();

        if buy_count > 0 && sell_count > 0 {
            details.push(format!(
                "Factor disagreement: {} buy vs {} sell signals",
                buy_count, sell_count
            ));
        }

        // 2. Explain composition outcome
        if let Some(ref dir) = trace.composed_direction {
            let conf = trace.composed_confidence.unwrap_or(0.0);
            details.push(format!(
                "Composed signal: {} at {:.1}% confidence from [{}]",
                dir,
                conf * 100.0,
                trace.contributing_factors.join(", ")
            ));

            if conf < 0.3 {
                recommendations.push(Recommendation {
                    action: "Review factor weights".into(),
                    reason: "Low composition confidence suggests factors are not converging".into(),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({"confidence": conf}),
                });
            }
        }

        // 3. Explain veto
        if let Some(ref veto) = trace.vetoed_by {
            details.push(format!("Signal vetoed by filter: {}", veto));
            recommendations.push(Recommendation {
                action: format!("Review {} filter thresholds", veto),
                reason: "Frequent vetoes may indicate overly aggressive filtering".into(),
                priority: RecommendationPriority::Low,
                params: serde_json::json!({"filter": veto}),
            });
        }

        // 4. Explain risk decision
        match trace.risk_approved {
            Some(true) => details.push("Risk manager approved the signal".into()),
            Some(false) => {
                let reason = trace
                    .risk_reject_reason
                    .as_deref()
                    .unwrap_or("unknown reason");
                details.push(format!("Risk manager rejected: {}", reason));
            }
            None => details.push("Signal did not reach risk evaluation".into()),
        }

        // 5. Explain final action
        let summary = match trace.final_action.as_str() {
            "Executed" => {
                let success = trace.execution_success.unwrap_or(false);
                if success {
                    "Trade was executed successfully".into()
                } else {
                    recommendations.push(Recommendation {
                        action: "Check execution parameters".into(),
                        reason: "Execution failed — review slippage settings".into(),
                        priority: RecommendationPriority::High,
                        params: serde_json::json!({}),
                    });
                    "Trade execution attempted but failed".into()
                }
            }
            "RiskRejected" => "Signal was rejected by risk manager".into(),
            "Vetoed" => format!(
                "Signal was vetoed by {} filter",
                trace.vetoed_by.as_deref().unwrap_or("unknown")
            ),
            "NoSignal" => "No actionable signal was generated".into(),
            "Expired" => {
                recommendations.push(Recommendation {
                    action: "Consider increasing TTL".into(),
                    reason: "Signal expired before processing".into(),
                    priority: RecommendationPriority::Low,
                    params: serde_json::json!({}),
                });
                "Signal expired before it could be acted upon".into()
            }
            other => format!("Final action: {}", other),
        };

        // Check for high expiration rate
        if expired_signals.len() > active_signals.len() {
            recommendations.push(Recommendation {
                action: "Increase factor TTL values".into(),
                reason: "More signals are expiring than remaining active".into(),
                priority: RecommendationPriority::Medium,
                params: serde_json::json!({
                    "expired": expired_signals.len(),
                    "active": active_signals.len(),
                }),
            });
        }

        AnalysisResult {
            summary,
            details,
            recommendations,
            confidence: 0.8,
        }
    }

    /// Analyze multiple traces to find patterns.
    pub fn analyze_batch(&self, traces: &[TraceData]) -> AnalysisResult {
        if traces.is_empty() {
            return AnalysisResult {
                summary: "No traces to analyze".into(),
                details: vec![],
                recommendations: vec![],
                confidence: 0.0,
            };
        }

        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        let total = traces.len();
        let executed = traces
            .iter()
            .filter(|t| t.final_action == "Executed")
            .count();
        let rejected = traces
            .iter()
            .filter(|t| t.final_action == "RiskRejected")
            .count();
        let vetoed = traces.iter().filter(|t| t.final_action == "Vetoed").count();
        let no_signal = traces
            .iter()
            .filter(|t| t.final_action == "NoSignal")
            .count();

        details.push(format!(
            "Analyzed {} traces: {} executed, {} rejected, {} vetoed, {} no signal",
            total, executed, rejected, vetoed, no_signal
        ));

        let execution_rate = executed as f64 / total as f64;
        details.push(format!("Execution rate: {:.1}%", execution_rate * 100.0));

        if execution_rate <= 0.1 {
            recommendations.push(Recommendation {
                action: "Relax risk constraints".into(),
                reason: format!(
                    "Only {:.1}% of signals are being executed",
                    execution_rate * 100.0
                ),
                priority: RecommendationPriority::High,
                params: serde_json::json!({"execution_rate": execution_rate}),
            });
        }

        let veto_rate = vetoed as f64 / total as f64;
        if veto_rate > 0.3 {
            // Find most common veto filter
            let mut veto_counts: std::collections::HashMap<&str, usize> =
                std::collections::HashMap::new();
            for t in traces {
                if let Some(ref v) = t.vetoed_by {
                    *veto_counts.entry(v.as_str()).or_default() += 1;
                }
            }
            let top_veto = veto_counts
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(name, _)| name.to_string());

            recommendations.push(Recommendation {
                action: "Review filter aggressiveness".into(),
                reason: format!(
                    "{:.0}% of signals are being vetoed{}",
                    veto_rate * 100.0,
                    top_veto
                        .map(|v| format!(", mostly by {}", v))
                        .unwrap_or_default()
                ),
                priority: RecommendationPriority::Medium,
                params: serde_json::json!({"veto_rate": veto_rate}),
            });
        }

        AnalysisResult {
            summary: format!(
                "{} traces analyzed: {:.0}% execution rate",
                total,
                execution_rate * 100.0
            ),
            details,
            recommendations,
            confidence: 0.85,
        }
    }
}

impl Default for TraceAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_trace(action: &str, vetoed_by: Option<&str>) -> TraceData {
        TraceData {
            trace_id: "t1".into(),
            token_mint: "SOL".into(),
            timestamp: 1000,
            factor_signals: vec![
                FactorSignalData {
                    factor_name: "price-trend".into(),
                    direction: "Buy".into(),
                    confidence: 0.7,
                    expired: false,
                },
                FactorSignalData {
                    factor_name: "order-flow".into(),
                    direction: "Buy".into(),
                    confidence: 0.5,
                    expired: false,
                },
            ],
            composed_direction: Some("Buy".into()),
            composed_confidence: Some(0.65),
            contributing_factors: vec!["price-trend".into(), "order-flow".into()],
            vetoed_by: vetoed_by.map(String::from),
            risk_approved: Some(action == "Executed"),
            risk_reject_reason: if action == "RiskRejected" {
                Some("max positions reached".into())
            } else {
                None
            },
            final_action: action.into(),
            execution_success: if action == "Executed" {
                Some(true)
            } else {
                None
            },
        }
    }

    #[test]
    fn analyze_trace_actions() {
        let analyzer = TraceAnalyzer::new();

        // Executed
        let result = analyzer.analyze_trace(&make_trace("Executed", None));
        assert!(result.summary.contains("executed successfully"));
        assert!(!result.details.is_empty());

        // Vetoed
        let result = analyzer.analyze_trace(&make_trace("Vetoed", Some("enhanced-filter")));
        assert!(result.summary.contains("vetoed"));
        assert!(result.details.iter().any(|d| d.contains("enhanced-filter")));

        // Risk rejected
        let result = analyzer.analyze_trace(&make_trace("RiskRejected", None));
        assert!(result.summary.contains("rejected"));
    }

    #[test]
    fn analyze_expired_trace() {
        let analyzer = TraceAnalyzer::new();
        let mut trace = make_trace("Expired", None);
        trace.factor_signals[0].expired = true;
        trace.factor_signals[1].expired = true;
        let result = analyzer.analyze_trace(&trace);
        assert!(result.summary.contains("expired"));
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.action.contains("TTL")));
    }

    #[test]
    fn analyze_batch_low_execution() {
        let analyzer = TraceAnalyzer::new();
        let traces: Vec<_> = (0..10)
            .map(|i| {
                if i < 1 {
                    make_trace("Executed", None)
                } else {
                    make_trace("RiskRejected", None)
                }
            })
            .collect();
        let result = analyzer.analyze_batch(&traces);
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.action.contains("risk")));
    }

    #[test]
    fn analyze_batch_high_veto_rate() {
        let analyzer = TraceAnalyzer::new();
        let traces: Vec<_> = (0..10)
            .map(|i| {
                if i < 4 {
                    make_trace("Vetoed", Some("enhanced-filter"))
                } else {
                    make_trace("Executed", None)
                }
            })
            .collect();
        let result = analyzer.analyze_batch(&traces);
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.action.contains("filter")));
    }

}
