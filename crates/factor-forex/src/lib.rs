mod carry;

pub use carry::CarryFactor;

use factor_core::AlphaFactor;

/// Factory function for FactorRegistry integration.
/// Params: { "variant": "carry" }
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn AlphaFactor>> {
    let variant = params
        .get("variant")
        .and_then(|v| v.as_str())
        .unwrap_or("carry");

    match variant {
        "carry" => Some(Box::new(CarryFactor::from_params(params))),
        _ => {
            tracing::warn!("Unknown forex factor variant: {}", variant);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_carry_factor() {
        let params = serde_json::json!({"variant": "carry"});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "forex-carry");
    }

    #[test]
    fn test_create_unknown_variant() {
        let params = serde_json::json!({"variant": "nonexistent"});
        let factor = create_from_params(&params);
        assert!(factor.is_none());
    }

    #[test]
    fn test_default_variant_is_carry() {
        let params = serde_json::json!({});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "forex-carry");
    }
}
