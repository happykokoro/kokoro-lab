use anyhow::{Context, Result};
use kokoro_proto::artifact::StrategyArtifact;
use prost::Message;

/// Serialize a StrategyArtifact to binary protobuf (.binpb).
pub fn to_binpb(artifact: &StrategyArtifact) -> Vec<u8> {
    artifact.encode_to_vec()
}

/// Deserialize a StrategyArtifact from binary protobuf (.binpb).
pub fn from_binpb(data: &[u8]) -> Result<StrategyArtifact> {
    StrategyArtifact::decode(data).context("failed to decode StrategyArtifact from binpb")
}

/// Serialize a StrategyArtifact to JSON string.
pub fn to_json(artifact: &StrategyArtifact) -> Result<String> {
    // prost doesn't derive serde traits, so we do a manual JSON mapping
    // using prost's built-in encoding + serde_json for the map fields.
    let json = serde_json::json!({
        "version": artifact.version,
        "name": artifact.name,
        "description": artifact.description,
        "created_at_ms": artifact.created_at_ms,
        "checksum_hex": hex_encode(&artifact.checksum),
        "pipeline": artifact.pipeline.as_ref().map(|p| serde_json::json!({
            "factors": p.factors.iter().map(|f| serde_json::json!({
                "name": f.name,
                "enabled": f.enabled,
                "scope": f.scope,
                "role": f.role,
                "weight": f.weight,
                "ttl_seconds": f.ttl_seconds,
                "circuit_breaker_consecutive_losses": f.circuit_breaker_consecutive_losses,
                "risk_budget_pct": f.risk_budget_pct,
                "params_json": f.params_json,
            })).collect::<Vec<_>>(),
            "pipeline_tick_ms": p.pipeline_tick_ms,
            "max_parallel_factors": p.max_parallel_factors,
        })),
        "risk": artifact.risk.as_ref().map(|r| serde_json::json!({
            "max_open_positions": r.max_open_positions,
            "max_position_size_sol": r.max_position_size_sol,
            "stop_loss_pct": r.stop_loss_pct,
            "take_profit_pct": r.take_profit_pct,
            "max_exposure_per_token_pct": r.max_exposure_per_token_pct,
            "max_trades_per_hour": r.max_trades_per_hour,
            "min_confidence_override": r.min_confidence_override,
            "auto_execute": r.auto_execute,
            "approval_ttl_secs": r.approval_ttl_secs,
            "denomination": r.denomination,
        })),
        "composition": artifact.composition.as_ref().map(|c| serde_json::json!({
            "require_primary": c.require_primary,
            "amplification_cap": c.amplification_cap,
            "correlation_warning_threshold": c.correlation_warning_threshold,
        })),
        "execution": artifact.execution.as_ref().map(|e| serde_json::json!({
            "executor_type": e.executor_type,
            "slippage_bps": e.slippage_bps,
            "max_retry_attempts": e.max_retry_attempts,
            "timeout_ms": e.timeout_ms,
            "priority_fee_strategy": e.priority_fee_strategy,
            "fixed_priority_fee": e.fixed_priority_fee,
        })),
        "metadata": artifact.metadata,
    });
    serde_json::to_string_pretty(&json).context("failed to serialize artifact to JSON")
}

/// Deserialize a StrategyArtifact from JSON string.
/// Note: this expects the binary protobuf round-trip format, not the pretty JSON.
/// For JSON interop, use `from_binpb(base64_decode(json["binpb_base64"]))`.
/// This function reads the structured JSON format produced by `to_json`.
pub fn from_json(json_str: &str) -> Result<StrategyArtifact> {
    let v: serde_json::Value = serde_json::from_str(json_str).context("failed to parse JSON")?;

    let version = v["version"].as_str().unwrap_or_default().to_string();
    let name = v["name"].as_str().unwrap_or_default().to_string();
    let description = v["description"].as_str().unwrap_or_default().to_string();
    let created_at_ms = v["created_at_ms"].as_i64().unwrap_or_default();
    let checksum = v["checksum_hex"]
        .as_str()
        .map(hex_decode)
        .unwrap_or_default();

    let pipeline = v["pipeline"].as_object().map(|p| {
        let factors = p["factors"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|f| kokoro_proto::common::FactorConfig {
                        name: f["name"].as_str().unwrap_or_default().to_string(),
                        enabled: f["enabled"].as_bool().unwrap_or_default(),
                        scope: f["scope"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|s| s.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        role: f["role"].as_i64().unwrap_or_default() as i32,
                        weight: f["weight"].as_f64().unwrap_or_default(),
                        ttl_seconds: f["ttl_seconds"].as_u64().unwrap_or_default(),
                        circuit_breaker_consecutive_losses: f["circuit_breaker_consecutive_losses"]
                            .as_u64()
                            .map(|v| v as u32),
                        risk_budget_pct: f["risk_budget_pct"].as_f64(),
                        params_json: f["params_json"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        kokoro_proto::artifact::PipelineConfig {
            factors,
            pipeline_tick_ms: p["pipeline_tick_ms"].as_u64().unwrap_or_default() as u32,
            max_parallel_factors: p["max_parallel_factors"].as_u64().unwrap_or_default() as u32,
        }
    });

    let risk = v["risk"]
        .as_object()
        .map(|r| kokoro_proto::common::RiskConfig {
            max_open_positions: r["max_open_positions"].as_u64().unwrap_or_default() as u32,
            max_position_size_sol: r["max_position_size_sol"].as_f64().unwrap_or_default(),
            stop_loss_pct: r["stop_loss_pct"].as_f64().unwrap_or_default(),
            take_profit_pct: r["take_profit_pct"].as_f64().unwrap_or_default(),
            max_exposure_per_token_pct: r["max_exposure_per_token_pct"]
                .as_f64()
                .unwrap_or_default(),
            max_trades_per_hour: r["max_trades_per_hour"].as_u64().unwrap_or_default() as u32,
            min_confidence_override: r["min_confidence_override"].as_f64().unwrap_or_default(),
            auto_execute: r["auto_execute"].as_bool().unwrap_or_default(),
            approval_ttl_secs: r["approval_ttl_secs"].as_i64().unwrap_or_default(),
            denomination: r["denomination"].as_str().unwrap_or_default().to_string(),
        });

    let composition =
        v["composition"]
            .as_object()
            .map(|c| kokoro_proto::common::CompositionConfig {
                require_primary: c["require_primary"].as_bool().unwrap_or_default(),
                amplification_cap: c["amplification_cap"].as_f64().unwrap_or_default(),
                correlation_warning_threshold: c["correlation_warning_threshold"]
                    .as_f64()
                    .unwrap_or_default(),
            });

    let execution = v["execution"]
        .as_object()
        .map(|e| kokoro_proto::artifact::ExecutionConfig {
            executor_type: e["executor_type"].as_str().unwrap_or_default().to_string(),
            slippage_bps: e["slippage_bps"].as_f64().unwrap_or_default(),
            max_retry_attempts: e["max_retry_attempts"].as_f64().unwrap_or_default(),
            timeout_ms: e["timeout_ms"].as_u64().unwrap_or_default() as u32,
            priority_fee_strategy: e["priority_fee_strategy"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            fixed_priority_fee: e["fixed_priority_fee"].as_u64().unwrap_or_default(),
        });

    let metadata = v["metadata"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    Ok(StrategyArtifact {
        version,
        name,
        description,
        created_at_ms,
        checksum,
        pipeline,
        risk,
        composition,
        execution,
        metadata,
    })
}

fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversion::strategy_to_artifact;
    use composer::Strategy;

    fn sample_artifact() -> StrategyArtifact {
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
    fn test_binpb_roundtrip() {
        let original = sample_artifact();
        let bytes = to_binpb(&original);
        assert!(!bytes.is_empty());

        let decoded = from_binpb(&bytes).unwrap();
        assert_eq!(decoded.name, original.name);
        assert_eq!(decoded.version, original.version);
        assert_eq!(decoded.checksum, original.checksum);
        assert_eq!(
            decoded.pipeline.as_ref().unwrap().factors.len(),
            original.pipeline.as_ref().unwrap().factors.len()
        );
    }

    #[test]
    fn test_json_roundtrip() {
        let original = sample_artifact();
        let json = to_json(&original).unwrap();
        assert!(json.contains("test"));
        assert!(json.contains("hierarchical-filters"));

        let decoded = from_json(&json).unwrap();
        assert_eq!(decoded.name, original.name);
        assert_eq!(decoded.version, original.version);
        assert_eq!(decoded.checksum, original.checksum);
    }

    #[test]
    fn test_binpb_invalid_data() {
        let result = from_binpb(&[0xFF, 0xFF, 0xFF]);
        assert!(result.is_err());
    }

    #[test]
    fn test_hex_roundtrip() {
        let data = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let hex = hex_encode(&data);
        assert_eq!(hex, "deadbeef");
        let back = hex_decode(&hex);
        assert_eq!(back, data);
    }
}
