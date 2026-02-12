use crate::ChainAdapter;
use std::collections::HashMap;

/// Registry for chain adapters.
///
/// Stores adapters by chain ID and provides lookup + default chain selection.
pub struct ChainRegistry {
    adapters: HashMap<String, Box<dyn ChainAdapter>>,
    default_chain: Option<String>,
}

impl ChainRegistry {
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
            default_chain: None,
        }
    }

    /// Register a chain adapter. Replaces any existing adapter for the same chain.
    pub fn register(&mut self, adapter: Box<dyn ChainAdapter>) {
        let id = adapter.chain_id().to_string();
        self.adapters.insert(id, adapter);
    }

    /// Get an adapter by chain ID.
    pub fn get(&self, chain_id: &str) -> Option<&dyn ChainAdapter> {
        self.adapters.get(chain_id).map(|a| a.as_ref())
    }

    /// Set the default chain.
    pub fn set_default(&mut self, chain_id: &str) {
        if self.adapters.contains_key(chain_id) {
            self.default_chain = Some(chain_id.to_string());
        }
    }

    /// Get the default chain ID.
    pub fn default_chain_id(&self) -> Option<&str> {
        self.default_chain.as_deref()
    }

    /// Get the default chain adapter.
    pub fn default_adapter(&self) -> Option<&dyn ChainAdapter> {
        let id = self.default_chain.as_deref()?;
        self.get(id)
    }

    /// List all registered chain IDs.
    pub fn chains(&self) -> Vec<&str> {
        self.adapters.keys().map(|s| s.as_str()).collect()
    }

    /// Number of registered chains.
    pub fn len(&self) -> usize {
        self.adapters.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.adapters.is_empty()
    }

    /// Check if a chain is registered.
    pub fn has_chain(&self, chain_id: &str) -> bool {
        self.adapters.contains_key(chain_id)
    }
}

impl Default for ChainRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::*;

    struct TestChain {
        id: String,
    }

    impl TestChain {
        fn new(id: &str) -> Self {
            Self { id: id.into() }
        }
    }

    impl ChainAdapter for TestChain {
        fn chain_id(&self) -> &str {
            &self.id
        }
        fn display_name(&self) -> &str {
            "Test"
        }
        fn is_healthy(&self) -> bool {
            true
        }
        fn native_token(&self) -> &str {
            "TEST"
        }
        fn native_decimals(&self) -> u8 {
            18
        }
        fn fee_config(&self) -> ChainFeeConfig {
            ChainFeeConfig {
                base_fee_units: "test".into(),
                avg_base_fee: 1.0,
                priority_fee_supported: false,
                mev_protection_available: false,
                tx_confirmation_time_secs: 1.0,
            }
        }
        fn supported_dexes(&self) -> Vec<DexInfo> {
            vec![]
        }
        fn normalize_address(&self, addr: &str) -> Result<String, ChainError> {
            Ok(addr.to_string())
        }
        fn validate_tx_hash(&self, _hash: &str) -> bool {
            true
        }
        fn explorer_tx_url(&self, tx: &str) -> String {
            format!("https://test/{}", tx)
        }
        fn explorer_address_url(&self, addr: &str) -> String {
            format!("https://test/{}", addr)
        }
    }

    #[test]
    fn register_and_lookup() {
        let mut reg = ChainRegistry::new();
        reg.register(Box::new(TestChain::new("solana")));
        reg.register(Box::new(TestChain::new("ethereum")));

        assert_eq!(reg.len(), 2);
        assert!(reg.has_chain("solana"));
        assert!(reg.has_chain("ethereum"));
        assert!(!reg.has_chain("base"));
    }

    #[test]
    fn default_chain_management() {
        let mut reg = ChainRegistry::new();
        assert!(reg.default_chain_id().is_none());

        reg.register(Box::new(TestChain::new("solana")));
        reg.set_default("solana");
        assert_eq!(reg.default_chain_id(), Some("solana"));

        // Setting default to unregistered chain is a no-op
        reg.set_default("unknown");
        assert_eq!(reg.default_chain_id(), Some("solana"));
    }

    #[test]
    fn replace_existing_adapter() {
        let mut reg = ChainRegistry::new();
        reg.register(Box::new(TestChain::new("solana")));
        reg.register(Box::new(TestChain::new("solana"))); // replace
        assert_eq!(reg.len(), 1);
    }
}
