use anyhow::Result;
use kokoro_proto::artifact::StrategyArtifact;

/// Load a strategy artifact from disk. Supports:
/// - `.binpb` — binary protobuf
/// - `.json`  — JSON (artifact format)
/// - `.toml`  — legacy TOML strategy (auto-converted to artifact)
///
/// If `SOPS_AGE_KEY` env var is set and the path ends with `.toml`, decrypts
/// via `sops --decrypt` before parsing.
pub async fn load_artifact(path: &str) -> Result<StrategyArtifact> {
    if path.ends_with(".binpb") {
        let bytes = tokio::fs::read(path).await?;
        Ok(artifact::from_binpb(&bytes)?)
    } else if path.ends_with(".json") {
        let bytes = tokio::fs::read(path).await?;
        let json_str = String::from_utf8(bytes)?;
        Ok(artifact::from_json(&json_str)?)
    } else if path.ends_with(".toml") {
        let content = decrypt_strategy_if_needed(path).await?;
        let strategy = composer::Strategy::from_toml(&content)?;
        Ok(artifact::strategy_to_artifact(&strategy, "1.0.0"))
    } else {
        anyhow::bail!("Unknown artifact format: {}", path)
    }
}

use shared::sops::decrypt_strategy_if_needed;
