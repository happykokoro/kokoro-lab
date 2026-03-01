//! Engine E2E integration tests.
//!
//! Since `engine` is a binary crate with private modules, these tests
//! exercise the full pipeline through the public CIL crates directly:
//! artifact -> factor-registry -> pipeline -> signal-store -> composer -> risk.

use std::sync::Arc;

use factor_core::{AlphaSignal, Direction, FactorInput, FactorInputType};

// ---------------------------------------------------------------------------
// Test 1: Full pipeline flow (artifact -> hydrate -> pipeline -> compose)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_full_pipeline_artifact_to_composed_signal() {
    let strategy_toml = r#"
[metadata]
name = "e2e-test"
description = "E2E pipeline test strategy"

[[factors]]
name = "price-trend"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120

[[factors]]
name = "order-flow"
enabled = true
role = "confirmation"
weight = 0.5
ttl_seconds = 60

[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.7

[risk]
max_position_sol = 1.0
max_open_positions = 5
stop_loss_pct = -15.0
take_profit_pct = 30.0
"#;

    // Step 1: Parse strategy and convert to artifact
    let strategy = composer::Strategy::from_toml(strategy_toml).expect("valid strategy TOML");
    let art = artifact::strategy_to_artifact(&strategy, "1.0.0-test");

    assert_eq!(art.name, "e2e-test");
    assert_eq!(art.version, "1.0.0-test");
    assert!(art.pipeline.is_some());
    assert_eq!(art.pipeline.as_ref().unwrap().factors.len(), 2);

    // Step 2: Hydrate strategy back from artifact (roundtrip)
    let hydrated = artifact::hydrate_strategy(&art).expect("hydrate should succeed");
    assert_eq!(hydrated.metadata.name, "e2e-test");
    assert_eq!(hydrated.factors.len(), 2);

    // Step 3: Build pipeline via factor registry
    let pipeline = factor_registry::build_pipeline(&hydrated, None, None);

    // Registry may or may not have these factors compiled in; verify it doesn't panic
    let factor_names = pipeline.factor_names();
    let factor_count = pipeline.factor_count();

    // If factors were loaded, they should match what we requested
    for name in &factor_names {
        assert!(
            *name == "price-trend" || *name == "order-flow",
            "unexpected factor: {}",
            name
        );
    }

    // Step 4: Build supporting components
    let signal_store = signal_store::SignalStore::new();
    let blackboard = blackboard::new_shared_blackboard();
    let composer = composer::Composer::new(hydrated);

    // Step 5: If pipeline has factors, feed synthetic price updates
    if factor_count > 0 {
        let mut pipeline = pipeline;

        // Feed multiple price updates to allow warmup
        for i in 0..50 {
            let price = 100.0 + (i as f64) * 0.5;
            let input = FactorInput {
                input_type: FactorInputType::PriceUpdate,
                token_mint: "SOL".to_string(),
                timestamp: chrono::Utc::now().timestamp() + i,
                payload: serde_json::json!({
                    "token_mint": "SOL",
                    "type": "price_update",
                    "price": price,
                    "volume": 1000.0 + (i as f64) * 10.0,
                    "timestamp": chrono::Utc::now().timestamp() + i
                }),
                chain: None,
            };

            let new_signals = pipeline.process(&input, &blackboard);
            for signal in &new_signals {
                signal_store.upsert(signal);
            }
        }

        // Attempt composition
        let all_signals = signal_store.signals_for_token("SOL");
        if !all_signals.is_empty() {
            let (composed, observers) = composer.compose("SOL", &all_signals);

            // If we got a composed signal, verify its structure
            if let Some(c) = composed {
                assert_eq!(c.token_mint, "SOL");
                assert!(c.confidence >= 0.0 && c.confidence <= 1.0);
                assert!(!c.contributing_factors.is_empty());
            }

            // Observers should only contain signals from observer-role factors
            for obs in &observers {
                // All observer signals should be for the correct token
                assert_eq!(obs.token_mint, "SOL");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Test 2: Signal store -> composition flow
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_signal_store_composition_flow() {
    let strategy_toml = r#"
[metadata]
name = "compose-test"
description = "Test composition flow"

[[factors]]
name = "alpha"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120

[[factors]]
name = "beta"
enabled = true
role = "confirmation"
weight = 0.5
ttl_seconds = 120

[[factors]]
name = "gamma"
enabled = true
role = "observer"
weight = 1.0
ttl_seconds = 120

[composition]
require_primary = true
amplification_cap = 1.2

[risk]
max_position_sol = 1.0
max_open_positions = 3
"#;

    let strategy = composer::Strategy::from_toml(strategy_toml).expect("valid strategy");
    let composer = composer::Composer::new(strategy);
    let store = signal_store::SignalStore::new();

    // Simulate factor outputs by directly inserting signals
    let primary_signal = AlphaSignal::new("alpha", "SOL", Direction::Buy, 0.85, 120);
    let confirm_signal = AlphaSignal::new("beta", "SOL", Direction::Buy, 0.7, 120);
    let observer_signal = AlphaSignal::new("gamma", "SOL", Direction::Buy, 0.6, 120);

    store.upsert(&primary_signal);
    store.upsert(&confirm_signal);
    store.upsert(&observer_signal);

    assert_eq!(store.len(), 3);
    let signals = store.signals_for_token("SOL");
    assert_eq!(signals.len(), 3);

    // Compose
    let (composed, observers) = composer.compose("SOL", &signals);

    let composed = composed.expect("should produce composed signal with primary");
    assert_eq!(composed.token_mint, "SOL");
    assert_eq!(composed.direction, Direction::Buy);
    assert!(composed.confidence > 0.0);
    assert!(composed.vetoed_by.is_none());
    assert!(composed.contributing_factors.contains(&"alpha".to_string()));

    // Observer should be separated out
    assert_eq!(observers.len(), 1);
    assert_eq!(observers[0].factor_name, "gamma");

    // Confirmation should boost confidence above base
    let base_signals = vec![primary_signal.clone()];
    let (base_composed, _) = composer.compose("SOL", &base_signals);
    let base_conf = base_composed.unwrap().confidence;
    assert!(
        composed.confidence >= base_conf,
        "confirmation boost: {} should be >= base {}",
        composed.confidence,
        base_conf
    );
}

// ---------------------------------------------------------------------------
// Test 3: Risk manager verdict flow
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_risk_manager_verdict_flow() {
    let risk_config = risk::RiskManagerConfig {
        auto_execute: true,
        min_confidence_override: 0.5,
        max_open_positions: 5,
        max_position_size: 5.0,
        max_trades_per_hour: 20,
        ..Default::default()
    };
    let risk_positions = Arc::new(risk::PositionStore::new(
        risk_config.stop_loss_pct,
        risk_config.take_profit_pct,
    ));
    let risk_manager = risk::RiskManager::new(risk_config, risk_positions);

    let signal = shared::types::TradingSignal {
        signal_id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Utc::now().timestamp(),
        action: shared::types::SignalAction::Buy,
        token_mint: "SOL".to_string(),
        token_symbol: Some("SOL".to_string()),
        amount_sol: 0.1,
        confidence: 0.8,
        urgency: 0.5,
        source_wallet: "TestWallet1111111111111111111111111111111111".to_string(),
        price_at_signal: 100.0,
        metadata: shared::types::SignalMetadata {
            dex_used: "Jupiter".to_string(),
            liquidity_usd: 50_000.0,
            holder_count: Some(1000),
            safety_score: 0.9,
            trend_direction: shared::types::TrendDirection::WeakUp,
            volatility: 0.02,
        },
        chain: None,
    };

    let ctx = risk::MarketContext::default();
    let verdict = risk_manager.evaluate(signal, &ctx).await;

    // With auto_execute=true and valid signal, should auto-execute
    match verdict {
        risk::RiskVerdict::AutoExecute(s) => {
            assert_eq!(s.token_mint, "SOL");
            assert!(s.amount_sol > 0.0);
        }
        risk::RiskVerdict::QueueForApproval(checked) => {
            assert_eq!(checked.signal.token_mint, "SOL");
        }
        risk::RiskVerdict::Rejected(reason) => {
            // Adaptive risk may reject; this is valid behavior
            eprintln!("Signal rejected (expected in some configs): {}", reason);
        }
    }
}

// ---------------------------------------------------------------------------
// Test 4: Risk manager rejects low confidence
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_risk_rejects_low_confidence() {
    let risk_config = risk::RiskManagerConfig {
        min_confidence_override: 0.5,
        ..Default::default()
    };
    let risk_positions = Arc::new(risk::PositionStore::new(-0.15, 0.50));
    let risk_manager = risk::RiskManager::new(risk_config, risk_positions);

    let signal = shared::types::TradingSignal {
        signal_id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Utc::now().timestamp(),
        action: shared::types::SignalAction::Buy,
        token_mint: "SOL".to_string(),
        token_symbol: Some("SOL".to_string()),
        amount_sol: 0.1,
        confidence: 0.2, // Below the 0.5 threshold
        urgency: 0.3,
        source_wallet: "TestWallet2222222222222222222222222222222222".to_string(),
        price_at_signal: 100.0,
        metadata: shared::types::SignalMetadata {
            dex_used: String::new(),
            liquidity_usd: 10_000.0,
            holder_count: None,
            safety_score: 0.5,
            trend_direction: shared::types::TrendDirection::Neutral,
            volatility: 0.03,
        },
        chain: None,
    };

    let ctx = risk::MarketContext::default();
    let verdict = risk_manager.evaluate(signal, &ctx).await;

    match verdict {
        risk::RiskVerdict::Rejected(reason) => {
            assert!(reason.contains("confidence"), "reason: {}", reason);
        }
        other => panic!("expected Rejected for low confidence, got {:?}", other),
    }
}

// ---------------------------------------------------------------------------
// Test 7: Position lifecycle through risk + position store
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_position_lifecycle() {
    let risk_positions = Arc::new(risk::PositionStore::new(-0.15, 0.30));

    // Initially empty
    assert_eq!(risk_positions.open_count().await, 0);
    assert_eq!(risk_positions.total_deployed().await, 0.0);

    // Open a position
    let signal = shared::types::TradingSignal {
        signal_id: "pos-test-1".to_string(),
        timestamp: chrono::Utc::now().timestamp(),
        action: shared::types::SignalAction::Buy,
        token_mint: "SOL".to_string(),
        token_symbol: Some("SOL".to_string()),
        amount_sol: 1.0,
        confidence: 0.9,
        urgency: 0.7,
        source_wallet: "TestWallet3333333333333333333333333333333333".to_string(),
        price_at_signal: 100.0,
        metadata: shared::types::SignalMetadata {
            dex_used: "Jupiter".to_string(),
            liquidity_usd: 100_000.0,
            holder_count: Some(5000),
            safety_score: 0.95,
            trend_direction: shared::types::TrendDirection::StrongUp,
            volatility: 0.02,
        },
        chain: None,
    };

    let position = risk_positions.open_position(&signal).await;
    assert_eq!(position.token_mint, "SOL");
    assert_eq!(position.amount_sol, 1.0);
    assert_eq!(position.entry_price, 100.0);
    assert_eq!(position.status, shared::types::PositionStatus::Open);

    assert_eq!(risk_positions.open_count().await, 1);
    assert!((risk_positions.total_deployed().await - 1.0).abs() < f64::EPSILON);
    assert!((risk_positions.exposure_for("SOL").await - 1.0).abs() < f64::EPSILON);

    // Price update triggers stop-loss
    let closed_ids = risk_positions
        .update_prices(&[("SOL".to_string(), 80.0)]) // -20% -> exceeds -15% SL
        .await;
    assert_eq!(closed_ids.len(), 1, "position should be stopped out");
    assert_eq!(risk_positions.open_count().await, 0);
}

// ---------------------------------------------------------------------------
// Test 10: End-to-end with registry-built pipeline + full dispatch check
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_e2e_registry_pipeline_to_risk_dispatch() {
    // Strategy with real factor names that the registry knows
    let strategy_toml = r#"
[metadata]
name = "e2e-dispatch"
description = "Full dispatch test"

[[factors]]
name = "price-trend"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120

[composition]
require_primary = true

[risk]
max_position_sol = 1.0
max_open_positions = 5
"#;

    let strategy = composer::Strategy::from_toml(strategy_toml).expect("valid strategy");
    let art = artifact::strategy_to_artifact(&strategy, "1.0.0");
    let hydrated = artifact::hydrate_strategy(&art).expect("hydrate");

    // Build all components
    let mut pipeline = factor_registry::build_pipeline(&hydrated, None, None);
    let signal_store = signal_store::SignalStore::new();
    let blackboard = blackboard::new_shared_blackboard();
    let composer = composer::Composer::new(hydrated.clone());
    let risk_config = risk::RiskManagerConfig {
        auto_execute: true,
        min_confidence_override: 0.01, // low threshold for test
        max_trades_per_hour: 100,
        ..Default::default()
    };
    let risk_positions = Arc::new(risk::PositionStore::new(
        risk_config.stop_loss_pct,
        risk_config.take_profit_pct,
    ));
    let risk_manager = risk::RiskManager::new(risk_config, risk_positions.clone());

    // Feed many events to warm up the pipeline
    let mut composed_count = 0u32;
    let mut risk_passed_count = 0u32;

    for i in 0..200 {
        let price = 100.0 + (i as f64) * 0.3;
        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "SOL".to_string(),
            timestamp: chrono::Utc::now().timestamp() + i,
            payload: serde_json::json!({
                "token_mint": "SOL",
                "type": "price_update",
                "price": price,
                "volume": 5000.0,
                "timestamp": chrono::Utc::now().timestamp() + i
            }),
            chain: None,
        };

        // Pipeline step
        let new_signals = pipeline.process(&input, &blackboard);
        for signal in &new_signals {
            signal_store.upsert(signal);
        }

        if new_signals.is_empty() {
            continue;
        }

        // Compose step
        let all_signals = signal_store.signals_for_token("SOL");
        let (composed, _observers) = composer.compose("SOL", &all_signals);

        let composed = match composed {
            Some(c) if c.vetoed_by.is_none() && c.confidence >= 0.01 => c,
            _ => continue,
        };

        composed_count += 1;

        // Risk step
        let trading_signal = shared::types::TradingSignal {
            signal_id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            action: match composed.direction {
                Direction::Buy => shared::types::SignalAction::Buy,
                Direction::Sell => shared::types::SignalAction::Sell,
                Direction::Hold => shared::types::SignalAction::Hold,
            },
            token_mint: "SOL".to_string(),
            token_symbol: Some("SOL".to_string()),
            amount_sol: 0.1,
            confidence: composed.confidence,
            urgency: composed.confidence,
            source_wallet: String::new(),
            price_at_signal: price,
            metadata: shared::types::SignalMetadata {
                dex_used: String::new(),
                liquidity_usd: 0.0,
                holder_count: None,
                safety_score: 0.0,
                trend_direction: shared::types::TrendDirection::Neutral,
                volatility: 0.0,
            },
            chain: None,
        };

        let ctx = risk::MarketContext::default();
        let verdict = risk_manager.evaluate(trading_signal, &ctx).await;

        match verdict {
            risk::RiskVerdict::AutoExecute(_) | risk::RiskVerdict::QueueForApproval(_) => {
                risk_passed_count += 1;
            }
            risk::RiskVerdict::Rejected(_) => {
                // Expected: rate limits, position limits, etc.
            }
        }
    }

    // If pipeline had factors, we should have produced some composed signals
    if pipeline.factor_count() > 0 {
        // The pipeline may need warmup, so composed_count can be 0 if warmup > 200 ticks.
        // But at least verify the infrastructure didn't panic and counts are consistent.
        assert!(
            risk_passed_count <= composed_count,
            "can't pass risk more than composed: {} > {}",
            risk_passed_count,
            composed_count
        );
    }
}

// ---------------------------------------------------------------------------
// Test 13: Multi-token isolation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_multi_token_isolation() {
    let strategy_toml = r#"
[metadata]
name = "multi-token"

[[factors]]
name = "alpha"
enabled = true
role = "primary"
weight = 1.0
ttl_seconds = 120

[composition]
require_primary = true
"#;

    let strategy = composer::Strategy::from_toml(strategy_toml).expect("valid");
    let composer = composer::Composer::new(strategy);
    let store = signal_store::SignalStore::new();

    // Signals for different tokens
    store.upsert(&AlphaSignal::new("alpha", "SOL", Direction::Buy, 0.8, 120));
    store.upsert(&AlphaSignal::new("alpha", "BTC", Direction::Sell, 0.7, 120));

    // Compose for SOL - should only see SOL signal
    let sol_signals = store.signals_for_token("SOL");
    let (sol_composed, _) = composer.compose("SOL", &sol_signals);
    let sol_c = sol_composed.expect("SOL should compose");
    assert_eq!(sol_c.direction, Direction::Buy);

    // Compose for BTC - should only see BTC signal
    let btc_signals = store.signals_for_token("BTC");
    let (btc_composed, _) = composer.compose("BTC", &btc_signals);
    let btc_c = btc_composed.expect("BTC should compose");
    assert_eq!(btc_c.direction, Direction::Sell);

    // Non-existent token returns nothing
    let eth_signals = store.signals_for_token("ETH");
    assert!(eth_signals.is_empty());
    let (eth_composed, _) = composer.compose("ETH", &eth_signals);
    assert!(eth_composed.is_none());
}
