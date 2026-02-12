use serde::{Deserialize, Serialize};
use std::fmt;

/// Identifies a blockchain network.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChainId(pub String);

impl ChainId {
    pub fn solana() -> Self {
        Self("solana".into())
    }
    pub fn ethereum() -> Self {
        Self("ethereum".into())
    }
    pub fn base() -> Self {
        Self("base".into())
    }
    pub fn arbitrum() -> Self {
        Self("arbitrum".into())
    }
    pub fn polygon() -> Self {
        Self("polygon".into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChainId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<&str> for ChainId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for ChainId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

/// Fee configuration for a specific chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainFeeConfig {
    /// Unit name for base fees (e.g., "lamports", "gwei").
    pub base_fee_units: String,
    /// Average base fee in the chain's native units.
    pub avg_base_fee: f64,
    /// Whether the chain supports priority fee tips.
    pub priority_fee_supported: bool,
    /// Whether MEV protection is available (e.g., Jito for Solana, Flashbots for Ethereum).
    pub mev_protection_available: bool,
    /// Average transaction confirmation time in seconds.
    pub tx_confirmation_time_secs: f64,
}

/// DEX protocol family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DexProtocol {
    /// Raydium (Solana AMM)
    Raydium,
    /// Orca (Solana concentrated liquidity)
    Orca,
    /// Jupiter (Solana aggregator)
    Jupiter,
    /// Uniswap V2 (constant product AMM)
    UniswapV2,
    /// Uniswap V3 (concentrated liquidity)
    UniswapV3,
    /// SushiSwap
    SushiSwap,
    /// Curve (stable swap)
    Curve,
    /// PancakeSwap
    PancakeSwap,
    /// Generic / other
    Other,
}

/// Information about a DEX on a specific chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DexInfo {
    /// DEX name (e.g., "Raydium", "Uniswap V3")
    pub name: String,
    /// Protocol family
    pub protocol: DexProtocol,
    /// Router/program address
    pub router_address: String,
    /// Available fee tiers in basis points
    pub fee_tiers_bps: Vec<u32>,
}

/// A pool on a specific chain and DEX.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolInfo {
    pub chain: ChainId,
    pub dex: String,
    pub pool_address: String,
    pub token_a: TokenInfo,
    pub token_b: TokenInfo,
    pub fee_bps: u32,
    pub tvl_usd: f64,
    pub volume_24h_usd: f64,
}

/// Token information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenInfo {
    pub chain: ChainId,
    pub address: String,
    pub symbol: String,
    pub decimals: u8,
    pub name: String,
}

/// Price quote from a specific chain+DEX.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainPriceQuote {
    pub chain: ChainId,
    pub dex: String,
    pub token_in: String,
    pub token_out: String,
    pub price: f64,
    pub liquidity_usd: f64,
    pub fee_bps: u32,
    pub timestamp: i64,
}

/// Swap parameters for cross-chain or same-chain swaps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapParams {
    pub chain: ChainId,
    pub token_in: String,
    pub token_out: String,
    pub amount_in: f64,
    pub min_amount_out: f64,
    pub slippage_bps: u32,
    pub dex_preference: Option<String>,
}

/// Result of an on-chain transaction execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxResult {
    pub chain: ChainId,
    pub tx_hash: String,
    pub success: bool,
    pub amount_out: f64,
    pub fee_paid: f64,
    pub fee_units: String,
    pub block_number: u64,
    pub timestamp: i64,
}

/// Errors that can occur in chain operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChainError {
    /// RPC connection failed
    ConnectionFailed(String),
    /// Invalid address format
    InvalidAddress(String),
    /// Transaction failed
    TransactionFailed(String),
    /// Insufficient balance
    InsufficientBalance { required: f64, available: f64 },
    /// Chain not supported
    UnsupportedChain(String),
    /// Rate limited by RPC
    RateLimited,
    /// Generic error
    Other(String),
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectionFailed(msg) => write!(f, "Connection failed: {}", msg),
            Self::InvalidAddress(addr) => write!(f, "Invalid address: {}", addr),
            Self::TransactionFailed(msg) => write!(f, "Transaction failed: {}", msg),
            Self::InsufficientBalance {
                required,
                available,
            } => write!(
                f,
                "Insufficient balance: need {}, have {}",
                required, available
            ),
            Self::UnsupportedChain(chain) => write!(f, "Unsupported chain: {}", chain),
            Self::RateLimited => write!(f, "Rate limited by RPC"),
            Self::Other(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for ChainError {}

/// Cross-chain bridge information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeInfo {
    pub name: String,
    pub supported_chains: Vec<ChainId>,
    pub avg_transfer_time_secs: u64,
    pub fee_pct: f64,
}

/// A cross-chain opportunity (e.g., price discrepancy across chains).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossChainOpportunity {
    pub token_symbol: String,
    pub buy_chain: ChainId,
    pub buy_dex: String,
    pub buy_price: f64,
    pub sell_chain: ChainId,
    pub sell_dex: String,
    pub sell_price: f64,
    pub spread_bps: f64,
    pub estimated_profit_usd: f64,
    pub bridge: Option<String>,
    pub bridge_time_secs: u64,
    pub detected_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_id_constructors() {
        assert_eq!(ChainId::solana().as_str(), "solana");
        assert_eq!(ChainId::ethereum().as_str(), "ethereum");
        assert_eq!(ChainId::base().as_str(), "base");
        assert_eq!(ChainId::arbitrum().as_str(), "arbitrum");
        assert_eq!(ChainId::polygon().as_str(), "polygon");
    }

    #[test]
    fn chain_id_from_str() {
        let id: ChainId = "custom-chain".into();
        assert_eq!(id.as_str(), "custom-chain");
    }

    #[test]
    fn chain_id_display() {
        assert_eq!(format!("{}", ChainId::solana()), "solana");
    }

    #[test]
    fn chain_id_equality() {
        assert_eq!(ChainId::solana(), ChainId::solana());
        assert_ne!(ChainId::solana(), ChainId::ethereum());
    }

    #[test]
    fn chain_error_display() {
        let err = ChainError::InvalidAddress("bad".into());
        assert!(format!("{}", err).contains("bad"));

        let err = ChainError::InsufficientBalance {
            required: 10.0,
            available: 5.0,
        };
        let msg = format!("{}", err);
        assert!(msg.contains("10") && msg.contains("5"));
    }

    #[test]
    fn cross_chain_opportunity_serializes() {
        let opp = CrossChainOpportunity {
            token_symbol: "SOL".into(),
            buy_chain: ChainId::solana(),
            buy_dex: "Jupiter".into(),
            buy_price: 150.0,
            sell_chain: ChainId::ethereum(),
            sell_dex: "Uniswap V3".into(),
            sell_price: 151.5,
            spread_bps: 99.3,
            estimated_profit_usd: 150.0,
            bridge: Some("Wormhole".into()),
            bridge_time_secs: 120,
            detected_at: 1000,
        };
        let json = serde_json::to_string(&opp).unwrap();
        assert!(json.contains("solana"));
        assert!(json.contains("ethereum"));
    }

    #[test]
    fn swap_params_round_trip() {
        let params = SwapParams {
            chain: ChainId::solana(),
            token_in: "SOL".into(),
            token_out: "USDC".into(),
            amount_in: 10.0,
            min_amount_out: 1490.0,
            slippage_bps: 50,
            dex_preference: Some("Jupiter".into()),
        };
        let json = serde_json::to_string(&params).unwrap();
        let decoded: SwapParams = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.chain, ChainId::solana());
        assert_eq!(decoded.amount_in, 10.0);
    }

    #[test]
    fn pool_info_structure() {
        let pool = PoolInfo {
            chain: ChainId::ethereum(),
            dex: "Uniswap V3".into(),
            pool_address: "0xpool".into(),
            token_a: TokenInfo {
                chain: ChainId::ethereum(),
                address: "0xweth".into(),
                symbol: "WETH".into(),
                decimals: 18,
                name: "Wrapped Ether".into(),
            },
            token_b: TokenInfo {
                chain: ChainId::ethereum(),
                address: "0xusdc".into(),
                symbol: "USDC".into(),
                decimals: 6,
                name: "USD Coin".into(),
            },
            fee_bps: 30,
            tvl_usd: 50_000_000.0,
            volume_24h_usd: 10_000_000.0,
        };
        assert_eq!(pool.token_a.symbol, "WETH");
        assert_eq!(pool.token_b.decimals, 6);
    }
}
