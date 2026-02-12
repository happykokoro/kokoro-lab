//! EVM chain adapter implementations.
//!
//! Provides `ChainAdapter` implementations for Ethereum, Base, Arbitrum, and Polygon.
//! Pure CIL — configuration and chain metadata only. Actual RPC calls happen at the
//! service layer (services/evm-monitor).

pub mod address;
pub mod chains;

pub use chains::EvmChainConfig;
pub use chains::{ArbitrumAdapter, BaseAdapter, EthereumAdapter, PolygonAdapter};
