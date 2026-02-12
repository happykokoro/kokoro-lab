use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingSignal {
    pub signal_id: String,
    pub timestamp: i64,
    pub action: SignalAction,
    pub token_mint: String,
    pub token_symbol: Option<String>,
    pub amount_sol: f64,
    pub confidence: f64,
    pub urgency: f64,
    pub source_wallet: String,
    pub price_at_signal: f64,
    pub metadata: SignalMetadata,
    #[serde(default)]
    pub chain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SignalAction {
    Buy,
    Sell,
    Hold,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalMetadata {
    pub dex_used: String,
    pub liquidity_usd: f64,
    pub holder_count: Option<u32>,
    pub safety_score: f64,
    pub trend_direction: TrendDirection,
    pub volatility: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TrendDirection {
    StrongUp,
    WeakUp,
    Neutral,
    WeakDown,
    StrongDown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_signal_serialization_roundtrip() {
        let signal = TradingSignal {
            signal_id: "test-123".into(),
            timestamp: 1700000000,
            action: SignalAction::Buy,
            token_mint: "TestMint".into(),
            token_symbol: Some("TEST".into()),
            amount_sol: 1.5,
            confidence: 0.85,
            urgency: 0.6,
            source_wallet: "wallet1".into(),
            price_at_signal: 0.001,
            metadata: SignalMetadata {
                dex_used: "Jupiter".into(),
                liquidity_usd: 50000.0,
                holder_count: Some(500),
                safety_score: 0.9,
                trend_direction: TrendDirection::WeakUp,
                volatility: 0.001,
            },
            chain: None,
        };
        let json = serde_json::to_string(&signal).unwrap();
        let back: TradingSignal = serde_json::from_str(&json).unwrap();
        assert_eq!(back.signal_id, "test-123");
        assert_eq!(back.action, SignalAction::Buy);
    }
}
