pub mod filters;
pub mod hierarchical;
mod metadata;

use factor_core::{AlphaFactor, AlphaSignal, FactorInput, FactorInputType, HorizonPrediction};
pub use filters::hinf_filter::HInfConfig;
pub use filters::particle_filter::ParticleConfig;
pub use filters::precision_filter::PrecisionFilterConfig;
pub use filters::trend_filter::TrendFilterConfig;
pub use filters::unscented_kalman::UkfConfig;
pub use hierarchical::HierarchicalConfig;
use hierarchical::{HierarchicalSignalGenerator, OhlcvTick};
use metadata::{build_signal_metadata, direction_from_predictions, to_horizon_prediction};
use tracing::debug;

// ══════════════════════════════════════════════════════════════════
//  Hierarchical Filter Factor
// ══════════════════════════════════════════════════════════════════

pub struct HierarchicalFilterFactor {
    generators: std::collections::HashMap<String, HierarchicalSignalGenerator>,
    tick_count: usize,
    warmup_ticks: usize,
    config: HierarchicalConfig,
    detail_events: Vec<serde_json::Value>,
    emit_details: bool,
}

impl HierarchicalFilterFactor {
    pub fn new(warmup_ticks: usize) -> Self {
        Self::with_config(warmup_ticks, HierarchicalConfig::default())
    }

    pub fn with_config(warmup_ticks: usize, config: HierarchicalConfig) -> Self {
        Self {
            generators: std::collections::HashMap::new(),
            tick_count: 0,
            warmup_ticks,
            config,
            detail_events: Vec::new(),
            emit_details: false,
        }
    }
}

impl AlphaFactor for HierarchicalFilterFactor {
    fn name(&self) -> &str {
        "hierarchical-filters"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        // Route Swap events to the swap pressure tracker (no signal emitted)
        if input.input_type == FactorInputType::Swap {
            let action = input.payload.get("action")?.as_str()?;
            let amount_in = input.payload.get("amount_in")?.as_f64()?;
            let amount_out = input.payload.get("amount_out")?.as_f64()?;
            let ts = input.timestamp as f64;
            if let Some(gen) = self.generators.get_mut(&input.token_mint) {
                gen.process_swap(action, amount_in, amount_out, ts);
            }
            return None;
        }

        // Only consume PriceUpdate events
        let (price, token_mint) = match input.input_type {
            FactorInputType::PriceUpdate => {
                let p = input.payload.get("price")?.as_f64()?;
                (p, &input.token_mint)
            }
            _ => return None,
        };

        let config = self.config.clone();
        let gen = self
            .generators
            .entry(token_mint.clone())
            .or_insert_with(|| HierarchicalSignalGenerator::with_config(price, config));

        // Extract optional OHLCV from payload (backward-compatible: price-only still works)
        let ohlcv_tick = match (
            input.payload.get("open").and_then(|v| v.as_f64()),
            input.payload.get("high").and_then(|v| v.as_f64()),
            input.payload.get("low").and_then(|v| v.as_f64()),
            input.payload.get("volume").and_then(|v| v.as_f64()),
        ) {
            (Some(o), Some(h), Some(l), Some(v)) => Some(OhlcvTick {
                open: o,
                high: h,
                low: l,
                close: price,
                volume: v,
                taker_buy_volume: input
                    .payload
                    .get("taker_buy_volume")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(v * 0.5),
                trade_count: input
                    .payload
                    .get("trade_count")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32,
            }),
            _ => None,
        };

        if let Some(tick) = &ohlcv_tick {
            gen.process_ohlcv_tick(tick);
        }

        gen.update_tick_timing(input.timestamp as f64);
        let signal = gen.process_price(price, 1.0);
        self.tick_count += 1;

        // Collect detail events if enabled (even during warmup)
        if self.emit_details {
            let detail = gen.detail_event(&signal, input.timestamp);
            self.detail_events.push(detail);
        }

        if !gen.is_warmed_up() {
            return None;
        }

        if !signal.should_trade {
            return None;
        }

        // Generate predictions FIRST, then derive direction from consensus
        let (raw_predictions, prediction_diagnostics) = gen.generate_predictions(&signal);
        let predictions: Vec<HorizonPrediction> = raw_predictions
            .into_iter()
            .map(to_horizon_prediction)
            .collect();
        let direction = direction_from_predictions(&predictions, signal.filtered_price);

        debug!(
            "Hierarchical signal: {:?} {} conf={:.2} trend_vel={:.6} cond_vel={:.6} regime={:?}",
            direction,
            &token_mint[..token_mint.len().min(8)],
            signal.confidence,
            signal.trend_velocity,
            signal.conditioned_velocity,
            signal.regime,
        );

        let metadata = build_signal_metadata(
            gen,
            &signal,
            &prediction_diagnostics,
            self.tick_count,
            input.timestamp,
        );

        let alpha = AlphaSignal::new(self.name(), token_mint, direction, signal.confidence, 120)
            .with_metadata(metadata)
            .with_predictions(predictions);

        Some(alpha)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.generators.clear();
        self.tick_count = 0;
        self.detail_events.clear();
    }

    fn record_prediction_error(
        &mut self,
        token_mint: &str,
        horizon_secs: u64,
        predicted: f64,
        actual: f64,
    ) {
        if let Some(gen) = self.generators.get_mut(token_mint) {
            gen.record_prediction_error(horizon_secs, predicted, actual);
        }
    }

    fn enable_details(&mut self) {
        self.emit_details = true;
    }

    fn take_detail_events(&mut self) -> Vec<serde_json::Value> {
        std::mem::take(&mut self.detail_events)
    }
}

/// Create a HierarchicalFilterFactor from JSON parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn factor_core::AlphaFactor>> {
    let cfg: HierarchicalConfig = serde_json::from_value(params.clone()).unwrap_or_default();
    Some(Box::new(HierarchicalFilterFactor::with_config(10, cfg)))
}

#[cfg(test)]
mod hierarchical_tests {
    use super::*;

    fn make_price_input(mint: &str, price: f64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: mint.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({ "price": price }),
            chain: None,
        }
    }

    #[test]
    fn test_hierarchical_ignores_non_price_non_swap() {
        let mut factor = HierarchicalFilterFactor::new(10);
        let input = FactorInput {
            input_type: FactorInputType::OfiUpdate,
            token_mint: "test".to_string(),
            timestamp: 0,
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_hierarchical_swap_events_no_signal() {
        let mut factor = HierarchicalFilterFactor::new(3);
        for i in 0..20 {
            let price = 100.0 + i as f64 * 0.5;
            let input = FactorInput {
                input_type: FactorInputType::Swap,
                token_mint: "SOL".to_string(),
                timestamp: 1700000000 + i,
                payload: serde_json::json!({
                    "action": "Buy",
                    "amount_in": price * 10.0,
                    "amount_out": 10.0,
                }),
                chain: None,
            };
            assert!(
                factor.process(&input).is_none(),
                "swap events should not produce signals"
            );
        }
        assert!(
            !factor.warmup_complete(),
            "swap-only feed should not warm up"
        );
        assert_eq!(factor.tick_count, 0);
    }

    #[test]
    fn test_hierarchical_swap_routes_to_tracker() {
        let config = crate::hierarchical::HierarchicalConfig {
            enable_swap_pressure: true,
            swap_window_secs: 120.0,
            ..crate::hierarchical::HierarchicalConfig::default()
        };
        let mut factor = HierarchicalFilterFactor::with_config(3, config);

        let price_input = make_price_input("SOL", 100.0);
        factor.process(&price_input);

        for i in 0..5 {
            let input = FactorInput {
                input_type: FactorInputType::Swap,
                token_mint: "SOL".to_string(),
                timestamp: 1700000000 + i,
                payload: serde_json::json!({
                    "action": "Buy",
                    "amount_in": 5.0,
                    "amount_out": 100.0,
                }),
                chain: None,
            };
            assert!(factor.process(&input).is_none());
        }
        assert_eq!(factor.tick_count, 1);
    }

    #[test]
    fn test_hierarchical_swap_skips_unknown_token() {
        let config = crate::hierarchical::HierarchicalConfig {
            enable_swap_pressure: true,
            ..crate::hierarchical::HierarchicalConfig::default()
        };
        let mut factor = HierarchicalFilterFactor::with_config(3, config);

        let input = FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "UNKNOWN".to_string(),
            timestamp: 1700000000,
            payload: serde_json::json!({
                "action": "Buy",
                "amount_in": 5.0,
                "amount_out": 100.0,
            }),
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_hierarchical_processes_prices() {
        let mut factor = HierarchicalFilterFactor::new(5);
        for i in 0..20 {
            let input = make_price_input("TokenMint123", 100.0 + i as f64 * 2.0);
            factor.process(&input);
        }
        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_hierarchical_reset() {
        let mut factor = HierarchicalFilterFactor::new(5);
        let input = make_price_input("Token1", 100.0);
        factor.process(&input);
        assert!(factor.tick_count > 0);
        factor.reset();
        assert_eq!(factor.tick_count, 0);
        assert!(factor.generators.is_empty());
    }

    #[test]
    fn test_hierarchical_signal_has_predictions() {
        let mut factor = HierarchicalFilterFactor::new(3);
        for i in 0..60 {
            let input = make_price_input("SOL", 100.0 + i as f64 * 1.0);
            if let Some(signal) = factor.process(&input) {
                assert!(!signal.predictions.is_empty());
                for pred in &signal.predictions {
                    assert!(pred.predicted_price > 0.0);
                    let price = 100.0 + i as f64 * 1.0;
                    assert!(pred.predicted_price <= price * 2.0 + 0.01);
                    assert!(pred.predicted_price >= price * 0.5 - 0.01);
                }
                return;
            }
        }
    }

    #[test]
    fn test_hierarchical_detail_events() {
        let mut factor = HierarchicalFilterFactor::new(3);
        factor.enable_details();
        for i in 0..10 {
            let input = make_price_input("SOL", 100.0 + i as f64 * 0.1);
            factor.process(&input);
        }
        let details = factor.take_detail_events();
        assert!(!details.is_empty(), "should collect detail events");
        assert!(details[0].get("timestamp").is_some());
    }

    #[test]
    fn test_signal_metadata_includes_augmentation() {
        let mut factor = HierarchicalFilterFactor::new(3);
        let mut got_signal = false;
        for i in 0..80 {
            let input = make_price_input("SOL", 100.0 + i as f64 * 1.0);
            if let Some(signal) = factor.process(&input) {
                let meta = &signal.metadata;
                assert!(
                    meta.get("statistical").is_some(),
                    "missing statistical metrics in signal metadata"
                );
                let stats = meta.get("statistical").unwrap();
                assert!(stats.get("hurst_exponent").is_some());
                assert!(stats.get("fractal_dimension").is_some());
                assert!(stats.get("sample_entropy").is_some());
                assert!(stats.get("dynamic_reversion_factor").is_some());
                got_signal = true;
                break;
            }
        }
        assert!(got_signal, "should have produced at least one signal");
    }

    #[test]
    fn test_ohlcv_extraction_from_payload() {
        let config = crate::hierarchical::HierarchicalConfig {
            enable_volume_tracking: true,
            volume_ema_window: 5,
            ..crate::hierarchical::HierarchicalConfig::default()
        };
        let mut factor = HierarchicalFilterFactor::with_config(3, config);
        factor.enable_details();

        for i in 0..20 {
            let price = 100.0 + i as f64 * 0.5;
            let input = FactorInput {
                input_type: FactorInputType::PriceUpdate,
                token_mint: "SOL".to_string(),
                timestamp: 1700000000 + i * 60,
                payload: serde_json::json!({
                    "price": price,
                    "token_mint": "SOL",
                    "open": price - 0.1,
                    "high": price + 0.5,
                    "low": price - 0.5,
                    "volume": 5000.0 + i as f64 * 100.0,
                    "taker_buy_volume": 2800.0 + i as f64 * 50.0,
                    "trade_count": 150,
                }),
                chain: None,
            };
            factor.process(&input);
        }

        let details = factor.take_detail_events();
        let last_detail = details.last().unwrap();
        assert!(
            last_detail.get("volume").is_some(),
            "OHLCV payload should activate volume tracker in detail events"
        );
    }

    #[test]
    fn test_missing_ohlcv_graceful_fallback() {
        let config = crate::hierarchical::HierarchicalConfig {
            enable_volume_tracking: true,
            volume_ema_window: 5,
            ..crate::hierarchical::HierarchicalConfig::default()
        };
        let mut factor = HierarchicalFilterFactor::with_config(3, config);
        factor.enable_details();

        for i in 0..20 {
            let input = make_price_input("SOL", 100.0 + i as f64 * 0.5);
            factor.process(&input);
        }

        let details = factor.take_detail_events();
        let last_detail = details.last().unwrap();
        assert!(
            last_detail.get("volume").is_none(),
            "price-only input should not produce volume data even with volume tracking enabled"
        );
    }
}
