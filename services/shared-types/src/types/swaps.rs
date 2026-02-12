use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedSwap {
    pub signature: String,
    pub wallet: String,
    pub wallet_nickname: Option<String>,
    pub timestamp: i64,
    pub dex: DexType,
    pub action: SwapAction,
    pub token_in: TokenInfo,
    pub token_out: TokenInfo,
    pub amount_in: f64,
    pub amount_out: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SwapAction {
    Buy,  // SOL/USDC → Token
    Sell, // Token → SOL/USDC
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenInfo {
    pub mint: String,
    pub symbol: Option<String>,
    pub decimals: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum DexType {
    Jupiter,
    Raydium,
    Orca,
    PumpFun,
    Unknown,
}

impl DexType {
    pub fn from_program_id(id: &str) -> Self {
        match id {
            "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4" => DexType::Jupiter,
            "675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8" => DexType::Raydium,
            "whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc" => DexType::Orca,
            "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P" => DexType::PumpFun,
            _ => DexType::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::tokens::SOL_MINT;

    #[test]
    fn test_dex_type_from_program_id() {
        assert_eq!(
            DexType::from_program_id("JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4"),
            DexType::Jupiter
        );
        assert_eq!(DexType::from_program_id("unknown"), DexType::Unknown);
    }

    #[test]
    fn test_swap_serialization_roundtrip() {
        let swap = DetectedSwap {
            signature: "sig123".into(),
            wallet: "wallet1".into(),
            wallet_nickname: Some("Whale".into()),
            timestamp: 1700000000,
            dex: DexType::Jupiter,
            action: SwapAction::Buy,
            token_in: TokenInfo {
                mint: SOL_MINT.into(),
                symbol: Some("SOL".into()),
                decimals: 9,
            },
            token_out: TokenInfo {
                mint: "TestMint".into(),
                symbol: Some("TEST".into()),
                decimals: 6,
            },
            amount_in: 1.0,
            amount_out: 1000.0,
        };
        let json = serde_json::to_string(&swap).unwrap();
        let back: DetectedSwap = serde_json::from_str(&json).unwrap();
        assert_eq!(back.signature, "sig123");
        assert_eq!(back.dex, DexType::Jupiter);
    }
}
