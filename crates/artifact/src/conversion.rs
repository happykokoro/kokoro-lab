use anyhow::Result;
use composer::Strategy;
use factor_core::FactorRole;
use kokoro_proto::{artifact, common};

use crate::types::ArtifactBuilder;

/// Convert a parsed Strategy (from TOML) into a proto StrategyArtifact.
pub fn strategy_to_artifact(strategy: &Strategy, version: &str) -> artifact::StrategyArtifact {
    let factors: Vec<common::FactorConfig> = strategy
        .factors
        .iter()
        .map(|f| common::FactorConfig {
            name: f.name.clone(),
            enabled: f.enabled,
            scope: f.scope.clone(),
            role: role_to_proto(f.role) as i32,
            weight: f.weight,
            ttl_seconds: f.ttl_seconds,
            circuit_breaker_consecutive_losses: f.circuit_breaker_consecutive_losses,
            risk_budget_pct: f.risk_budget_pct,
            params_json: serde_json::to_string(&f.params).unwrap_or_default(),
        })
        .collect();

    let pipeline_config = artifact::PipelineConfig {
        factors,
        pipeline_tick_ms: 0,
        max_parallel_factors: 0,
    };

    let risk_config = common::RiskConfig {
        max_open_positions: strategy.risk.max_open_positions,
        max_position_size_sol: strategy.risk.max_position,
        stop_loss_pct: strategy.risk.stop_loss_pct,
        take_profit_pct: strategy.risk.take_profit_pct,
        ..Default::default()
    };

    let composition_config = common::CompositionConfig {
        require_primary: strategy.composition.require_primary,
        amplification_cap: strategy.composition.amplification_cap,
        correlation_warning_threshold: strategy.composition.correlation_warning_threshold,
    };

    ArtifactBuilder::new(&strategy.metadata.name, version)
        .description(&strategy.metadata.description)
        .pipeline(pipeline_config)
        .risk(risk_config)
        .composition(composition_config)
        .build()
}

/// Hydrate a proto StrategyArtifact back into a runtime Strategy.
pub fn hydrate_strategy(art: &artifact::StrategyArtifact) -> Result<Strategy> {
    let factors = match &art.pipeline {
        Some(pipeline) => pipeline
            .factors
            .iter()
            .map(|f| {
                let params: serde_json::Value = if f.params_json.is_empty() {
                    serde_json::Value::Object(serde_json::Map::new())
                } else {
                    serde_json::from_str(&f.params_json).unwrap_or_default()
                };

                factor_core::FactorConfig {
                    name: f.name.clone(),
                    enabled: f.enabled,
                    scope: f.scope.clone(),
                    role: role_from_proto(f.role),
                    weight: f.weight,
                    ttl_seconds: f.ttl_seconds,
                    circuit_breaker_consecutive_losses: f.circuit_breaker_consecutive_losses,
                    risk_budget_pct: f.risk_budget_pct,
                    params,
                }
            })
            .collect(),
        None => Vec::new(),
    };

    let risk = match &art.risk {
        Some(r) => composer::RiskConfig {
            max_position: r.max_position_size_sol,
            max_open_positions: r.max_open_positions,
            stop_loss_pct: r.stop_loss_pct,
            take_profit_pct: r.take_profit_pct,
        },
        None => composer::RiskConfig::default(),
    };

    let composition = match &art.composition {
        Some(c) => factor_core::CompositionConfig {
            require_primary: c.require_primary,
            amplification_cap: c.amplification_cap,
            correlation_warning_threshold: c.correlation_warning_threshold,
        },
        None => factor_core::CompositionConfig::default(),
    };

    Ok(Strategy {
        metadata: composer::StrategyMetadata {
            name: art.name.clone(),
            description: art.description.clone(),
        },
        factors,
        composition,
        risk,
    })
}

fn role_to_proto(role: FactorRole) -> common::FactorRole {
    match role {
        FactorRole::Primary => common::FactorRole::Primary,
        FactorRole::Confirmation => common::FactorRole::Confirmation,
        FactorRole::Filter => common::FactorRole::Filter,
        FactorRole::Observer => common::FactorRole::Observer,
    }
}

fn role_from_proto(value: i32) -> FactorRole {
    match common::FactorRole::try_from(value) {
        Ok(common::FactorRole::Primary) => FactorRole::Primary,
        Ok(common::FactorRole::Confirmation) => FactorRole::Confirmation,
        Ok(common::FactorRole::Filter) => FactorRole::Filter,
        Ok(common::FactorRole::Observer) => FactorRole::Observer,
        _ => FactorRole::Observer, // default for unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_strategy() -> Strategy {
        let toml_str = r#"
[metadata]
name = "test-strategy"
description = "A test strategy"

[[factors]]
name = "hierarchical-filters"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 60

[[factors]]
name = "order-flow"
enabled = true
role = "confirmation"
weight = 0.5
ttl_seconds = 30

[composition]
require_primary = true
amplification_cap = 1.2

[risk]
max_position_sol = 0.5
max_open_positions = 2
stop_loss_pct = -10.0
take_profit_pct = 25.0
"#;
        Strategy::from_toml(toml_str).unwrap()
    }

    #[test]
    fn test_roundtrip_strategy_to_artifact_and_back() {
        let original = sample_strategy();
        let artifact = strategy_to_artifact(&original, "1.0.0");

        assert_eq!(artifact.name, "test-strategy");
        assert_eq!(artifact.version, "1.0.0");
        assert!(!artifact.checksum.is_empty());

        let hydrated = hydrate_strategy(&artifact).unwrap();
        assert_eq!(hydrated.metadata.name, original.metadata.name);
        assert_eq!(hydrated.factors.len(), original.factors.len());
        assert_eq!(hydrated.factors[0].name, "hierarchical-filters");
        assert_eq!(hydrated.factors[0].role, FactorRole::Primary);
        assert_eq!(hydrated.factors[1].name, "order-flow");
        assert_eq!(hydrated.factors[1].role, FactorRole::Confirmation);
        assert!((hydrated.risk.stop_loss_pct - original.risk.stop_loss_pct).abs() < f64::EPSILON);
        assert_eq!(hydrated.composition.require_primary, true);
    }

    #[test]
    fn test_hydrate_empty_artifact() {
        let art = kokoro_proto::artifact::StrategyArtifact::default();
        let strategy = hydrate_strategy(&art).unwrap();
        assert!(strategy.factors.is_empty());
    }

    #[test]
    fn test_role_roundtrip() {
        for role in [
            FactorRole::Primary,
            FactorRole::Confirmation,
            FactorRole::Filter,
            FactorRole::Observer,
        ] {
            let proto_val = role_to_proto(role) as i32;
            let back = role_from_proto(proto_val);
            assert_eq!(back, role);
        }
    }
}
