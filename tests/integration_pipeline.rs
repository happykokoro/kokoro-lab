use std::sync::Arc;

use blackboard::Blackboard;
use composer::{Composer, Strategy};
use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use factor_price_trend::PriceTrendFactor;
use factor_swap_momentum::safety::{SafetyChecker, SafetyReport};
use factor_swap_momentum::SwapMomentumFactor;
use pipeline::Pipeline;
use risk::{
    MarketContext, MarketRegime, PositionStore, RiskManager, RiskManagerConfig, RiskVerdict,
};
use shared::types::{
    DexType, SignalAction, SignalMetadata, SwapAction, TokenInfo, TradingSignal, TrendDirection,
};
use shared::SOL_MINT;

// ── Helpers ──────────────────────────────────────────────────────

const TARGET_MINT: &str = "TargetToken111111111111111111111111111";

fn make_safety_checker() -> Arc<SafetyChecker> {
    let checker = SafetyChecker::new(0.0, 0.0);
    checker.insert_report(SafetyReport {
        mint: TARGET_MINT.to_string(),
        score: 0.9,
        mint_authority_revoked: true,
        freeze_authority_revoked: true,
        liquidity_usd: 100_000.0,
        holder_count: Some(5000),
        top10_concentration: Some(30.0),
        is_safe: true,
        reason: "Passed".to_string(),
        checked_at: chrono::Utc::now().timestamp(),
    });
    Arc::new(checker)
}

fn make_swap_input(action: SwapAction, amount_sol: f64) -> FactorInput {
    let (token_in, token_out) = match action {
        SwapAction::Buy => (
            TokenInfo {
                mint: SOL_MINT.to_string(),
                symbol: Some("SOL".to_string()),
                decimals: 9,
            },
            TokenInfo {
                mint: TARGET_MINT.to_string(),
                symbol: Some("TEST".to_string()),
                decimals: 6,
            },
        ),
        SwapAction::Sell => (
            TokenInfo {
                mint: TARGET_MINT.to_string(),
                symbol: Some("TEST".to_string()),
                decimals: 6,
            },
            TokenInfo {
                mint: SOL_MINT.to_string(),
                symbol: Some("SOL".to_string()),
                decimals: 9,
            },
        ),
    };

    let swap = shared::types::DetectedSwap {
        signature: format!("sig_{}", chrono::Utc::now().timestamp_millis()),
        wallet: "Wallet111111111111111111111111111111111111111".to_string(),
        wallet_nickname: Some("TestWhale".to_string()),
        timestamp: chrono::Utc::now().timestamp(),
        dex: DexType::Jupiter,
        action,
        token_in,
        token_out,
        amount_in: amount_sol,
        amount_out: amount_sol * 1000.0,
    };

    FactorInput {
        input_type: FactorInputType::Swap,
        token_mint: TARGET_MINT.to_string(),
        timestamp: chrono::Utc::now().timestamp(),
        payload: serde_json::to_value(&swap).unwrap(),
        chain: None,
    }
}

fn make_price_input(price: f64) -> FactorInput {
    FactorInput {
        input_type: FactorInputType::PriceUpdate,
        token_mint: TARGET_MINT.to_string(),
        timestamp: chrono::Utc::now().timestamp(),
        payload: serde_json::json!({ "price": price }),
        chain: None,
    }
}

fn test_strategy() -> Strategy {
    let toml = r#"
[metadata]
name = "integration-test-strategy"
description = "Strategy for pipeline integration test"

[[factors]]
name = "swap-momentum"
enabled = true
scope = []
role = "primary"
weight = 1.0
ttl_seconds = 120

[[factors]]
name = "price-trend"
enabled = true
scope = []
role = "confirmation"
weight = 0.5
ttl_seconds = 120

[composition]
require_primary = true
amplification_cap = 1.2
correlation_warning_threshold = 0.7

[risk]
max_position_sol = 5.0
max_open_positions = 3
stop_loss_pct = -15.0
take_profit_pct = 50.0
"#;
    Strategy::from_toml(toml).unwrap()
}

fn composed_signal_to_trading_signal(
    direction: Direction,
    confidence: f64,
    token_mint: &str,
) -> TradingSignal {
    TradingSignal {
        signal_id: format!("sig-{}", chrono::Utc::now().timestamp_millis()),
        timestamp: chrono::Utc::now().timestamp(),
        action: match direction {
            Direction::Buy => SignalAction::Buy,
            Direction::Sell => SignalAction::Sell,
            Direction::Hold => SignalAction::Hold,
        },
        token_mint: token_mint.to_string(),
        token_symbol: Some("TEST".to_string()),
        amount_sol: 1.0,
        confidence,
        urgency: 0.5,
        source_wallet: "Wallet111111111111111111111111111111111111111".to_string(),
        price_at_signal: 0.001,
        metadata: SignalMetadata {
            dex_used: "Jupiter".to_string(),
            liquidity_usd: 100_000.0,
            holder_count: Some(5000),
            safety_score: 0.9,
            trend_direction: TrendDirection::WeakUp,
            volatility: 0.001,
        },
        chain: None,
    }
}

// ── Integration test ─────────────────────────────────────────────

#[test]
fn test_full_pipeline_with_mock_data() {
    // ---- Stage 1: Construct and warm up factors individually ----
    //
    // The Pipeline skips factors whose warmup_complete() returns false,
    // so we warm each factor by calling process() directly before
    // registering them with the Pipeline.

    let safety = make_safety_checker();

    // SwapMomentumFactor (primary): needs 20 ticks to warm up (default min_observations)
    let mut swap_factor = SwapMomentumFactor::new(safety.clone(), 0.0);
    for _ in 0..25 {
        let input = make_swap_input(SwapAction::Buy, 5.0);
        swap_factor.process(&input);
    }
    assert!(
        swap_factor.warmup_complete(),
        "SwapMomentumFactor should be warmed up after 25 ticks"
    );

    // PriceTrendFactor (confirmation): warmup_ticks=0 so it's ready immediately,
    // but we still need to initialize the EMA with a baseline price series.
    let mut price_factor = PriceTrendFactor::new(5, 0.02, 0);
    for _ in 0..10 {
        let input = make_price_input(0.001);
        price_factor.process(&input);
    }
    assert!(
        price_factor.warmup_complete(),
        "PriceTrendFactor should be warmed up"
    );

    // ---- Stage 2: Build the pipeline with warmed-up factors ----
    let mut pipeline = Pipeline::new();
    pipeline.add_factor(Box::new(swap_factor));
    pipeline.add_factor(Box::new(price_factor));

    assert_eq!(pipeline.factor_count(), 2);
    assert_eq!(
        pipeline.factor_names(),
        vec!["swap-momentum", "price-trend"]
    );
    assert!(pipeline.all_warmed_up(), "All factors should be warmed up");

    let blackboard = Blackboard::new();

    // ---- Stage 3: Run pipeline with a Buy swap -> expect signal ----
    let buy_input = make_swap_input(SwapAction::Buy, 10.0);
    let signals = pipeline.process(&buy_input, &blackboard);

    // SwapMomentumFactor should produce a Buy signal
    assert!(
        !signals.is_empty(),
        "Pipeline should produce at least one signal from a Buy swap"
    );

    let swap_signal = signals
        .iter()
        .find(|s| s.factor_name == "swap-momentum")
        .expect("Expected a swap-momentum signal");
    assert_eq!(swap_signal.direction, Direction::Buy);
    assert!(swap_signal.confidence >= 0.0 && swap_signal.confidence <= 1.0);
    assert_eq!(swap_signal.token_mint, TARGET_MINT);
    assert!(!swap_signal.is_expired());

    // ---- Stage 4: Feed a bullish price deviation -> trigger price-trend ----
    // Big price jump above EMA to trigger Buy from price-trend
    let price_signal_input = make_price_input(0.0015); // 50% above EMA
    let price_signals = pipeline.process(&price_signal_input, &blackboard);

    let trend_signal = price_signals
        .iter()
        .find(|s| s.factor_name == "price-trend");
    // Price-trend should fire a Buy given the large deviation
    assert!(
        trend_signal.is_some(),
        "PriceTrendFactor should produce a signal on large price deviation"
    );
    let trend_signal = trend_signal.unwrap();
    assert_eq!(trend_signal.direction, Direction::Buy);

    // ---- Stage 5: Compose all signals ----
    // Collect all signals from both runs
    let mut all_signals: Vec<AlphaSignal> = Vec::new();
    all_signals.extend(signals);
    all_signals.extend(price_signals);

    let strategy = test_strategy();
    let composer = Composer::new(strategy);

    let (composed, observers) = composer.compose(TARGET_MINT, &all_signals);

    assert!(
        composed.is_some(),
        "Composer should produce a composed signal when primary signal exists"
    );
    let composed = composed.unwrap();

    assert_eq!(composed.token_mint, TARGET_MINT);
    assert_eq!(composed.direction, Direction::Buy);
    assert!(
        composed.confidence > 0.0,
        "Composed confidence should be positive"
    );
    assert!(
        composed.confidence <= 1.0,
        "Composed confidence should be <= 1.0"
    );
    assert!(composed.vetoed_by.is_none(), "No filter should veto");
    assert!(
        composed
            .contributing_factors
            .contains(&"swap-momentum".to_string()),
        "swap-momentum should be a contributing factor"
    );

    // Observers should be empty (no observer-role signals in our test data)
    assert!(observers.is_empty());

    // ---- Stage 6: Run through risk manager (async, use tokio runtime) ----
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let risk_config = RiskManagerConfig {
            max_open_positions: 3,
            max_position_size: 5.0,
            denomination: "SOL".to_string(),
            max_exposure_per_token_pct: 0.25,
            max_trades_per_hour: 20,
            min_confidence_override: 0.0, // permissive for test
            auto_execute: false,
            approval_ttl_secs: 300,
            stop_loss_pct: -0.15,
            take_profit_pct: 0.50,
            slippage_tolerance_pct: 1.0,
            adaptive: Default::default(),
            asset_class_limits: Default::default(),
        };

        let positions = Arc::new(PositionStore::new(
            risk_config.stop_loss_pct,
            risk_config.take_profit_pct,
        ));
        let risk_manager = RiskManager::new(risk_config, positions);

        // Convert composed signal into a TradingSignal for the risk manager
        let trading_signal = composed_signal_to_trading_signal(
            composed.direction,
            composed.confidence,
            &composed.token_mint,
        );

        let market_ctx = MarketContext {
            regime: MarketRegime::Unknown,
            regime_confidence: 0.0,
            volatility: 0.03,
            trend_score: 0.0,
            price_std: 0.0,
            trending_probability: 0.5,
            portfolio_drawdown: 0.0,
            portfolio_heat: 0.0,
        };

        let verdict = risk_manager.evaluate(trading_signal, &market_ctx).await;

        match verdict {
            RiskVerdict::QueueForApproval(checked) => {
                assert!(
                    checked.reject_reason.is_none(),
                    "Signal should not be rejected"
                );
                assert_eq!(
                    checked.status,
                    risk::SignalStatus::PendingApproval,
                    "Signal should be pending approval"
                );
                assert!(
                    checked.signal.confidence > 0.0,
                    "Signal confidence should be positive"
                );
            }
            RiskVerdict::AutoExecute(_) => {
                panic!("Expected QueueForApproval since auto_execute=false");
            }
            RiskVerdict::Rejected(reason) => {
                panic!("Signal should not be rejected, got: {}", reason);
            }
        }
    });
}
