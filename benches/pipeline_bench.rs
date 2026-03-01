use std::sync::Arc;

use blackboard::Blackboard;
use composer::{Composer, Strategy};
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use factor_price_trend::PriceTrendFactor;
use factor_swap_momentum::safety::{SafetyChecker, SafetyReport};
use factor_swap_momentum::SwapMomentumFactor;
use pipeline::Pipeline;
use shared::types::{DexType, SwapAction, TokenInfo};
use shared::SOL_MINT;

const TARGET_MINT: &str = "TargetToken111111111111111111111111111";

// ── Helpers ──────────────────────────────────────────────────────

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

fn warmed_swap_factor() -> SwapMomentumFactor {
    let safety = make_safety_checker();
    let mut factor = SwapMomentumFactor::new(safety, 0.0);
    for _ in 0..6 {
        factor.process(&make_swap_input(SwapAction::Buy, 5.0));
    }
    assert!(factor.warmup_complete());
    factor
}

fn warmed_price_factor() -> PriceTrendFactor {
    let mut factor = PriceTrendFactor::new(5, 0.02, 0);
    for _ in 0..10 {
        factor.process(&make_price_input(0.001));
    }
    assert!(factor.warmup_complete());
    factor
}

/// A simple mock factor used as a third factor in the 3-factor pipeline bench.
struct MockConfirmationFactor {
    warmed: bool,
}

impl AlphaFactor for MockConfirmationFactor {
    fn name(&self) -> &str {
        "mock-confirmation"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::Swap {
            return None;
        }
        Some(AlphaSignal::new(
            self.name(),
            &input.token_mint,
            Direction::Buy,
            0.6,
            120,
        ))
    }

    fn warmup_complete(&self) -> bool {
        self.warmed
    }

    fn reset(&mut self) {
        self.warmed = false;
    }
}

fn test_strategy_3_factors() -> Strategy {
    let toml = r#"
[metadata]
name = "bench-strategy"
description = "Benchmark strategy with 3 factors"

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

[[factors]]
name = "mock-confirmation"
enabled = true
scope = []
role = "confirmation"
weight = 0.3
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

// ── Benchmarks ───────────────────────────────────────────────────

fn bench_single_factor_process(c: &mut Criterion) {
    let mut factor = warmed_swap_factor();
    let input = make_swap_input(SwapAction::Buy, 10.0);

    c.bench_function("single_factor_process", |b| {
        b.iter(|| {
            black_box(factor.process(black_box(&input)));
        });
    });
}

fn bench_pipeline_3_factors(c: &mut Criterion) {
    let mut pipeline = Pipeline::new();
    pipeline.add_factor(Box::new(warmed_swap_factor()));
    pipeline.add_factor(Box::new(warmed_price_factor()));
    pipeline.add_factor(Box::new(MockConfirmationFactor { warmed: true }));

    assert!(pipeline.all_warmed_up());
    assert_eq!(pipeline.factor_count(), 3);

    let blackboard = Blackboard::new();
    let input = make_swap_input(SwapAction::Buy, 10.0);

    c.bench_function("pipeline_3_factors", |b| {
        b.iter(|| {
            black_box(pipeline.process(black_box(&input), &blackboard));
        });
    });
}

fn bench_composer(c: &mut Criterion) {
    let strategy = test_strategy_3_factors();
    let composer = Composer::new(strategy);

    let signals = vec![
        AlphaSignal::new("swap-momentum", TARGET_MINT, Direction::Buy, 0.8, 120),
        AlphaSignal::new("price-trend", TARGET_MINT, Direction::Buy, 0.7, 120),
        AlphaSignal::new("mock-confirmation", TARGET_MINT, Direction::Buy, 0.6, 120),
    ];

    c.bench_function("composer_3_signals", |b| {
        b.iter(|| {
            black_box(composer.compose(black_box(TARGET_MINT), black_box(&signals)));
        });
    });
}

criterion_group!(
    benches,
    bench_single_factor_process,
    bench_pipeline_3_factors,
    bench_composer,
);
criterion_main!(benches);
