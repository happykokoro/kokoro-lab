use factor_registry::FactorRegistry;
use kokoro_proto::artifact;

/// Result of validating a StrategyArtifact.
#[derive(Debug, Clone)]
pub struct ValidationResult {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationResult {
    fn new() -> Self {
        Self {
            valid: true,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.valid = false;
        self.errors.push(msg.into());
    }

    fn warn(&mut self, msg: impl Into<String>) {
        self.warnings.push(msg.into());
    }

    /// Convert to the proto ValidationResult type.
    pub fn to_proto(&self) -> artifact::ValidationResult {
        artifact::ValidationResult {
            valid: self.valid,
            errors: self.errors.clone(),
            warnings: self.warnings.clone(),
        }
    }
}

/// Validate a StrategyArtifact against the factor registry and risk bounds.
pub fn validate_artifact(art: &artifact::StrategyArtifact) -> ValidationResult {
    let mut result = ValidationResult::new();

    // Version must be non-empty
    if art.version.is_empty() {
        result.error("artifact version is empty");
    }

    // Name must be non-empty
    if art.name.is_empty() {
        result.error("artifact name is empty");
    }

    // Validate pipeline config
    match &art.pipeline {
        Some(pipeline) => validate_pipeline(pipeline, &mut result),
        None => result.error("artifact has no pipeline config"),
    }

    // Validate risk config
    match &art.risk {
        Some(risk) => validate_risk(risk, &mut result),
        None => result.warn("artifact has no risk config, defaults will be used"),
    }

    // Validate checksum is present
    if art.checksum.is_empty() {
        result.warn("artifact has no checksum");
    } else if art.checksum.len() != 32 {
        result.warn(format!(
            "artifact checksum has unexpected length {} (expected 32 for SHA-256)",
            art.checksum.len()
        ));
    }

    result
}

fn validate_pipeline(pipeline: &artifact::PipelineConfig, result: &mut ValidationResult) {
    let registry = FactorRegistry::new();
    let available = registry.available_factors();

    if pipeline.factors.is_empty() {
        result.error("pipeline has no factors");
        return;
    }

    let mut has_enabled = false;
    for factor in &pipeline.factors {
        if factor.name.is_empty() {
            result.error("factor has empty name");
            continue;
        }

        if factor.enabled {
            has_enabled = true;

            // Check factor exists in registry
            if !available.contains(&factor.name.as_str()) {
                result.warn(format!(
                    "factor '{}' not found in registry (may not be compiled)",
                    factor.name
                ));
            }
        }

        // Weight sanity check
        if factor.weight < 0.0 {
            result.error(format!(
                "factor '{}' has negative weight {}",
                factor.name, factor.weight
            ));
        }
        if factor.weight > 10.0 {
            result.warn(format!(
                "factor '{}' has unusually high weight {}",
                factor.name, factor.weight
            ));
        }
    }

    if !has_enabled {
        result.error("pipeline has no enabled factors");
    }
}

fn validate_risk(risk: &kokoro_proto::common::RiskConfig, result: &mut ValidationResult) {
    if risk.max_position_size_sol <= 0.0 {
        result.error(format!(
            "max_position_size_sol must be positive, got {}",
            risk.max_position_size_sol
        ));
    }

    if risk.stop_loss_pct >= 0.0 {
        result.warn(format!(
            "stop_loss_pct is non-negative ({}), should typically be negative",
            risk.stop_loss_pct
        ));
    }

    if risk.stop_loss_pct < -100.0 {
        result.error(format!(
            "stop_loss_pct {} exceeds -100%",
            risk.stop_loss_pct
        ));
    }

    if risk.take_profit_pct <= 0.0 {
        result.warn(format!(
            "take_profit_pct is non-positive ({}), should typically be positive",
            risk.take_profit_pct
        ));
    }

    if risk.max_open_positions == 0 {
        result.warn("max_open_positions is 0, no positions can be opened");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversion::strategy_to_artifact;
    use composer::Strategy;

    fn valid_artifact() -> artifact::StrategyArtifact {
        let toml_str = r#"
[metadata]
name = "test"

[[factors]]
name = "hierarchical-filters"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 60

[risk]
max_position_sol = 1.0
stop_loss_pct = -10.0
take_profit_pct = 25.0
"#;
        let strategy = Strategy::from_toml(toml_str).unwrap();
        strategy_to_artifact(&strategy, "1.0.0")
    }

    #[test]
    fn test_valid_artifact_passes() {
        let art = valid_artifact();
        let result = validate_artifact(&art);
        assert!(result.valid, "errors: {:?}", result.errors);
    }

    #[test]
    fn test_empty_name_fails() {
        let mut art = valid_artifact();
        art.name = String::new();
        let result = validate_artifact(&art);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("name is empty")));
    }

    #[test]
    fn test_empty_version_fails() {
        let mut art = valid_artifact();
        art.version = String::new();
        let result = validate_artifact(&art);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("version is empty")));
    }

    #[test]
    fn test_no_pipeline_fails() {
        let mut art = valid_artifact();
        art.pipeline = None;
        let result = validate_artifact(&art);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("no pipeline")));
    }

    #[test]
    fn test_negative_weight_fails() {
        let mut art = valid_artifact();
        art.pipeline.as_mut().unwrap().factors[0].weight = -1.0;
        let result = validate_artifact(&art);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("negative weight")));
    }

    #[test]
    fn test_unknown_factor_warns() {
        let mut art = valid_artifact();
        art.pipeline.as_mut().unwrap().factors[0].name = "nonexistent-factor".to_string();
        let result = validate_artifact(&art);
        // Unknown factor is a warning, not an error (may not be compiled)
        assert!(result
            .warnings
            .iter()
            .any(|w| w.contains("not found in registry")));
    }

    #[test]
    fn test_bad_risk_bounds() {
        let mut art = valid_artifact();
        if let Some(risk) = art.risk.as_mut() {
            risk.stop_loss_pct = -200.0;
        }
        let result = validate_artifact(&art);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|e| e.contains("exceeds -100%")));
    }
}
