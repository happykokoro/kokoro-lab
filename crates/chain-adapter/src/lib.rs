//! Chain-agnostic adapter layer for multi-chain support.
//!
//! Provides the `ChainAdapter` trait that each blockchain implementation
//! must fulfill, plus a `ChainRegistry` for looking up adapters by chain ID.

pub mod cross_chain;
pub mod registry;
pub mod types;

pub use registry::ChainRegistry;
pub use types::*;

/// Core trait for blockchain adapters.
///
/// Each chain (Solana, Ethereum, Base, Arbitrum, etc.) implements this trait
/// to provide a unified interface for the factor pipeline and execution engine.
pub trait ChainAdapter: Send + Sync {
    /// Unique chain identifier (e.g., "solana", "ethereum", "base", "arbitrum").
    fn chain_id(&self) -> &str;

    /// Human-readable chain name.
    fn display_name(&self) -> &str;

    /// Whether this adapter is currently connected and healthy.
    fn is_healthy(&self) -> bool;

    /// Native token symbol (e.g., "SOL", "ETH").
    fn native_token(&self) -> &str;

    /// Number of decimals for the native token.
    fn native_decimals(&self) -> u8;

    /// Chain-specific fee configuration.
    fn fee_config(&self) -> ChainFeeConfig;

    /// Supported DEX protocols on this chain.
    fn supported_dexes(&self) -> Vec<DexInfo>;

    /// Normalize a token address for this chain (e.g., checksum for EVM, base58 for Solana).
    fn normalize_address(&self, addr: &str) -> Result<String, ChainError>;

    /// Validate a transaction signature/hash format.
    fn validate_tx_hash(&self, hash: &str) -> bool;

    /// Compute an explorer URL for a transaction.
    fn explorer_tx_url(&self, tx_hash: &str) -> String;

    /// Compute an explorer URL for an address.
    fn explorer_address_url(&self, address: &str) -> String;
}

