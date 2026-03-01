use composer::Strategy;
use pipeline::Pipeline;
use tracing::info;

use crate::registry::FactorRegistry;

pub fn build_pipeline(
    strategy: &Strategy,
    enable: Option<&[String]>,
    disable: Option<&[String]>,
) -> Pipeline {
    let registry = FactorRegistry::new();
    let mut pipeline = Pipeline::new();

    for factor_cfg in strategy.factors.iter().filter(|f| f.enabled) {
        // Runtime filter: skip if not in enable list or in disable list
        if let Some(enabled) = enable {
            if !enabled.iter().any(|e| e == &factor_cfg.name) {
                continue;
            }
        }
        if let Some(disabled) = disable {
            if disabled.iter().any(|d| d == &factor_cfg.name) {
                continue;
            }
        }

        match registry.create(&factor_cfg.name, &factor_cfg.params) {
            Some(f) => {
                info!(
                    "Loaded factor: {} (role={:?})",
                    factor_cfg.name, factor_cfg.role
                );
                pipeline.add_factor(f);
            }
            None => {
                tracing::warn!(
                    "Factor '{}' not available (not compiled or unknown), skipping",
                    factor_cfg.name
                );
            }
        }
    }

    pipeline
}
