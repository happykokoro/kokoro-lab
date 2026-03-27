use crate::context::{CopilotContext, FactorSummary};
use crate::types::{AnalysisResult, Recommendation, RecommendationPriority};

/// Analyzes factor performance and recommends adjustments.
pub struct FactorAdvisor;

impl FactorAdvisor {
    pub fn new() -> Self {
        Self
    }

    /// Analyze factor performance and suggest improvements.
    pub fn analyze(&self, ctx: &CopilotContext) -> AnalysisResult {
        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        let enabled: Vec<_> = ctx.factor_summary.iter().filter(|f| f.enabled).collect();
        let disabled: Vec<_> = ctx.factor_summary.iter().filter(|f| !f.enabled).collect();

        details.push(format!(
            "{} factors enabled, {} disabled",
            enabled.len(),
            disabled.len()
        ));

        // Identify underperforming factors
        for factor in &enabled {
            if factor.signal_count > 10 && factor.win_rate < 0.4 {
                recommendations.push(Recommendation {
                    action: format!("Consider disabling or re-tuning '{}'", factor.name),
                    reason: format!(
                        "Win rate {:.0}% over {} signals is below 40% threshold",
                        factor.win_rate * 100.0,
                        factor.signal_count
                    ),
                    priority: RecommendationPriority::High,
                    params: serde_json::json!({
                        "factor": factor.name,
                        "win_rate": factor.win_rate,
                        "signals": factor.signal_count,
                    }),
                });
            }

            if factor.pnl_contribution < -0.01 {
                recommendations.push(Recommendation {
                    action: format!("Factor '{}' has negative P&L contribution", factor.name),
                    reason: format!(
                        "Contributed {:.4} SOL — demote to Observer role for monitoring",
                        factor.pnl_contribution
                    ),
                    priority: RecommendationPriority::High,
                    params: serde_json::json!({
                        "factor": factor.name,
                        "pnl": factor.pnl_contribution,
                    }),
                });
            }

            if factor.avg_confidence < 0.2 && factor.signal_count > 5 {
                recommendations.push(Recommendation {
                    action: format!("Low confidence signals from '{}'", factor.name),
                    reason: format!(
                        "Average confidence {:.0}% — factor may need recalibration",
                        factor.avg_confidence * 100.0
                    ),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({
                        "factor": factor.name,
                        "avg_confidence": factor.avg_confidence,
                    }),
                });
            }
        }

        // Identify top performers
        let mut top_performers: Vec<&FactorSummary> = enabled
            .iter()
            .filter(|f| f.win_rate > 0.6 && f.signal_count > 5)
            .copied()
            .collect();
        top_performers.sort_by(|a, b| {
            b.pnl_contribution
                .partial_cmp(&a.pnl_contribution)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        if !top_performers.is_empty() {
            let names: Vec<_> = top_performers.iter().map(|f| f.name.as_str()).collect();
            details.push(format!("Top performers: {}", names.join(", ")));
        }

        // Role distribution check
        let primary_count = enabled.iter().filter(|f| f.role == "primary").count();
        let confirmation_count = enabled.iter().filter(|f| f.role == "confirmation").count();
        let filter_count = enabled.iter().filter(|f| f.role == "filter").count();

        details.push(format!(
            "Role distribution: {} primary, {} confirmation, {} filter",
            primary_count, confirmation_count, filter_count
        ));

        if primary_count == 0 {
            recommendations.push(Recommendation {
                action: "Add a primary factor".into(),
                reason: "No primary factors — pipeline cannot initiate trades".into(),
                priority: RecommendationPriority::Critical,
                params: serde_json::json!({}),
            });
        }

        if confirmation_count == 0 && primary_count > 1 {
            recommendations.push(Recommendation {
                action: "Add confirmation factors".into(),
                reason: "Multiple primaries without confirmation may produce noisy signals".into(),
                priority: RecommendationPriority::Low,
                params: serde_json::json!({}),
            });
        }

        // Strategy health summary
        let avg_win_rate = if !enabled.is_empty() {
            enabled.iter().map(|f| f.win_rate).sum::<f64>() / enabled.len() as f64
        } else {
            0.0
        };

        let summary = format!(
            "{} active factors, avg win rate {:.0}%, {} recommendations",
            enabled.len(),
            avg_win_rate * 100.0,
            recommendations.len()
        );

        AnalysisResult {
            summary,
            details,
            recommendations,
            confidence: 0.75,
        }
    }

    /// Suggest factors for a given market regime.
    pub fn suggest_for_regime(&self, regime: &str) -> Vec<Recommendation> {
        match regime {
            "Trending" => vec![
                Recommendation {
                    action: "Enable price-trend factor as Primary".into(),
                    reason: "Trending markets favor momentum-based factors".into(),
                    priority: RecommendationPriority::High,
                    params: serde_json::json!({"factor": "price-trend", "role": "primary"}),
                },
                Recommendation {
                    action: "Demote mean-reversion factors to Observer".into(),
                    reason: "Mean reversion underperforms in trending regimes".into(),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({}),
                },
            ],
            "Ranging" | "Volatile" => vec![
                Recommendation {
                    action: "Tighten filter thresholds".into(),
                    reason: format!(
                        "{} market — reduce false signals with stricter filters",
                        regime
                    ),
                    priority: RecommendationPriority::Medium,
                    params: serde_json::json!({"regime": regime}),
                },
                Recommendation {
                    action: "Reduce position sizes".into(),
                    reason: format!("{} conditions increase whipsaw risk", regime),
                    priority: RecommendationPriority::High,
                    params: serde_json::json!({"regime": regime}),
                },
            ],
            _ => vec![Recommendation {
                action: "Maintain current configuration".into(),
                reason: "Unknown regime — default settings recommended".into(),
                priority: RecommendationPriority::Low,
                params: serde_json::json!({"regime": regime}),
            }],
        }
    }
}

impl Default for FactorAdvisor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::*;

    fn make_ctx(factors: Vec<FactorSummary>) -> CopilotContext {
        CopilotContext {
            factor_summary: factors,
            strategy_name: "test-strategy".into(),
            market_regime: "Trending".into(),
            ..Default::default()
        }
    }

    #[test]
    fn detects_underperforming_factor() {
        let ctx = make_ctx(vec![FactorSummary {
            name: "bad-factor".into(),
            role: "primary".into(),
            enabled: true,
            win_rate: 0.3,
            signal_count: 20,
            avg_confidence: 0.5,
            pnl_contribution: -0.05,
        }]);
        let advisor = FactorAdvisor::new();
        let result = advisor.analyze(&ctx);
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.action.contains("bad-factor")));
    }

    #[test]
    fn identifies_top_performers() {
        let ctx = make_ctx(vec![FactorSummary {
            name: "good-factor".into(),
            role: "primary".into(),
            enabled: true,
            win_rate: 0.75,
            signal_count: 50,
            avg_confidence: 0.8,
            pnl_contribution: 0.5,
        }]);
        let advisor = FactorAdvisor::new();
        let result = advisor.analyze(&ctx);
        assert!(result.details.iter().any(|d| d.contains("good-factor")));
    }

    #[test]
    fn warns_no_primary() {
        let ctx = make_ctx(vec![FactorSummary {
            name: "filter-only".into(),
            role: "filter".into(),
            enabled: true,
            win_rate: 0.6,
            signal_count: 10,
            avg_confidence: 0.5,
            pnl_contribution: 0.0,
        }]);
        let advisor = FactorAdvisor::new();
        let result = advisor.analyze(&ctx);
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.priority == RecommendationPriority::Critical));
    }

    #[test]
    fn regime_suggestions_trending() {
        let advisor = FactorAdvisor::new();
        let recs = advisor.suggest_for_regime("Trending");
        assert!(!recs.is_empty());
        assert!(recs.iter().any(|r| r.action.contains("price-trend")));
    }

    #[test]
    fn regime_suggestions_volatile() {
        let advisor = FactorAdvisor::new();
        let recs = advisor.suggest_for_regime("Volatile");
        assert!(recs.iter().any(|r| r.action.contains("position sizes")));
    }
}
