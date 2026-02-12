use prost::Message;

use kokoro_proto::artifact::StrategyArtifact;
use kokoro_proto::common::{
    market_event::Payload, AlphaSignal, ComposedSignal, Direction, HorizonPrediction, MarketEvent,
    PriceUpdate,
};

#[test]
fn market_event_price_update_roundtrip() {
    let event = MarketEvent {
        source: "binance".into(),
        asset: "SOL/USDT".into(),
        timestamp_ms: 1708800000000,
        asset_class: "crypto_cex".into(),
        payload: Some(Payload::Price(PriceUpdate {
            price: 105.42,
            volume_24h: 1_200_000.0,
            dex: "binance".into(),
            bid: 105.40,
            ask: 105.44,
            liquidity: 500_000.0,
            depth_score: 0.0,
            bid_ask_ratio: 0.0,
            slippage_1sol_bps: 0,
        })),
    };

    let bytes = event.encode_to_vec();
    let decoded = MarketEvent::decode(bytes.as_slice()).unwrap();

    assert_eq!(decoded.source, "binance");
    assert_eq!(decoded.asset, "SOL/USDT");
    assert_eq!(decoded.timestamp_ms, 1708800000000);
    assert_eq!(decoded.asset_class, "crypto_cex");

    match decoded.payload.unwrap() {
        Payload::Price(p) => {
            assert!((p.price - 105.42).abs() < 1e-10);
            assert!((p.volume_24h - 1_200_000.0).abs() < 1e-10);
            assert_eq!(p.dex, "binance");
        }
        _ => panic!("expected PriceUpdate payload"),
    }
}

#[test]
fn strategy_artifact_roundtrip() {
    let artifact = StrategyArtifact {
        version: "1.0.0".into(),
        name: "sol-momentum".into(),
        description: "SOL momentum strategy".into(),
        created_at_ms: 1708800000000,
        checksum: vec![0xde, 0xad, 0xbe, 0xef],
        pipeline: None,
        risk: None,
        composition: None,
        execution: None,
        metadata: [("author".into(), "test".into())].into_iter().collect(),
    };

    let bytes = artifact.encode_to_vec();
    let decoded = StrategyArtifact::decode(bytes.as_slice()).unwrap();

    assert_eq!(decoded.version, "1.0.0");
    assert_eq!(decoded.name, "sol-momentum");
    assert_eq!(decoded.checksum, vec![0xde, 0xad, 0xbe, 0xef]);
    assert_eq!(decoded.metadata.get("author").unwrap(), "test");
}

#[test]
fn alpha_signal_roundtrip() {
    let signal = AlphaSignal {
        factor_name: "enhanced-filters".into(),
        token_mint: "SOL".into(),
        direction: Direction::Buy.into(),
        confidence: 0.85,
        metadata_json: r#"{"source":"hf"}"#.into(),
        timestamp_ms: 1708800000000,
        ttl_seconds: 120,
        predicted_price: Some(110.0),
        prediction_horizon_secs: Some(300),
        prediction_lower_bound: Some(105.0),
        prediction_upper_bound: Some(115.0),
        predictions: vec![
            HorizonPrediction {
                horizon_secs: 300,
                predicted_price: 110.0,
                lower_bound: 105.0,
                upper_bound: 115.0,
            },
            HorizonPrediction {
                horizon_secs: 3600,
                predicted_price: 120.0,
                lower_bound: 110.0,
                upper_bound: 130.0,
            },
        ],
    };

    let bytes = signal.encode_to_vec();
    let decoded = AlphaSignal::decode(bytes.as_slice()).unwrap();

    assert_eq!(decoded.factor_name, "enhanced-filters");
    assert_eq!(decoded.token_mint, "SOL");
    assert_eq!(decoded.direction(), Direction::Buy);
    assert!((decoded.confidence - 0.85).abs() < 1e-10);
    assert_eq!(decoded.ttl_seconds, 120);
    assert_eq!(decoded.predicted_price, Some(110.0));
    assert_eq!(decoded.predictions.len(), 2);
    assert_eq!(decoded.predictions[0].horizon_secs, 300);
    assert_eq!(decoded.predictions[1].horizon_secs, 3600);
}

#[test]
fn composed_signal_roundtrip() {
    let signal = ComposedSignal {
        token_mint: "SOL".into(),
        direction: Direction::Buy.into(),
        confidence: 0.72,
        contributing_factors: vec!["swap-momentum".into(), "order-flow".into()],
        vetoed_by: None,
        timestamp_ms: 1708800000000,
        predictions: vec![HorizonPrediction {
            horizon_secs: 300,
            predicted_price: 108.5,
            lower_bound: 105.0,
            upper_bound: 112.0,
        }],
    };

    let bytes = signal.encode_to_vec();
    let decoded = ComposedSignal::decode(bytes.as_slice()).unwrap();

    assert_eq!(decoded.token_mint, "SOL");
    assert_eq!(decoded.direction(), Direction::Buy);
    assert_eq!(decoded.contributing_factors.len(), 2);
    assert!(decoded.vetoed_by.is_none());
    assert_eq!(decoded.predictions.len(), 1);
}

#[test]
fn direction_enum_values() {
    assert_eq!(Direction::Unspecified as i32, 0);
    assert_eq!(Direction::Buy as i32, 1);
    assert_eq!(Direction::Sell as i32, 2);
    assert_eq!(Direction::Hold as i32, 3);
}
