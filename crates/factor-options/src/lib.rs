mod vol_surface;
mod skew;
mod gamma_scalping;
mod calendar_spread;

pub use vol_surface::VolSurfaceFactor;
pub use skew::SkewFactor;
pub use gamma_scalping::GammaScalpingFactor;
pub use calendar_spread::CalendarSpreadFactor;

use factor_core::AlphaFactor;

/// Factory function for FactorRegistry integration.
/// Params: { "variant": "vol-surface" | "skew" | "gamma-scalping" | "calendar-spread" }
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn AlphaFactor>> {
    let variant = params
        .get("variant")
        .and_then(|v| v.as_str())
        .unwrap_or("vol-surface");

    match variant {
        "vol-surface" => Some(Box::new(VolSurfaceFactor::from_params(params))),
        "skew" => Some(Box::new(SkewFactor::from_params(params))),
        "gamma-scalping" => Some(Box::new(GammaScalpingFactor::from_params(params))),
        "calendar-spread" => Some(Box::new(CalendarSpreadFactor::from_params(params))),
        _ => {
            tracing::warn!("Unknown options factor variant: {}", variant);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_vol_surface_factor() {
        let params = serde_json::json!({"variant": "vol-surface"});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "options-vol-surface");
    }

    #[test]
    fn test_create_skew_factor() {
        let params = serde_json::json!({"variant": "skew"});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "options-skew");
    }

    #[test]
    fn test_create_gamma_scalping_factor() {
        let params = serde_json::json!({"variant": "gamma-scalping"});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "options-gamma-scalping");
    }

    #[test]
    fn test_create_calendar_spread_factor() {
        let params = serde_json::json!({"variant": "calendar-spread"});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "options-calendar-spread");
    }

    #[test]
    fn test_create_unknown_variant() {
        let params = serde_json::json!({"variant": "nonexistent"});
        let factor = create_from_params(&params);
        assert!(factor.is_none());
    }

    #[test]
    fn test_default_variant_is_vol_surface() {
        let params = serde_json::json!({});
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "options-vol-surface");
    }
}
