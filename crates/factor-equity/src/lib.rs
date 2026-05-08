mod mean_reversion;
mod momentum;
mod pairs;
mod sector_rotation;

pub use mean_reversion::MeanReversionFactor;
pub use momentum::MomentumFactor;
pub use pairs::PairsFactor;
pub use sector_rotation::SectorRotationFactor;

use factor_core::AlphaFactor;

/// Factory function for FactorRegistry integration.
/// Params: { "variant": "momentum" | "mean-reversion" | "pairs" | "sector-rotation" }
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn AlphaFactor>> {
    let variant = params
        .get("variant")
        .and_then(|v| v.as_str())
        .unwrap_or("momentum");

    match variant {
        "momentum" => Some(Box::new(MomentumFactor::from_params(params))),
        "mean-reversion" => Some(Box::new(MeanReversionFactor::from_params(params))),
        "pairs" => Some(Box::new(PairsFactor::from_params(params))),
        "sector-rotation" => Some(Box::new(SectorRotationFactor::from_params(params))),
        _ => {
            tracing::warn!("Unknown equity factor variant: {}", variant);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_from_params() {
        // All valid variants
        for (variant, expected_name) in [
            ("momentum", "equity-momentum"),
            ("mean-reversion", "equity-mean-reversion"),
            ("pairs", "equity-pairs"),
            ("sector-rotation", "equity-sector-rotation"),
        ] {
            let params = serde_json::json!({"variant": variant});
            let factor = create_from_params(&params);
            assert!(
                factor.is_some(),
                "variant '{}' should produce a factor",
                variant
            );
            assert_eq!(factor.unwrap().name(), expected_name);
        }

        // Unknown variant returns None
        assert!(create_from_params(&serde_json::json!({"variant": "nonexistent"})).is_none());

        // Default (no variant) returns momentum
        let default = create_from_params(&serde_json::json!({}));
        assert!(default.is_some());
        assert_eq!(default.unwrap().name(), "equity-momentum");
    }
}
