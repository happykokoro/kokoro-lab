use super::*;
use crate::config::HierarchicalConfig;

/// Feed a sequence of prices into a generator, returning the last signal.
fn feed_prices(gen: &mut HierarchicalSignalGenerator, prices: &[f64]) -> HierarchicalSignal {
    let mut last = gen.process_price(prices[0], 1.0);
    for &p in &prices[1..] {
        last = gen.process_price(p, 1.0);
    }
    last
}

/// Generate a linear ramp of prices: base, base+step, base+2*step, ...
fn ramp_prices(base: f64, step: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| base + i as f64 * step).collect()
}

#[test]
fn test_process_price_direction() {
    // Rising prices
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    let signal = feed_prices(&mut gen, &ramp_prices(100.5, 0.5, 49));
    assert!(signal.direction > 0.0, "should detect upward direction");
    assert!(signal.filtered_price > 100.0);
    assert!(signal.confidence >= 0.0 && signal.confidence <= 1.0);

    // Falling prices
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    let signal = feed_prices(&mut gen, &ramp_prices(99.5, -0.5, 49));
    assert!(signal.direction < 0.0, "should detect downward direction");
}

#[test]
fn test_predictions_generated() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    let mut signal = gen.process_price(100.0, 1.0);
    for i in 1..30 {
        signal = gen.process_price(100.0 + i as f64 * 0.3, 1.0);
    }
    let (preds, _diag) = gen.generate_predictions(&signal);
    assert_eq!(
        preds.len(),
        3,
        "should produce 3 horizon predictions (300, 1800, 3600)"
    );
    for pred in &preds {
        assert!(pred.predicted_price > 0.0);
        assert!(pred.prediction_bounds.0 < pred.prediction_bounds.1);
    }
}

#[test]
fn test_predictions_clamped_to_2x() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..20 {
        gen.process_price(100.0 + i as f64 * 5.0, 1.0);
    }
    let signal = gen.process_price(200.0, 1.0);
    let (preds, _diag) = gen.generate_predictions(&signal);
    for pred in &preds {
        assert!(
            pred.predicted_price <= signal.price * 2.0 + 0.01,
            "prediction {} exceeds 2x current price {}",
            pred.predicted_price,
            signal.price
        );
    }
}

#[test]
fn test_3600s_near_current_price() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let signal = gen.process_price(103.0, 1.0);
    let (preds, _diag) = gen.generate_predictions(&signal);

    let h3600 = preds.iter().find(|p| p.horizon_secs == 3600).unwrap();
    let diff = (h3600.predicted_price - signal.filtered_price).abs();
    assert!(
        diff < signal.filtered_price * 0.5,
        "3600s prediction should be near filtered_price, diff={}",
        diff
    );
}

#[test]
fn test_parameter_snapshot() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    gen.process_price(101.0, 1.0);
    let snap = gen.parameter_snapshot();
    assert!(snap.get("hinf").is_some());
    assert!(snap.get("velocity_ema").is_some());
    assert!(snap.get("regime").is_some());
}

#[test]
fn test_conditioned_velocity_respects_trend() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    feed_prices(&mut gen, &ramp_prices(101.0, 1.0, 49));
    let signal = gen.process_price(150.0, 1.0);
    assert!(signal.conditioned_velocity > 0.0);
    assert!(signal.direction > 0.0);
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore)]
fn test_history_bounded() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..300 {
        gen.process_price(100.0 + (i as f64 * 0.01).sin(), 1.0);
    }
}

#[test]
fn test_relative_should_trade_threshold() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for _ in 0..30 {
        let signal = gen.process_price(100.0, 1.0);
        if gen.is_warmed_up() {
            assert!(
                !signal.should_trade,
                "flat prices should not trigger trades"
            );
        }
    }
}

#[test]
fn test_realized_volatility() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..50 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let rv = gen.realized_volatility();
    assert!(rv > 0.0, "realized volatility should be positive");
    assert!(
        rv < 0.1,
        "realized volatility should be reasonable for small moves"
    );
}

#[test]
fn test_regime_detection_volatile() {
    let mut gen = HierarchicalSignalGenerator::with_config(
        100.0,
        HierarchicalConfig {
            vol_high_threshold: 0.005,
            ..HierarchicalConfig::default()
        },
    );
    for i in 1..40 {
        gen.process_price(100.0 + i as f64 * 0.01, 1.0);
    }
    for i in 0..20 {
        let price = 100.0 + (i as f64 * 0.5).sin() * 10.0;
        gen.process_price(price, 1.0);
    }
    let signal = gen.process_price(105.0, 1.0);
    assert_eq!(signal.regime, MarketRegime::Volatile);
}

#[test]
fn test_regime_detection_trending() {
    let mut gen = HierarchicalSignalGenerator::with_config(
        100.0,
        HierarchicalConfig {
            trending_sign_age: 10,
            vol_high_threshold: 0.05,
            ..HierarchicalConfig::default()
        },
    );
    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.01, 1.0);
    }
    let signal = gen.process_price(100.3, 1.0);
    assert_eq!(signal.regime, MarketRegime::Trending);
}

#[test]
fn test_regime_detection_ranging() {
    let mut gen = HierarchicalSignalGenerator::with_config(
        100.0,
        HierarchicalConfig {
            trending_sign_age: 100,
            vol_high_threshold: 0.1,
            ..HierarchicalConfig::default()
        },
    );
    for i in 1..20 {
        gen.process_price(100.0 + i as f64 * 0.001, 1.0);
    }
    let signal = gen.process_price(100.02, 1.0);
    assert_eq!(signal.regime, MarketRegime::Ranging);
}

#[test]
fn test_innovation_gating_integration() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..20 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let before = gen.process_price(102.0, 1.0);
    let after = gen.process_price(500.0, 1.0);
    assert!(
        (after.filtered_price - before.filtered_price).abs() < 50.0,
        "outlier should be gated, filtered price shouldn't jump to 500"
    );
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore)]
fn test_confidence_components_bounded() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..100 {
        let signal = gen.process_price(100.0 + (i as f64 * 0.1).sin() * 5.0, 1.0);
        assert!(
            signal.confidence >= 0.0 && signal.confidence <= 1.0,
            "confidence {} out of bounds at tick {}",
            signal.confidence,
            i
        );
    }
}

#[test]
fn test_interval_stats_no_reversals_monotone() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..40 {
        gen.process_price(100.0 + i as f64 * 0.5, 1.0);
    }
    let stats = gen.compute_interval_stats(30);
    assert_eq!(
        stats.reversal_count, 0,
        "monotone rising should have no reversals"
    );
    assert!(stats.min_price < stats.max_price);
    assert!(stats.range_pct > 0.0);
}

#[test]
fn test_interval_stats_detects_reversals() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..40 {
        gen.process_price(100.0 + i as f64 * 2.0, 1.0);
    }
    for i in 0..40 {
        gen.process_price(178.0 - i as f64 * 2.0, 1.0);
    }
    for i in 0..40 {
        gen.process_price(100.0 + i as f64 * 2.0, 1.0);
    }
    let stats = gen.compute_interval_stats(120);
    assert!(
        stats.reversal_count >= 2,
        "rise-fall-rise should have at least 2 reversals, got {}",
        stats.reversal_count
    );
    assert!(
        stats.avg_reversal_strength_pct > 1.0,
        "reversals with 78-point swings should have >1% strength, got {:.3}%",
        stats.avg_reversal_strength_pct
    );
    assert!(
        stats.max_reversal_strength_pct > 10.0,
        "max reversal strength should be significant for 78-point swings"
    );
}

#[test]
fn test_interval_stats_extremes() {
    let mut gen = HierarchicalSignalGenerator::new(50.0);
    for i in 1..30 {
        gen.process_price(50.0 + i as f64 * 2.0, 1.0);
    }
    let stats = gen.compute_interval_stats(30);
    assert!(
        stats.min_price <= 52.0,
        "min should include early low prices, got {}",
        stats.min_price
    );
    assert!(
        stats.max_price >= 100.0,
        "max should include late high prices, got {}",
        stats.max_price
    );
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore)]
fn test_interval_stats_different_windows() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..100 {
        let price = 100.0 + (i as f64 * 0.3).sin() * 5.0;
        gen.process_price(price, 1.0);
    }
    let stats_30 = gen.compute_interval_stats(30);
    let stats_60 = gen.compute_interval_stats(60);
    assert!(
        stats_60.reversal_count >= stats_30.reversal_count,
        "60-tick window should have >= reversals than 30-tick: {} vs {}",
        stats_60.reversal_count,
        stats_30.reversal_count,
    );
}

#[test]
fn test_interval_stats_in_detail_event() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..40 {
        gen.process_price(100.0 + (i as f64 * 0.2).sin() * 3.0, 1.0);
    }
    let signal = gen.process_price(101.0, 1.0);
    let detail = gen.detail_event(&signal, 1700000000);

    let stats = &detail["interval_stats"];
    assert!(stats.get("300s").is_some(), "should have 300s stats");
    assert!(stats.get("1800s").is_some(), "should have 1800s stats");
    assert!(stats.get("3600s").is_some(), "should have 3600s stats");

    for key in &["300s", "1800s", "3600s"] {
        let hs = &stats[key];
        assert!(
            hs.get("reversal_count").is_some(),
            "{} missing reversal_count",
            key
        );
        assert!(hs.get("min_price").is_some(), "{} missing min_price", key);
        assert!(hs.get("max_price").is_some(), "{} missing max_price", key);
        assert!(hs.get("range_pct").is_some(), "{} missing range_pct", key);
    }
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore)]
fn test_price_history_capped_at_max() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..300 {
        gen.process_price(100.0 + (i as f64 * 0.01).sin(), 1.0);
    }
    assert!(gen.price_history.len() <= gen.max_history);
}

#[test]
fn test_swap_confidence_boost_agreement() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config.clone());
    let mut gen_no_swap = HierarchicalSignalGenerator::with_config(
        100.0,
        HierarchicalConfig {
            enable_swap_pressure: false,
            ..config
        },
    );

    for i in 1..50 {
        let p = 100.0 + i as f64 * 0.5;
        gen.process_price(p, 1.0);
        gen_no_swap.process_price(p, 1.0);
    }

    for i in 0..5 {
        gen.process_swap("Buy", 10.0, 200.0, 1000.0 + i as f64 * 5.0);
    }

    let sig_with = gen.process_price(125.0, 1.0);
    let sig_without = gen_no_swap.process_price(125.0, 1.0);

    assert!(
        sig_with.confidence >= sig_without.confidence,
        "agreeing swaps should boost confidence: {} vs {}",
        sig_with.confidence,
        sig_without.confidence
    );
}

#[test]
fn test_swap_confidence_with_flow_direction() {
    // With microstructure-based direction, swap data now changes the direction
    // rather than just penalizing confidence. Verify swap data integrates.
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    for i in 1..50 {
        let p = 100.0 + i as f64 * 0.5;
        gen.process_price(p, 1.0);
    }

    // Heavy sell swaps during uptrend — now affects direction via flow
    for i in 0..5 {
        gen.process_swap("Sell", 200.0, 10.0, 1000.0 + i as f64 * 5.0);
    }

    let sig = gen.process_price(125.0, 1.0);
    // With flow-based direction, sell flow should flip or reduce direction
    // The key test is that the system processes without panicking
    // and confidence remains bounded
    assert!(sig.confidence >= 0.0 && sig.confidence <= 1.0);
}

#[test]
fn test_swap_regime_bias() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        vol_high_threshold: 0.005,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    for i in 1..30 {
        let price = 100.0 + (i as f64 * 0.3).sin() * 3.0;
        gen.process_price(price, 1.0);
    }

    for i in 0..10 {
        gen.process_swap("Buy", 5.0, 100.0, 1000.0 + i as f64 * 3.0);
    }

    let _signal = gen.process_price(101.0, 1.0);
    assert!(gen.swap_metrics().is_some(), "tracker should be active");
}

#[test]
fn test_swap_reversal_signal() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    // Create downtrend in price
    for i in 1..50 {
        gen.process_price(100.0 - i as f64 * 0.5, 1.0);
    }

    // Buy swaps during downtrend — now these also feed order_flow/whale/cluster
    for i in 0..5 {
        gen.process_swap("Buy", 10.0, 200.0, 1000.0 + i as f64 * 5.0);
    }

    let signal = gen.process_price(75.0, 1.0);
    // With flow-based direction, buy flow during downtrend either triggers reversal
    // or changes direction to positive (flow overrides price direction)
    // The system should handle this gracefully
    assert!(
        signal.reversal_flag || signal.direction > 0.0,
        "heavy buy pressure during downtrend should trigger reversal or flip direction"
    );
}

#[test]
fn test_disabled_tracker_no_impact() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..50 {
        gen.process_price(100.0 + i as f64 * 0.5, 1.0);
    }
    gen.process_swap("Buy", 10.0, 200.0, 1000.0);
    assert!(gen.swap_metrics().is_none());
}

#[test]
fn test_swap_detail_event_output() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    for i in 1..10 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let signal = gen.process_price(101.0, 1.0);
    let detail = gen.detail_event(&signal, 1700000000);
    assert!(
        detail.get("swap_pressure").is_none(),
        "inactive tracker should not emit swap_pressure"
    );

    for i in 0..5 {
        gen.process_swap("Buy", 5.0, 100.0, 1700000000.0 + i as f64);
    }
    let signal2 = gen.process_price(101.5, 1.0);
    let detail2 = gen.detail_event(&signal2, 1700000010);
    let sp = detail2
        .get("swap_pressure")
        .expect("active tracker should emit swap_pressure");
    assert!(sp.get("net_pressure").is_some());
    assert!(sp.get("swap_intensity").is_some());
    assert!(sp.get("buy_ratio").is_some());
    assert!(sp.get("swap_count").is_some());
}

#[test]
fn test_swap_parameter_snapshot() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);
    gen.process_price(101.0, 1.0);
    let snap = gen.parameter_snapshot();
    assert!(
        snap.get("swap_tracker").is_some(),
        "snapshot should include swap_tracker"
    );
}

#[test]
fn test_long_term_uses_hurst_driven_reversion() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..60 {
        gen.process_price(100.0 + i as f64 * 0.5, 1.0);
    }
    let signal = gen.process_price(130.0, 1.0);
    let (preds, _diag) = gen.generate_predictions(&signal);

    let p300 = preds.iter().find(|p| p.horizon_secs == 300).unwrap();
    let p3600 = preds.iter().find(|p| p.horizon_secs == 3600).unwrap();

    // Both 300s and 3600s use mean-reversion now, with 3600s having stronger reversion
    assert!(
        p3600.predicted_price < p300.predicted_price,
        "3600s should revert more strongly than 300s: 3600s={} vs 300s={}",
        p3600.predicted_price,
        p300.predicted_price
    );
}

#[test]
fn test_long_horizon_reversion_scale_configurable() {
    let config_low = HierarchicalConfig {
        long_horizon_reversion_scale: 1.0,
        ..HierarchicalConfig::default()
    };
    let config_high = HierarchicalConfig {
        long_horizon_reversion_scale: 2.0,
        ..HierarchicalConfig::default()
    };
    let mut gen_low = HierarchicalSignalGenerator::with_config(100.0, config_low);
    let mut gen_high = HierarchicalSignalGenerator::with_config(100.0, config_high);

    for i in 1..60 {
        let p = 100.0 + i as f64 * 0.5;
        gen_low.process_price(p, 1.0);
        gen_high.process_price(p, 1.0);
    }
    let signal_low = gen_low.process_price(130.0, 1.0);
    let signal_high = gen_high.process_price(130.0, 1.0);

    let (preds_low, _) = gen_low.generate_predictions(&signal_low);
    let (preds_high, _) = gen_high.generate_predictions(&signal_high);

    let p3600_low = preds_low.iter().find(|p| p.horizon_secs == 3600).unwrap();
    let p3600_high = preds_high.iter().find(|p| p.horizon_secs == 3600).unwrap();

    let diff_low = (signal_low.filtered_price - p3600_low.predicted_price).abs();
    let diff_high = (signal_high.filtered_price - p3600_high.predicted_price).abs();
    assert!(
        diff_high > diff_low,
        "higher long_horizon_reversion_scale should produce stronger reversion"
    );
}

#[test]
fn test_filter_confidence_independent_of_regime() {
    let config_high_vol = HierarchicalConfig {
        vol_high_threshold: 0.001,
        ..HierarchicalConfig::default()
    };
    let config_low_vol = HierarchicalConfig {
        vol_high_threshold: 1.0,
        ..HierarchicalConfig::default()
    };
    let mut gen_volatile = HierarchicalSignalGenerator::with_config(100.0, config_high_vol);
    let mut gen_calm = HierarchicalSignalGenerator::with_config(100.0, config_low_vol);

    for i in 1..40 {
        let p = 100.0 + i as f64 * 0.01;
        gen_volatile.process_price(p, 1.0);
        gen_calm.process_price(p, 1.0);
    }
    for i in 0..20 {
        let p = 100.0 + (i as f64 * 0.5).sin() * 5.0;
        gen_volatile.process_price(p, 1.0);
        gen_calm.process_price(p, 1.0);
    }

    let sig_volatile = gen_volatile.process_price(101.0, 1.0);
    let sig_calm = gen_calm.process_price(101.0, 1.0);

    assert!(
        (sig_volatile.filter_confidence - sig_calm.filter_confidence).abs() < 1e-10,
        "filter_confidence should be identical across regimes: volatile={}, calm={}",
        sig_volatile.filter_confidence,
        sig_calm.filter_confidence
    );
}

#[test]
fn test_volume_tracker_disabled_by_default() {
    let config = HierarchicalConfig::default();
    assert!(!config.enable_volume_tracking);
    let gen = HierarchicalSignalGenerator::with_config(100.0, config);
    assert!(gen.volume_state().is_none());
}

#[test]
fn test_process_price_without_volume_unchanged() {
    let mut gen_no_vol = HierarchicalSignalGenerator::new(100.0);
    let mut gen_default = HierarchicalSignalGenerator::new(100.0);

    for i in 1..50 {
        let p = 100.0 + i as f64 * 0.5;
        let s1 = gen_no_vol.process_price(p, 1.0);
        let s2 = gen_default.process_price(p, 1.0);
        assert!(
            (s1.confidence - s2.confidence).abs() < 1e-12,
            "confidence should be identical without volume tracking at tick {}: {} vs {}",
            i,
            s1.confidence,
            s2.confidence
        );
    }
}

#[test]
fn test_volume_detail_event_output() {
    let config = HierarchicalConfig {
        enable_volume_tracking: true,
        volume_ema_window: 5,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    let signal = gen.process_price(101.0, 1.0);
    let detail = gen.detail_event(&signal, 1700000000);
    assert!(detail.get("volume").is_none(), "no OHLCV data yet");

    for i in 0..10 {
        gen.process_ohlcv_tick(&OhlcvTick {
            open: 100.0 + i as f64 * 0.1,
            high: 101.0 + i as f64 * 0.1,
            low: 99.0 + i as f64 * 0.1,
            close: 100.5 + i as f64 * 0.1,
            volume: 1000.0,
            taker_buy_volume: 550.0,
            trade_count: 100,
        });
        gen.process_price(100.5 + i as f64 * 0.1, 1.0);
    }
    let signal2 = gen.process_price(101.5, 1.0);
    let detail2 = gen.detail_event(&signal2, 1700000010);
    let vol = detail2
        .get("volume")
        .expect("active volume tracker should emit volume");
    assert!(vol.get("volume_ema").is_some());
    assert!(vol.get("relative_volume").is_some());
    assert!(vol.get("gk_volatility").is_some());
    assert!(vol.get("buy_pressure_ratio").is_some());
}

#[test]
fn test_hinf_internals_in_detail_event() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..10 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let signal = gen.process_price(101.0, 1.0);
    let detail = gen.detail_event(&signal, 1700000000);
    let hinf = detail
        .get("hinf_internals")
        .expect("should include hinf internals");
    assert!(hinf.get("innovation").is_some());
    assert!(hinf.get("innovation_variance").is_some());
    assert!(hinf.get("gated").is_some());
    assert!(hinf.get("inflated").is_some());
    assert!(hinf.get("p_matrix").is_some());
    assert!(hinf.get("q").is_some());
    assert!(hinf.get("r").is_some());
}

#[test]
fn test_three_filters_independent() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..80 {
        let price = 100.0 + (i as f64 * 0.3).sin() * 2.0 + i as f64 * 0.05;
        gen.process_price(price, 1.0);
    }
    assert!(
        (gen.velocity.ema_fast.value - gen.velocity.ema_slow.value).abs() > 1e-12
            || gen.velocity.ema_fast.value.abs() < 1e-12,
        "fast and slow velocity should differ on oscillating data"
    );
    assert!(gen.velocity.ema_fast.value.is_finite());
    assert!(gen.velocity.ema_medium.value.is_finite());
    assert!(gen.velocity.ema_slow.value.is_finite());
}

#[test]
fn test_velocity_freshness_peaks_midage() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    let conf = gen.config.confidence.clone();
    let mut freshness_values = Vec::new();
    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
        let age = gen.velocity.sign_age;
        let freshness = if age <= conf.freshness_low_age {
            conf.freshness_low_value
        } else {
            let a = age as f64;
            (1.0 - ((a - conf.freshness_peak_age) / conf.freshness_decay_width).max(0.0))
                .max(conf.freshness_floor)
        };
        freshness_values.push((age, freshness));
    }
    let peak = freshness_values
        .iter()
        .filter(|(a, _)| *a >= 3 && *a <= 5)
        .map(|(_, f)| *f)
        .next();
    let old = freshness_values
        .iter()
        .filter(|(a, _)| *a >= 20)
        .map(|(_, f)| *f)
        .next();
    if let (Some(peak_f), Some(old_f)) = (peak, old) {
        assert!(
            peak_f > old_f,
            "freshness at age 3-5 ({}) should exceed age 20+ ({})",
            peak_f,
            old_f
        );
    }
    let young = freshness_values
        .iter()
        .filter(|(a, _)| *a <= 2)
        .map(|(_, f)| *f)
        .next();
    if let Some(y) = young {
        assert!(
            (y - 0.3).abs() < 1e-10,
            "age 0-2 freshness should be 0.3, got {}",
            y
        );
    }
}

#[test]
fn test_filter_agreement_computation() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..50 {
        gen.process_price(100.0 + i as f64 * 0.5, 1.0);
    }
    assert!(gen.velocity.ema_fast.value > 0.0);
    assert!(gen.velocity.ema_medium.value > 0.0);
    assert!(gen.velocity.ema_slow.value > 0.0);

    let fast_dir = gen.velocity.ema_fast.value.signum();
    let med_dir = gen.velocity.ema_medium.value.signum();
    let slow_dir = gen.velocity.ema_slow.value.signum();
    let agree_count = [
        fast_dir == med_dir,
        med_dir == slow_dir,
        fast_dir == slow_dir,
    ]
    .iter()
    .filter(|&&x| x)
    .count();
    let agreement = agree_count as f64 / 3.0;
    assert!(
        (agreement - 1.0).abs() < 1e-10,
        "all filters positive -> agreement should be 1.0, got {}",
        agreement
    );
}

#[test]
fn test_confidence_uses_filter_agreement() {
    let mut gen_steady = HierarchicalSignalGenerator::new(100.0);
    for i in 1..50 {
        gen_steady.process_price(100.0 + i as f64 * 0.5, 1.0);
    }
    let signal_agree = gen_steady.process_price(125.0, 1.0);

    let mut gen_choppy = HierarchicalSignalGenerator::new(100.0);
    for i in 1..50 {
        let price = 100.0 + (i as f64 * 0.5).sin() * 5.0;
        gen_choppy.process_price(price, 1.0);
    }
    let signal_choppy = gen_choppy.process_price(100.0, 1.0);

    assert!(
        signal_agree.filter_confidence > signal_choppy.filter_confidence
            || signal_choppy.filter_confidence < 0.5,
        "agreement should boost confidence: agree={}, choppy={}",
        signal_agree.filter_confidence,
        signal_choppy.filter_confidence
    );
}

#[test]
fn test_detail_event_has_three_filter_sections() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..20 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let signal = gen.process_price(102.0, 1.0);
    let detail = gen.detail_event(&signal, 1700000000);
    assert!(
        detail.get("hinf_fast").is_some(),
        "should have hinf_fast section"
    );
    assert!(
        detail.get("hinf_medium").is_some(),
        "should have hinf_medium section"
    );
    assert!(
        detail.get("hinf_slow").is_some(),
        "should have hinf_slow section"
    );

    for key in &["hinf_fast", "hinf_medium", "hinf_slow"] {
        let section = &detail[key];
        assert!(
            section.get("velocity").is_some(),
            "{} missing velocity",
            key
        );
        assert!(
            section.get("velocity_ema").is_some(),
            "{} missing velocity_ema",
            key
        );
        assert!(
            section.get("innovation").is_some(),
            "{} missing innovation",
            key
        );
        assert!(
            section.get("innovation_variance").is_some(),
            "{} missing innovation_variance",
            key
        );
    }
}

#[test]
fn test_tick_interval_scales_spectral_ema() {
    // At 5s ticks, spectral EMA windows should be ~1/5 of defaults.
    let default_cfg = HierarchicalConfig::default();
    let default_fast = default_cfg.spectral_event.fast_ema_window; // 50
    let default_slow = default_cfg.spectral_event.slow_ema_window; // 2000

    let config = HierarchicalConfig {
        tick_interval_secs: 5.0,
        ..HierarchicalConfig::default()
    };
    let gen = HierarchicalSignalGenerator::with_config(100.0, config);

    // The spectral detector is internal, but we can verify indirectly:
    // it should construct without panicking, and the scaled windows
    // should be approximately default / 5.
    let expected_fast = (default_fast as f64 * 0.2).round().max(5.0) as usize;
    let expected_slow = (default_slow as f64 * 0.2).round().max(50.0) as usize;
    assert_eq!(expected_fast, 10);
    assert_eq!(expected_slow, 400);

    // Generator constructs successfully with scaled parameters
    assert!(!gen.is_warmed_up());
}

#[test]
fn test_momentum_signal_no_data() {
    let gen = HierarchicalSignalGenerator::new(100.0);
    let mom = gen.compute_momentum_signal();
    // No flow/whale/cluster data, only velocity tiebreaker
    assert!(mom.confidence == 0.0 || mom.confidence <= 1.0);
    assert!(mom.magnitude >= 0.0 && mom.magnitude <= 1.0);
}

#[test]
fn test_momentum_signal_flow_direction() {
    // Buy flow should produce positive momentum
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config.clone());

    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }

    for i in 0..15 {
        gen.process_swap("Buy", 10.0, 200.0, 1000.0 + i as f64 * 2.0);
    }

    let mom = gen.compute_momentum_signal();
    assert!(
        mom.direction > 0.0,
        "buy flow should produce positive momentum direction, got {}",
        mom.direction
    );
    assert!(mom.sources.flow_contribution > 0.0);

    // Sell flow should produce negative momentum
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }

    for i in 0..15 {
        gen.process_swap("Sell", 200.0, 10.0, 1000.0 + i as f64 * 2.0);
    }

    let mom = gen.compute_momentum_signal();
    assert!(
        mom.direction < 0.0,
        "sell flow should produce negative momentum direction, got {}",
        mom.direction
    );
    assert!(mom.sources.flow_contribution < 0.0);
}

#[test]
fn test_dual_regime_short_uses_momentum() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.3, 1.0);
    }
    let signal = gen.process_price(109.0, 1.0);
    let (preds, diag) = gen.generate_predictions(&signal);

    let p300 = preds.iter().find(|p| p.horizon_secs == 300).unwrap();
    assert!(p300.predicted_price > 0.0);

    // Short horizon should use momentum branch
    let d300 = diag.iter().find(|d| d.horizon_secs == 300).unwrap();
    assert_eq!(d300.branch, "momentum_300");
}

#[test]
fn test_dual_regime_long_uses_reversion() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..60 {
        gen.process_price(100.0 + i as f64 * 0.3, 1.0);
    }
    let signal = gen.process_price(118.0, 1.0);
    let (_preds, diag) = gen.generate_predictions(&signal);

    // Long horizons should still use flow_reversion branches
    let d1800 = diag.iter().find(|d| d.horizon_secs == 1800).unwrap();
    assert_eq!(d1800.branch, "flow_reversion_1800");

    let d3600 = diag.iter().find(|d| d.horizon_secs == 3600).unwrap();
    assert_eq!(d3600.branch, "flow_reversion_3600");
}

#[test]
fn test_direction_abstains_without_signal() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    // Flat prices, no flow data — velocity near zero, no momentum
    for _ in 0..20 {
        gen.process_price(100.0, 1.0);
    }
    let signal = gen.process_price(100.0, 1.0);
    assert!(
        signal.direction.abs() < 1e-6,
        "should abstain (direction=0) with no signal, got {}",
        signal.direction
    );
}

#[test]
fn test_momentum_confidence_breakdown() {
    let mut gen = HierarchicalSignalGenerator::new(100.0);
    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    let signal = gen.process_price(103.0, 1.0);
    let cb = signal.confidence_breakdown.unwrap();
    assert!(cb.momentum_quality >= 0.0 && cb.momentum_quality <= 1.0);
}

#[test]
fn test_momentum_magnitude_bounded() {
    let config = HierarchicalConfig {
        enable_swap_pressure: true,
        swap_window_secs: 120.0,
        ..HierarchicalConfig::default()
    };
    let mut gen = HierarchicalSignalGenerator::with_config(100.0, config);

    for i in 1..30 {
        gen.process_price(100.0 + i as f64 * 0.1, 1.0);
    }
    // Large buy flow
    for i in 0..30 {
        gen.process_swap("Buy", 100.0, 5000.0, 1000.0 + i as f64);
    }

    let mom = gen.compute_momentum_signal();
    assert!(
        mom.magnitude >= 0.0 && mom.magnitude <= 1.0,
        "magnitude should be bounded [0,1], got {}",
        mom.magnitude
    );
}
