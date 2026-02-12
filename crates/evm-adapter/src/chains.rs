use crate::address;
use chain_adapter::{ChainAdapter, ChainError, ChainFeeConfig, DexInfo, DexProtocol};

/// Configuration for an EVM-compatible chain.
#[derive(Debug, Clone)]
pub struct EvmChainConfig {
    pub chain_id: String,
    pub display_name: String,
    pub native_token: String,
    pub native_decimals: u8,
    pub evm_chain_id: u64,
    pub block_time_secs: f64,
    pub explorer_base_url: String,
    pub mev_protection: bool,
    pub dexes: Vec<DexInfo>,
    pub fee_config: ChainFeeConfig,
}

/// Generic EVM chain adapter built from config.
pub struct EvmChain {
    config: EvmChainConfig,
}

impl EvmChain {
    pub fn new(config: EvmChainConfig) -> Self {
        Self { config }
    }

    pub fn evm_chain_id(&self) -> u64 {
        self.config.evm_chain_id
    }
}

impl ChainAdapter for EvmChain {
    fn chain_id(&self) -> &str {
        &self.config.chain_id
    }

    fn display_name(&self) -> &str {
        &self.config.display_name
    }

    fn is_healthy(&self) -> bool {
        true // CIL layer — actual health check at service layer
    }

    fn native_token(&self) -> &str {
        &self.config.native_token
    }

    fn native_decimals(&self) -> u8 {
        self.config.native_decimals
    }

    fn fee_config(&self) -> ChainFeeConfig {
        self.config.fee_config.clone()
    }

    fn supported_dexes(&self) -> Vec<DexInfo> {
        self.config.dexes.clone()
    }

    fn normalize_address(&self, addr: &str) -> Result<String, ChainError> {
        address::normalize_evm_address(addr)
            .ok_or_else(|| ChainError::InvalidAddress(addr.to_string()))
    }

    fn validate_tx_hash(&self, hash: &str) -> bool {
        address::is_valid_tx_hash(hash)
    }

    fn explorer_tx_url(&self, tx_hash: &str) -> String {
        format!("{}/tx/{}", self.config.explorer_base_url, tx_hash)
    }

    fn explorer_address_url(&self, address: &str) -> String {
        format!("{}/address/{}", self.config.explorer_base_url, address)
    }
}

// ─── Pre-built chain adapters ───────────────────────────────

/// Create an Ethereum mainnet adapter.
pub struct EthereumAdapter;

#[allow(clippy::new_ret_no_self)]
impl EthereumAdapter {
    pub fn new() -> EvmChain {
        EvmChain::new(EvmChainConfig {
            chain_id: "ethereum".into(),
            display_name: "Ethereum".into(),
            native_token: "ETH".into(),
            native_decimals: 18,
            evm_chain_id: 1,
            block_time_secs: 12.0,
            explorer_base_url: "https://etherscan.io".into(),
            mev_protection: true,
            dexes: vec![
                DexInfo {
                    name: "Uniswap V3".into(),
                    protocol: DexProtocol::UniswapV3,
                    router_address: "0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45".into(),
                    fee_tiers_bps: vec![1, 5, 30, 100],
                },
                DexInfo {
                    name: "SushiSwap".into(),
                    protocol: DexProtocol::SushiSwap,
                    router_address: "0xd9e1cE17f2641f24aE83637ab66a2cca9C378B9F".into(),
                    fee_tiers_bps: vec![30],
                },
                DexInfo {
                    name: "Curve".into(),
                    protocol: DexProtocol::Curve,
                    router_address: "0x99a58482BD75cbab83b27EC03CA68fF489b5788f".into(),
                    fee_tiers_bps: vec![1, 4],
                },
            ],
            fee_config: ChainFeeConfig {
                base_fee_units: "gwei".into(),
                avg_base_fee: 30.0,
                priority_fee_supported: true,
                mev_protection_available: true,
                tx_confirmation_time_secs: 12.0,
            },
        })
    }
}

/// Create a Base (Coinbase L2) adapter.
pub struct BaseAdapter;

#[allow(clippy::new_ret_no_self)]
impl BaseAdapter {
    pub fn new() -> EvmChain {
        EvmChain::new(EvmChainConfig {
            chain_id: "base".into(),
            display_name: "Base".into(),
            native_token: "ETH".into(),
            native_decimals: 18,
            evm_chain_id: 8453,
            block_time_secs: 2.0,
            explorer_base_url: "https://basescan.org".into(),
            mev_protection: false,
            dexes: vec![
                DexInfo {
                    name: "Uniswap V3 (Base)".into(),
                    protocol: DexProtocol::UniswapV3,
                    router_address: "0x2626664c2603336E57B271c5C0b26F421741e481".into(),
                    fee_tiers_bps: vec![1, 5, 30, 100],
                },
                DexInfo {
                    name: "Aerodrome".into(),
                    protocol: DexProtocol::Other,
                    router_address: "0xcF77a3Ba9A5CA399B7c97c74d54e5b1Beb874E43".into(),
                    fee_tiers_bps: vec![1, 5, 30],
                },
            ],
            fee_config: ChainFeeConfig {
                base_fee_units: "gwei".into(),
                avg_base_fee: 0.01,
                priority_fee_supported: true,
                mev_protection_available: false,
                tx_confirmation_time_secs: 2.0,
            },
        })
    }
}

/// Create an Arbitrum One adapter.
pub struct ArbitrumAdapter;

#[allow(clippy::new_ret_no_self)]
impl ArbitrumAdapter {
    pub fn new() -> EvmChain {
        EvmChain::new(EvmChainConfig {
            chain_id: "arbitrum".into(),
            display_name: "Arbitrum One".into(),
            native_token: "ETH".into(),
            native_decimals: 18,
            evm_chain_id: 42161,
            block_time_secs: 0.25,
            explorer_base_url: "https://arbiscan.io".into(),
            mev_protection: false,
            dexes: vec![
                DexInfo {
                    name: "Uniswap V3 (Arbitrum)".into(),
                    protocol: DexProtocol::UniswapV3,
                    router_address: "0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45".into(),
                    fee_tiers_bps: vec![1, 5, 30, 100],
                },
                DexInfo {
                    name: "SushiSwap (Arbitrum)".into(),
                    protocol: DexProtocol::SushiSwap,
                    router_address: "0x1b02dA8Cb0d097eB8D57A175b88c7D8b47997506".into(),
                    fee_tiers_bps: vec![30],
                },
            ],
            fee_config: ChainFeeConfig {
                base_fee_units: "gwei".into(),
                avg_base_fee: 0.1,
                priority_fee_supported: true,
                mev_protection_available: false,
                tx_confirmation_time_secs: 0.25,
            },
        })
    }
}

/// Create a Polygon PoS adapter.
pub struct PolygonAdapter;

#[allow(clippy::new_ret_no_self)]
impl PolygonAdapter {
    pub fn new() -> EvmChain {
        EvmChain::new(EvmChainConfig {
            chain_id: "polygon".into(),
            display_name: "Polygon".into(),
            native_token: "MATIC".into(),
            native_decimals: 18,
            evm_chain_id: 137,
            block_time_secs: 2.0,
            explorer_base_url: "https://polygonscan.com".into(),
            mev_protection: false,
            dexes: vec![
                DexInfo {
                    name: "Uniswap V3 (Polygon)".into(),
                    protocol: DexProtocol::UniswapV3,
                    router_address: "0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45".into(),
                    fee_tiers_bps: vec![1, 5, 30, 100],
                },
                DexInfo {
                    name: "QuickSwap".into(),
                    protocol: DexProtocol::UniswapV2,
                    router_address: "0xa5E0829CaCEd8fFDD4De3c43696c57F7D7A678ff".into(),
                    fee_tiers_bps: vec![30],
                },
            ],
            fee_config: ChainFeeConfig {
                base_fee_units: "gwei".into(),
                avg_base_fee: 30.0,
                priority_fee_supported: true,
                mev_protection_available: false,
                tx_confirmation_time_secs: 2.0,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ethereum_adapter() {
        let eth = EthereumAdapter::new();
        assert_eq!(eth.chain_id(), "ethereum");
        assert_eq!(eth.native_token(), "ETH");
        assert_eq!(eth.native_decimals(), 18);
        assert_eq!(eth.evm_chain_id(), 1);
        assert!(eth.is_healthy());
        assert!(eth.fee_config().mev_protection_available);
        assert_eq!(eth.supported_dexes().len(), 3);
    }

    #[test]
    fn base_adapter() {
        let base = BaseAdapter::new();
        assert_eq!(base.chain_id(), "base");
        assert_eq!(base.evm_chain_id(), 8453);
        assert!(base.fee_config().avg_base_fee < 1.0); // very cheap
        assert_eq!(base.supported_dexes().len(), 2);
    }

    #[test]
    fn arbitrum_adapter() {
        let arb = ArbitrumAdapter::new();
        assert_eq!(arb.chain_id(), "arbitrum");
        assert_eq!(arb.evm_chain_id(), 42161);
        assert!(arb.fee_config().tx_confirmation_time_secs < 1.0); // fast
    }

    #[test]
    fn polygon_adapter() {
        let poly = PolygonAdapter::new();
        assert_eq!(poly.chain_id(), "polygon");
        assert_eq!(poly.native_token(), "MATIC");
        assert_eq!(poly.evm_chain_id(), 137);
    }

    #[test]
    fn evm_normalize_address() {
        let eth = EthereumAdapter::new();
        let result = eth.normalize_address("0xABCDEF1234567890abcdef1234567890ABCDEF12");
        assert!(result.is_ok());
        assert_eq!(
            result.unwrap(),
            "0xabcdef1234567890abcdef1234567890abcdef12"
        );
    }

    #[test]
    fn evm_invalid_address() {
        let eth = EthereumAdapter::new();
        let result = eth.normalize_address("bad_address");
        assert!(result.is_err());
    }

    #[test]
    fn evm_validate_tx_hash() {
        let eth = EthereumAdapter::new();
        assert!(eth.validate_tx_hash(
            "0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"
        ));
        assert!(!eth.validate_tx_hash("bad"));
    }

    #[test]
    fn explorer_urls() {
        let eth = EthereumAdapter::new();
        assert_eq!(
            eth.explorer_tx_url("0xabc"),
            "https://etherscan.io/tx/0xabc"
        );
        assert_eq!(
            eth.explorer_address_url("0x123"),
            "https://etherscan.io/address/0x123"
        );

        let base = BaseAdapter::new();
        assert!(base.explorer_tx_url("0xfoo").contains("basescan.org"));
    }

    #[test]
    fn registry_with_evm_chains() {
        let mut reg = chain_adapter::ChainRegistry::new();
        reg.register(Box::new(EthereumAdapter::new()));
        reg.register(Box::new(BaseAdapter::new()));
        reg.register(Box::new(ArbitrumAdapter::new()));
        reg.register(Box::new(PolygonAdapter::new()));

        assert_eq!(reg.len(), 4);
        assert!(reg.has_chain("ethereum"));
        assert!(reg.has_chain("base"));
        assert!(reg.has_chain("arbitrum"));
        assert!(reg.has_chain("polygon"));

        let eth = reg.get("ethereum").unwrap();
        assert_eq!(eth.native_token(), "ETH");
    }

    #[test]
    fn config_cloneable() {
        let config = EvmChainConfig {
            chain_id: "test".into(),
            display_name: "Test".into(),
            native_token: "TST".into(),
            native_decimals: 18,
            evm_chain_id: 999,
            block_time_secs: 1.0,
            explorer_base_url: "https://test".into(),
            mev_protection: false,
            dexes: vec![],
            fee_config: ChainFeeConfig {
                base_fee_units: "gwei".into(),
                avg_base_fee: 1.0,
                priority_fee_supported: false,
                mev_protection_available: false,
                tx_confirmation_time_secs: 1.0,
            },
        };
        let cloned = config.clone();
        assert_eq!(cloned.chain_id, "test");
    }
}
