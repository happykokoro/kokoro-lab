//! Stream contract tests — serialization roundtrip for every type crossing Redis boundaries.
//!
//! These are the canary tests: if anyone changes a shared type in a breaking way,
//! these tests will fail in CI before the change reaches extracted services.

use shared::types::*;

/// Helper: serialize to JSON and back, assert equality via re-serialization.
fn roundtrip<T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug>(val: &T) {
    let json = serde_json::to_string(val).expect("serialize");
    let back: T = serde_json::from_str(&json).expect("deserialize");
    let json2 = serde_json::to_string(&back).expect("re-serialize");
    assert_eq!(
        json,
        json2,
        "roundtrip mismatch for {}",
        std::any::type_name::<T>()
    );
}

/// Helper: deserialize from a raw JSON string, ensuring backward-compatible parsing.
fn parse_from<T: serde::de::DeserializeOwned + std::fmt::Debug>(json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|e| {
        panic!(
            "Failed to parse {} from JSON: {}\nInput: {}",
            std::any::type_name::<T>(),
            e,
            json
        )
    })
}

// ── stream:swaps ──────────────────────────────────────────────────

#[test]
fn detected_swap_roundtrip() {
    let swap = DetectedSwap {
        signature: "5xYz...abc".into(),
        wallet: "Wa11et...".into(),
        wallet_nickname: Some("whale-1".into()),
        timestamp: 1709740800,
        dex: DexType::Jupiter,
        action: SwapAction::Buy,
        token_in: TokenInfo {
            mint: "So11111111111111111111111111111111111111112".into(),
            symbol: Some("SOL".into()),
            decimals: 9,
        },
        token_out: TokenInfo {
            mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
            symbol: Some("USDC".into()),
            decimals: 6,
        },
        amount_in: 100.5,
        amount_out: 15_234.0,
    };
    roundtrip(&swap);
}

#[test]
fn detected_swap_without_optional_fields() {
    let json = r#"{
        "signature": "sig123",
        "wallet": "wallet123",
        "wallet_nickname": null,
        "timestamp": 1709740800,
        "dex": "Orca",
        "action": "Sell",
        "token_in": {"mint": "mint1", "symbol": null, "decimals": 9},
        "token_out": {"mint": "mint2", "symbol": null, "decimals": 6},
        "amount_in": 50.0,
        "amount_out": 7500.0
    }"#;
    let swap: DetectedSwap = parse_from(json);
    assert!(swap.wallet_nickname.is_none());
    assert_eq!(swap.dex, DexType::Orca);
    roundtrip(&swap);
}

// ── stream:price-updates ──────────────────────────────────────────

#[test]
fn price_update_roundtrip() {
    let update = PriceUpdate {
        token_mint: "So1111...".into(),
        price: 142.35,
        timestamp: 1709740800,
        source: "jupiter".into(),
        depth_score: Some(0.85),
        bid_ask_ratio: Some(1.12),
        slippage_1sol_bps: Some(15),
    };
    roundtrip(&update);
}

#[test]
fn price_update_without_optional_fields() {
    // Simulates a message from an older pricing-service that doesn't send optional fields
    let json = r#"{
        "token_mint": "mint123",
        "price": 100.0,
        "timestamp": 1709740800,
        "source": "raydium"
    }"#;
    let update: PriceUpdate = parse_from(json);
    assert!(update.depth_score.is_none());
    assert!(update.bid_ask_ratio.is_none());
    assert!(update.slippage_1sol_bps.is_none());
    roundtrip(&update);
}

// ── stream:ofi-updates ────────────────────────────────────────────

#[test]
fn ofi_summary_roundtrip() {
    let ofi = OFISummary {
        token_mint: "mint123".into(),
        timestamp: 1709740800,
        ofi_1m: 1500.0,
        ofi_5m: 7200.0,
        ofi_15m: 18000.0,
        normalized_ofi: 0.65,
        ofi_trend: OFITrend::Accelerating,
        pressure: OrderPressure::StrongBuy,
    };
    roundtrip(&ofi);
}

#[test]
fn ofi_summary_all_variants() {
    for trend in [
        OFITrend::Accelerating,
        OFITrend::Steady,
        OFITrend::Decelerating,
    ] {
        for pressure in [
            OrderPressure::StrongBuy,
            OrderPressure::MildBuy,
            OrderPressure::Neutral,
            OrderPressure::MildSell,
            OrderPressure::StrongSell,
        ] {
            let ofi = OFISummary {
                token_mint: "test".into(),
                timestamp: 0,
                ofi_1m: 0.0,
                ofi_5m: 0.0,
                ofi_15m: 0.0,
                normalized_ofi: 0.0,
                ofi_trend: trend,
                pressure,
            };
            roundtrip(&ofi);
        }
    }
}

// ── stream:cluster-events ─────────────────────────────────────────

#[test]
fn cluster_signal_roundtrip() {
    let signal = ClusterSignal {
        cluster_id: "cluster-abc-123".into(),
        action: SwapAction::Buy,
        token_mint: "mint123".into(),
        total_volume_sol: 250.5,
        participating_wallets: 7,
        coordination_score: 0.89,
        timestamp: 1709740800,
    };
    roundtrip(&signal);
}

// ── stream:pool-state ─────────────────────────────────────────────

#[test]
fn pool_state_roundtrip() {
    let state = PoolState {
        pool_address: "pool123".into(),
        dex: "raydium".into(),
        token_a: "SOL".into(),
        token_b: "USDC".into(),
        current_tick: -23400,
        sqrt_price: 11.832,
        tick_data: vec![(-23400, 1500.0), (-23200, 800.0)],
        fee_rate: 0.003,
        timestamp: 1709740800,
    };
    roundtrip(&state);
}

#[test]
fn pool_state_without_tick_data() {
    // tick_data defaults to empty vec when absent
    let json = r#"{
        "pool_address": "pool123",
        "dex": "orca",
        "token_a": "SOL",
        "token_b": "USDC",
        "current_tick": 0,
        "sqrt_price": 10.0,
        "fee_rate": 0.003,
        "timestamp": 1709740800
    }"#;
    let state: PoolState = parse_from(json);
    assert!(state.tick_data.is_empty());
}

// ── Candle (price data) ───────────────────────────────────────────

#[test]
fn candle_roundtrip() {
    let candle = Candle {
        time: 1709740800.0,
        open: 142.0,
        high: 145.5,
        low: 141.2,
        close: 144.8,
        volume: 50_000.0,
    };
    roundtrip(&candle);
}

// ── Cross-type consistency ────────────────────────────────────────

#[test]
fn dex_type_all_variants_serialize() {
    let variants = vec![
        DexType::Jupiter,
        DexType::Raydium,
        DexType::Orca,
        DexType::PumpFun,
        DexType::Unknown,
    ];
    for v in &variants {
        let json = serde_json::to_string(v).unwrap();
        let back: DexType = serde_json::from_str(&json).unwrap();
        assert_eq!(v, &back);
    }
}

#[test]
fn swap_action_all_variants_serialize() {
    for action in [SwapAction::Buy, SwapAction::Sell] {
        let json = serde_json::to_string(&action).unwrap();
        let back: SwapAction = serde_json::from_str(&json).unwrap();
        assert_eq!(action, back);
    }
}
