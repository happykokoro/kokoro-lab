use crate::types::{AnalysisResult, Recommendation, RecommendationPriority};
use serde::{Deserialize, Serialize};

/// Generates strategy TOML from structured parameters.
///
/// Does NOT use LLM — this is a template-based generator that creates
/// valid strategy configs from user-specified parameters. The app layer
/// can use this as a tool within an LLM copilot flow.
pub struct StrategyGenerator;

/// User-specified strategy parameters for generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategySpec {
    pub name: String,
    pub description: String,
    pub risk_level: String,
    pub factors: Vec<FactorSpec>,
    pub risk_params: RiskSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorSpec {
    pub name: String,
    pub role: String,
    pub weight: f64,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskSpec {
    pub max_position_size_sol: f64,
    pub max_positions: u32,
    pub stop_loss_pct: f64,
    pub take_profit_pct: f64,
}

impl Default for RiskSpec {
    fn default() -> Self {
        Self {
            max_position_size_sol: 1.0,
            max_positions: 3,
            stop_loss_pct: 5.0,
            take_profit_pct: 10.0,
        }
    }
}

impl StrategyGenerator {
    pub fn new() -> Self {
        Self
    }

    /// Generate a strategy TOML from a specification.
    pub fn generate(&self, spec: &StrategySpec) -> Result<String, String> {
        if spec.name.trim().is_empty() {
            return Err("Strategy name is required".into());
        }
        if spec.factors.is_empty() {
            return Err("At least one factor is required".into());
        }

        // Validate that at least one primary factor exists
        let has_primary = spec.factors.iter().any(|f| f.role == "primary");
        if !has_primary {
            return Err("At least one factor must have role 'primary'".into());
        }

        let mut toml = String::new();

        // Header
        toml.push_str(&format!(
            "[strategy]\nname = \"{}\"\ndescription = \"{}\"\nrisk_level = \"{}\"\n\n",
            escape_toml_string(&spec.name),
            escape_toml_string(&spec.description),
            spec.risk_level,
        ));

        // Risk section
        toml.push_str("[risk]\n");
        toml.push_str(&format!(
            "max_position_size_sol = {}\n",
            spec.risk_params.max_position_size_sol
        ));
        toml.push_str(&format!(
            "max_positions = {}\n",
            spec.risk_params.max_positions
        ));
        toml.push_str(&format!(
            "stop_loss_pct = {}\n",
            spec.risk_params.stop_loss_pct
        ));
        toml.push_str(&format!(
            "take_profit_pct = {}\n\n",
            spec.risk_params.take_profit_pct
        ));

        // Factors
        for factor in &spec.factors {
            toml.push_str("[[factors]]\n");
            toml.push_str(&format!(
                "name = \"{}\"\n",
                escape_toml_string(&factor.name)
            ));
            toml.push_str(&format!("role = \"{}\"\n", factor.role));
            toml.push_str("enabled = true\n");
            toml.push_str(&format!("weight = {}\n", factor.weight));

            // Add factor-specific params
            if let Some(obj) = factor.params.as_object() {
                if !obj.is_empty() {
                    toml.push_str("[factors.params]\n");
                    for (key, val) in obj {
                        match val {
                            serde_json::Value::Number(n) => {
                                toml.push_str(&format!("{} = {}\n", key, n));
                            }
                            serde_json::Value::String(s) => {
                                toml.push_str(&format!(
                                    "{} = \"{}\"\n",
                                    key,
                                    escape_toml_string(s)
                                ));
                            }
                            serde_json::Value::Bool(b) => {
                                toml.push_str(&format!("{} = {}\n", key, b));
                            }
                            _ => {}
                        }
                    }
                }
            }
            toml.push('\n');
        }

        Ok(toml)
    }

    /// Validate a strategy specification and return recommendations.
    pub fn validate_spec(&self, spec: &StrategySpec) -> AnalysisResult {
        let mut details = Vec::new();
        let mut recommendations = Vec::new();

        details.push(format!(
            "Strategy '{}' with {} factors",
            spec.name,
            spec.factors.len()
        ));

        // Check factor roles
        let primary_count = spec.factors.iter().filter(|f| f.role == "primary").count();
        let total_weight: f64 = spec.factors.iter().map(|f| f.weight).sum();

        if primary_count == 0 {
            recommendations.push(Recommendation {
                action: "Add a primary factor".into(),
                reason: "At least one factor must be primary to initiate trades".into(),
                priority: RecommendationPriority::Critical,
                params: serde_json::json!({}),
            });
        }

        if total_weight > 3.0 {
            recommendations.push(Recommendation {
                action: "Reduce total factor weights".into(),
                reason: format!(
                    "Total weight {:.1} is high — may cause overconfident signals",
                    total_weight
                ),
                priority: RecommendationPriority::Medium,
                params: serde_json::json!({"total_weight": total_weight}),
            });
        }

        // Check risk params
        if spec.risk_params.stop_loss_pct > 10.0 {
            recommendations.push(Recommendation {
                action: "Consider tighter stop loss".into(),
                reason: format!(
                    "{:.0}% stop loss is aggressive — consider 3-5%",
                    spec.risk_params.stop_loss_pct
                ),
                priority: RecommendationPriority::Medium,
                params: serde_json::json!({"stop_loss_pct": spec.risk_params.stop_loss_pct}),
            });
        }

        let summary = format!(
            "{} factors, {} primary, risk: {:.0}%SL/{:.0}%TP",
            spec.factors.len(),
            primary_count,
            spec.risk_params.stop_loss_pct,
            spec.risk_params.take_profit_pct
        );

        let confidence = if recommendations.is_empty() { 0.9 } else { 0.6 };

        AnalysisResult {
            summary,
            details,
            recommendations,
            confidence,
        }
    }
}

impl Default for StrategyGenerator {
    fn default() -> Self {
        Self::new()
    }
}

fn escape_toml_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_spec() -> StrategySpec {
        StrategySpec {
            name: "test-strategy".into(),
            description: "A test strategy".into(),
            risk_level: "medium".into(),
            factors: vec![
                FactorSpec {
                    name: "price-trend".into(),
                    role: "primary".into(),
                    weight: 1.0,
                    params: serde_json::json!({"period": 20}),
                },
                FactorSpec {
                    name: "order-flow".into(),
                    role: "confirmation".into(),
                    weight: 0.5,
                    params: serde_json::json!({}),
                },
            ],
            risk_params: RiskSpec::default(),
        }
    }

    #[test]
    fn generates_valid_toml() {
        let gen = StrategyGenerator::new();
        let toml_str = gen.generate(&make_spec()).unwrap();
        assert!(toml_str.contains("[strategy]"));
        assert!(toml_str.contains("name = \"test-strategy\""));
        assert!(toml_str.contains("[[factors]]"));
        assert!(toml_str.contains("role = \"primary\""));
        assert!(toml_str.contains("[risk]"));
    }

    #[test]
    fn rejects_invalid_specs() {
        let gen = StrategyGenerator::new();

        // Empty name
        let mut spec = make_spec();
        spec.name = "".into();
        assert!(gen.generate(&spec).is_err());

        // No factors
        let mut spec = make_spec();
        spec.factors = vec![];
        assert!(gen.generate(&spec).is_err());

        // No primary role
        let mut spec = make_spec();
        for f in &mut spec.factors {
            f.role = "confirmation".into();
        }
        assert!(gen.generate(&spec).is_err());
    }

    #[test]
    fn validate_spec_catches_issues() {
        let gen = StrategyGenerator::new();
        let mut spec = make_spec();
        spec.risk_params.stop_loss_pct = 15.0;
        let result = gen.validate_spec(&spec);
        assert!(result
            .recommendations
            .iter()
            .any(|r| r.action.contains("stop loss")));
    }
}
