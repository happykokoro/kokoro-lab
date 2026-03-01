use std::collections::HashMap;

use factor_core::AlphaFactor;

type FactorFactory = fn(&serde_json::Value) -> Option<Box<dyn AlphaFactor>>;

pub struct FactorRegistry {
    factories: HashMap<String, FactorFactory>,
}

impl Default for FactorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FactorRegistry {
    /// Create a registry with all built-in factors registered.
    pub fn new() -> Self {
        let mut registry = Self::empty();

        #[cfg(feature = "factor-swap-momentum")]
        registry.register("swap-momentum", factor_swap_momentum::create_from_params);

        #[cfg(feature = "factor-price-trend")]
        registry.register("price-trend", factor_price_trend::create_from_params);

        #[cfg(feature = "factor-order-flow")]
        registry.register("order-flow", factor_order_flow::create_from_params);

        #[cfg(feature = "factor-cluster-activity")]
        registry.register(
            "cluster-activity",
            factor_cluster_activity::create_from_params,
        );

        #[cfg(feature = "factor-depth-quality")]
        registry.register("depth-quality", factor_depth_quality::create_from_params);

        #[cfg(feature = "factor-enhanced")]
        registry.register("hierarchical-filters", factor_enhanced::create_from_params);

        #[cfg(feature = "factor-hawkes")]
        registry.register("hawkes", factor_hawkes::create_from_params);

        #[cfg(feature = "factor-amm-state")]
        registry.register("amm-state", factor_amm_state::create_from_params);

        #[cfg(feature = "factor-regime")]
        registry.register("regime-detection", factor_regime::create_from_params);

        #[cfg(feature = "factor-ai")]
        registry.register("ai-ensemble", |_params| {
            use factor_ai::AIEnsembleFactor;
            let runtime = tokio::runtime::Handle::current();
            Some(Box::new(AIEnsembleFactor::new(runtime)))
        });

        // NOTE: "consensus" factor requires a shared ContributionStore
        // and is instantiated via create_consensus_factor() instead.

        #[cfg(feature = "factor-polymarket")]
        {
            registry.register("polymarket-arb", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("arb")));
                factor_polymarket::create_from_params(&p)
            });
            registry.register("polymarket-probability", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("probability")));
                factor_polymarket::create_from_params(&p)
            });
            registry.register("polymarket-market-making", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("market-making")));
                factor_polymarket::create_from_params(&p)
            });
            registry.register("polymarket-copula-mispricing", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("copula-mispricing")));
                factor_polymarket::create_from_params(&p)
            });
        }

        #[cfg(feature = "factor-equity")]
        {
            registry.register("equity-momentum", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("momentum")));
                factor_equity::create_from_params(&p)
            });
            registry.register("equity-mean-reversion", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("mean-reversion")));
                factor_equity::create_from_params(&p)
            });
            registry.register("equity-pairs", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("pairs")));
                factor_equity::create_from_params(&p)
            });
            registry.register("equity-sector-rotation", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("sector-rotation")));
                factor_equity::create_from_params(&p)
            });
        }

        #[cfg(feature = "factor-options")]
        {
            registry.register("options-vol-surface", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("vol-surface")));
                factor_options::create_from_params(&p)
            });
            registry.register("options-skew", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("skew")));
                factor_options::create_from_params(&p)
            });
            registry.register("options-gamma-scalping", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("gamma-scalping")));
                factor_options::create_from_params(&p)
            });
            registry.register("options-calendar-spread", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("calendar-spread")));
                factor_options::create_from_params(&p)
            });
        }

        #[cfg(feature = "factor-forex")]
        {
            registry.register("forex-carry", |params| {
                let mut p = params.clone();
                p.as_object_mut().map(|m| m.insert("variant".to_string(), serde_json::json!("carry")));
                factor_forex::create_from_params(&p)
            });
        }

        #[cfg(feature = "factor-social")]
        registry.register("social-sentiment", factor_social::create_from_params);

        registry
    }

    /// Create an empty registry with no factors registered.
    pub fn empty() -> Self {
        Self {
            factories: HashMap::new(),
        }
    }

    /// Register a factor factory by name. Adding a new factor is a one-liner:
    /// `registry.register("my-factor", my_factor_crate::create_from_params);`
    pub fn register(&mut self, name: &str, factory: FactorFactory) {
        self.factories.insert(name.to_string(), factory);
    }

    /// Create a consensus factor with a shared contribution store.
    /// Separate from the factory pattern because it requires external shared state.
    #[cfg(feature = "factor-consensus")]
    pub fn create_consensus_factor(
        params: &serde_json::Value,
        store: std::sync::Arc<factor_consensus::ContributionStore>,
    ) -> Box<dyn AlphaFactor> {
        let config: factor_consensus::ConsensusConfig =
            serde_json::from_value(params.clone()).unwrap_or_default();
        Box::new(factor_consensus::ConsensusFactor::new(config, store))
    }

    pub fn available_factors(&self) -> Vec<&str> {
        self.factories.keys().map(|s| s.as_str()).collect()
    }

    pub fn create(&self, name: &str, params: &serde_json::Value) -> Option<Box<dyn AlphaFactor>> {
        self.factories.get(name).and_then(|factory| factory(params))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_has_factors() {
        let reg = FactorRegistry::new();
        let factors = reg.available_factors();
        assert!(
            !factors.is_empty(),
            "registry should have at least one factor"
        );
    }

    #[tokio::test]
    async fn test_registry_create_known_factor() {
        let reg = FactorRegistry::new();
        let factors = reg.available_factors();
        if let Some(first) = factors.first() {
            let params = serde_json::json!({});
            let factor = reg.create(first, &params);
            assert!(factor.is_some(), "should create factor: {}", first);
        }
    }

    #[test]
    fn test_registry_unknown_factor() {
        let reg = FactorRegistry::new();
        let params = serde_json::json!({});
        let factor = reg.create("nonexistent-factor", &params);
        assert!(factor.is_none());
    }

    #[test]
    fn test_registry_register_custom() {
        let mut reg = FactorRegistry::empty();
        assert!(reg.available_factors().is_empty());

        reg.register("custom-factor", |_params| None);
        assert_eq!(reg.available_factors().len(), 1);
        assert!(reg.available_factors().contains(&"custom-factor"));
    }
}
