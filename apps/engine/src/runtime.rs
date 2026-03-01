use anyhow::Result;
use kokoro_proto::artifact::StrategyArtifact;
use pipeline::Pipeline;

/// Hydrate a Pipeline from a StrategyArtifact using the FactorRegistry.
pub fn hydrate_pipeline(art: &StrategyArtifact) -> Result<Pipeline> {
    let strategy = artifact::hydrate_strategy(art)?;
    Ok(factor_registry::build_pipeline(&strategy, None, None))
}
