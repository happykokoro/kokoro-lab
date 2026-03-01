use super::*;

#[test]
fn test_new_config_deserialization() {
    let toml_str = r#"
        warmup_ticks = 30
        velocity_ema_window = 7
        reversal_threshold = -0.3
        max_extrapolation_secs = 90.0
        vol_high_threshold = 0.004
        trending_sign_age = 12
        [hinf]
        gamma = 1.3
        innovation_gate_reject = 5.0
        innovation_gate_inflate = 3.0
        inflate_factor = 2.5
    "#;
    let config: HierarchicalConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.warmup_ticks, 30);
    assert_eq!(config.velocity_ema_window, 7);
    assert!((config.hinf.gamma - 1.3).abs() < 1e-12);
    assert!((config.hinf.innovation_gate_reject - 5.0).abs() < 1e-12);
}

#[test]
fn test_sub_configs_default_when_absent() {
    let toml_str = r#"
        warmup_ticks = 50
    "#;
    let config: HierarchicalConfig = toml::from_str(toml_str).unwrap();
    // All sub-configs should have their defaults
    assert!((config.confidence.innovation_quality_weight - 0.30).abs() < 1e-12);
    assert!((config.regime.trending_probability - 0.8).abs() < 1e-12);
    assert_eq!(config.prediction.horizons, vec![300, 1800, 3600]);
    assert!((config.swap.burst_window_secs - 2.0).abs() < 1e-12);
    assert!((config.volume.high_volume_threshold - 1.5).abs() < 1e-12);
    assert!((config.trade_gate.min_relative_velocity - 0.0001).abs() < 1e-12);
    assert_eq!(config.ema.medium_window, 10);
    assert_eq!(config.internal.max_history, 512);
}

#[test]
fn test_existing_toml_backward_compatible() {
    // Simulate the existing hierarchical-test.toml format (no sub-configs)
    let toml_str = r#"
        warmup_ticks = 50
        velocity_ema_window = 5
        reversal_threshold = -0.5
        max_extrapolation_secs = 120.0
        vol_high_threshold = 0.005
        trending_sign_age = 10
        enable_swap_pressure = true
        swap_window_secs = 120.0
        long_horizon_reversion_scale = 1.4
        enable_volume_tracking = true
        volume_ema_window = 20

        [hinf]
        gamma = 1.2
        process_noise = [1e-7, 0.0, 0.0, 1e-9]
        measurement_noise = 1e-8
        innovation_gate_reject = 4.0
        innovation_gate_inflate = 2.5
        inflate_factor = 3.0

        [hinf_medium]
        gamma = 1.3
        process_noise = [1e-8, 0.0, 0.0, 1e-10]
        measurement_noise = 1e-7

        [hinf_slow]
        gamma = 1.5
        process_noise = [1e-9, 0.0, 0.0, 1e-11]
        measurement_noise = 1e-6
    "#;
    let config: HierarchicalConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(config.warmup_ticks, 50);
    assert!(config.enable_swap_pressure);
    assert!(config.enable_volume_tracking);
    // Sub-configs should all be defaults
    assert!((config.confidence.innovation_quality_weight - 0.30).abs() < 1e-12);
    assert_eq!(config.internal.max_history, 512);
}
