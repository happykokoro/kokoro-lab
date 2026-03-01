use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use std::collections::HashMap;
use tracing::debug;

/// Price trend factor: tracks EMA of price, produces signals when
/// price deviates significantly from EMA.
/// price > EMA * (1 + threshold) -> Buy
/// price < EMA * (1 - threshold) -> Sell
pub struct PriceTrendFactor {
    ema_states: HashMap<String, EmaState>,
    ema_alpha: f64,
    threshold_pct: f64,
    tick_count: usize,
    warmup_ticks: usize,
}

struct EmaState {
    ema: f64,
    initialized: bool,
}

impl PriceTrendFactor {
    pub fn new(ema_period: usize, threshold_pct: f64, warmup_ticks: usize) -> Self {
        let alpha = 2.0 / (ema_period as f64 + 1.0);
        Self {
            ema_states: HashMap::new(),
            ema_alpha: alpha,
            threshold_pct,
            tick_count: 0,
            warmup_ticks,
        }
    }
}

impl AlphaFactor for PriceTrendFactor {
    fn name(&self) -> &str {
        "price-trend"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::PriceUpdate {
            return None;
        }

        let price = input.payload.get("price")?.as_f64()?;
        let token_mint = &input.token_mint;

        let state = self
            .ema_states
            .entry(token_mint.clone())
            .or_insert(EmaState {
                ema: 0.0,
                initialized: false,
            });

        if !state.initialized {
            state.ema = price;
            state.initialized = true;
            self.tick_count += 1;
            return None;
        }

        // Update EMA
        state.ema = self.ema_alpha * price + (1.0 - self.ema_alpha) * state.ema;

        if state.ema == 0.0 {
            self.tick_count += 1;
            return None;
        }

        let deviation_pct = (price - state.ema) / state.ema;
        let ema_val = state.ema;
        // Drop the mutable borrow on self.ema_states before accessing self.name()
        let _ = state;

        self.tick_count += 1;

        let (direction, confidence) = if deviation_pct > self.threshold_pct {
            // Price above EMA -> bullish
            let conf = (deviation_pct / self.threshold_pct * 0.5).clamp(0.3, 0.9);
            (Direction::Buy, conf)
        } else if deviation_pct < -self.threshold_pct {
            // Price below EMA -> bearish
            let conf = (deviation_pct.abs() / self.threshold_pct * 0.5).clamp(0.3, 0.9);
            (Direction::Sell, conf)
        } else {
            return None;
        };

        debug!(
            "PriceTrend: {:?} dev={:.4}% ema={:.6} price={:.6} conf={:.2}",
            direction,
            deviation_pct * 100.0,
            ema_val,
            price,
            confidence,
        );

        let signal = AlphaSignal::new(self.name(), token_mint, direction, confidence, 120)
            .with_metadata(serde_json::json!({
                "ema": ema_val,
                "price": price,
                "deviation_pct": deviation_pct,
            }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.ema_states.clear();
        self.tick_count = 0;
    }
}

/// Create a PriceTrendFactor with default parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(
    _params: &serde_json::Value,
) -> Option<Box<dyn factor_core::AlphaFactor>> {
    Some(Box::new(PriceTrendFactor::new(20, 0.02, 5)))
}

#[cfg(test)]
mod tests {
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
    fn test_first_price_returns_none() {
        let mut factor = PriceTrendFactor::new(20, 0.02, 5);
        let input = make_price_input("Token1", 100.0);
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_buy_signal_on_uptrend() {
        let mut factor = PriceTrendFactor::new(5, 0.02, 0);
        let mint = "Token1";

        // Initialize
        factor.process(&make_price_input(mint, 100.0));

        // Feed stable prices to set EMA near 100
        for _ in 0..10 {
            factor.process(&make_price_input(mint, 100.0));
        }

        // Big jump above EMA
        let signal = factor.process(&make_price_input(mint, 105.0));
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
    }

    #[test]
    fn test_sell_signal_on_downtrend() {
        let mut factor = PriceTrendFactor::new(5, 0.02, 0);
        let mint = "Token1";

        factor.process(&make_price_input(mint, 100.0));
        for _ in 0..10 {
            factor.process(&make_price_input(mint, 100.0));
        }

        let signal = factor.process(&make_price_input(mint, 95.0));
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Sell);
    }

    #[test]
    fn test_no_signal_within_threshold() {
        let mut factor = PriceTrendFactor::new(5, 0.05, 0);
        let mint = "Token1";

        factor.process(&make_price_input(mint, 100.0));
        for _ in 0..10 {
            factor.process(&make_price_input(mint, 100.0));
        }

        // Small movement within threshold
        let signal = factor.process(&make_price_input(mint, 101.0));
        assert!(signal.is_none());
    }

    #[test]
    fn test_reset() {
        let mut factor = PriceTrendFactor::new(5, 0.02, 5);
        factor.process(&make_price_input("T1", 100.0));
        assert!(factor.tick_count > 0);

        factor.reset();
        assert_eq!(factor.tick_count, 0);
        assert!(factor.ema_states.is_empty());
    }
}
