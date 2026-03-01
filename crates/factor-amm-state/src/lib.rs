use amm_math::directional_liquidity;
use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ──────────────────────────────────────────────────────────────────
//  AMM State Factor
//
//  Two signals from pool state:
//  1. LP Repositioning: detects shifts in liquidity distribution
//     (sophisticated LPs expressing directional conviction)
//  2. Liquidity Density: thin zones ahead → potential for large moves
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmmStateConfig {
    #[serde(default = "default_reposition_threshold")]
    pub reposition_threshold: f64,
    #[serde(default = "default_density_lookback")]
    pub density_lookback_ticks: u32,
    #[serde(default = "default_imbalance_threshold")]
    pub imbalance_threshold: f64,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: u64,
}

fn default_reposition_threshold() -> f64 {
    0.1
}
fn default_density_lookback() -> u32 {
    50
}
fn default_imbalance_threshold() -> f64 {
    2.0
}
fn default_ttl() -> u64 {
    120
}

impl Default for AmmStateConfig {
    fn default() -> Self {
        Self {
            reposition_threshold: default_reposition_threshold(),
            density_lookback_ticks: default_density_lookback(),
            imbalance_threshold: default_imbalance_threshold(),
            ttl_seconds: default_ttl(),
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct TickSnapshot {
    tick_data: Vec<(i32, f64)>,
    current_tick: i32,
    timestamp: i64,
}

pub struct AmmStateFactor {
    previous_snapshots: HashMap<String, TickSnapshot>,
    config: AmmStateConfig,
    update_count: usize,
}

impl AmmStateFactor {
    pub fn new(config: AmmStateConfig) -> Self {
        Self {
            previous_snapshots: HashMap::new(),
            config,
            update_count: 0,
        }
    }
}

impl AlphaFactor for AmmStateFactor {
    fn name(&self) -> &str {
        "amm-state"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        // Only process pool state updates (sent as PriceUpdate with pool data)
        if input.input_type != FactorInputType::DepthUpdate {
            return None;
        }

        let token = &input.token_mint;

        // Parse tick_data and current_tick from payload
        let tick_data: Vec<(i32, f64)> = input
            .payload
            .get("tick_data")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let current_tick = input
            .payload
            .get("current_tick")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;

        if tick_data.is_empty() {
            return None;
        }

        let current = TickSnapshot {
            tick_data: tick_data.clone(),
            current_tick,
            timestamp: input.timestamp,
        };

        self.update_count += 1;

        // Need previous snapshot for repositioning detection
        let signal = if let Some(prev) = self.previous_snapshots.get(token) {
            self.analyze(token, prev, &current)
        } else {
            None
        };

        self.previous_snapshots.insert(token.clone(), current);
        signal
    }

    fn warmup_complete(&self) -> bool {
        self.update_count >= 2
    }

    fn reset(&mut self) {
        self.previous_snapshots.clear();
        self.update_count = 0;
    }
}

impl AmmStateFactor {
    fn analyze(
        &self,
        token: &str,
        prev: &TickSnapshot,
        current: &TickSnapshot,
    ) -> Option<AlphaSignal> {
        // 1. LP Repositioning Signal
        let reposition_signal = self.detect_repositioning(prev, current);

        // 2. Liquidity Density Signal
        let density_signal = self.detect_density_imbalance(current);

        // Combine: repositioning takes priority
        if let Some((direction, confidence, metadata)) = reposition_signal {
            return Some(
                AlphaSignal::new(
                    "amm-state",
                    token,
                    direction,
                    confidence,
                    self.config.ttl_seconds,
                )
                .with_metadata(metadata),
            );
        }

        if let Some((direction, confidence, metadata)) = density_signal {
            return Some(
                AlphaSignal::new(
                    "amm-state",
                    token,
                    direction,
                    confidence,
                    self.config.ttl_seconds,
                )
                .with_metadata(metadata),
            );
        }

        None
    }

    /// Detect LP repositioning by comparing liquidity distribution shift.
    fn detect_repositioning(
        &self,
        prev: &TickSnapshot,
        current: &TickSnapshot,
    ) -> Option<(Direction, f64, serde_json::Value)> {
        let range = self.config.density_lookback_ticks;

        let (prev_ahead, prev_behind) =
            directional_liquidity(&prev.tick_data, prev.current_tick, range);
        let (cur_ahead, cur_behind) =
            directional_liquidity(&current.tick_data, current.current_tick, range);

        let prev_total = (prev_ahead + prev_behind).max(1.0);
        let cur_total = (cur_ahead + cur_behind).max(1.0);

        let prev_ratio = prev_ahead / prev_total;
        let cur_ratio = cur_ahead / cur_total;
        let shift = cur_ratio - prev_ratio;

        if shift.abs() < self.config.reposition_threshold {
            return None;
        }

        // LPs moved liquidity ahead (upside) → bullish conviction
        let direction = if shift > 0.0 {
            Direction::Buy
        } else {
            Direction::Sell
        };

        let raw_confidence = (shift.abs() / self.config.reposition_threshold).min(1.0) * 0.7;
        let confidence = if raw_confidence.is_finite() {
            raw_confidence
        } else {
            0.0
        };

        Some((
            direction,
            confidence,
            serde_json::json!({
                "signal_type": "lp_repositioning",
                "shift": shift,
                "prev_ratio": prev_ratio,
                "current_ratio": cur_ratio,
            }),
        ))
    }

    /// Detect thin liquidity zones ahead vs behind.
    fn detect_density_imbalance(
        &self,
        current: &TickSnapshot,
    ) -> Option<(Direction, f64, serde_json::Value)> {
        let (ahead, behind) = directional_liquidity(
            &current.tick_data,
            current.current_tick,
            self.config.density_lookback_ticks,
        );

        if ahead <= 0.0 || behind <= 0.0 {
            return None;
        }

        let ratio = ahead / behind;
        let inv_ratio = behind / ahead;

        if ratio > self.config.imbalance_threshold {
            // Thick ahead, thin behind — price supported, bullish
            let confidence = ((ratio - self.config.imbalance_threshold)
                / self.config.imbalance_threshold)
                .min(1.0)
                * 0.5;
            return Some((
                Direction::Buy,
                confidence,
                serde_json::json!({
                    "signal_type": "density_imbalance",
                    "ahead": ahead,
                    "behind": behind,
                    "ratio": ratio,
                }),
            ));
        }

        if inv_ratio > self.config.imbalance_threshold {
            // Thin ahead, thick behind — LPs positioned for downside, bearish structure
            let confidence = ((inv_ratio - self.config.imbalance_threshold)
                / self.config.imbalance_threshold)
                .min(1.0)
                * 0.5;
            return Some((
                Direction::Sell,
                confidence,
                serde_json::json!({
                    "signal_type": "thin_liquidity_ahead",
                    "ahead": ahead,
                    "behind": behind,
                    "inv_ratio": inv_ratio,
                }),
            ));
        }

        None
    }
}

/// Create an AmmStateFactor from JSON parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn factor_core::AlphaFactor>> {
    let cfg: AmmStateConfig = serde_json::from_value(params.clone()).unwrap_or_default();
    Some(Box::new(AmmStateFactor::new(cfg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pool_input(token: &str, tick_data: Vec<(i32, f64)>, current_tick: i32) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::DepthUpdate,
            token_mint: token.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "tick_data": tick_data,
                "current_tick": current_tick,
            }),
            chain: None,
        }
    }

    #[test]
    fn test_no_signal_on_first_update() {
        let mut factor = AmmStateFactor::new(AmmStateConfig::default());
        let input = make_pool_input(
            "SOL",
            vec![(98, 100.0), (99, 200.0), (100, 300.0), (101, 400.0)],
            100,
        );
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_repositioning_detection() {
        let mut factor = AmmStateFactor::new(AmmStateConfig {
            reposition_threshold: 0.1,
            density_lookback_ticks: 50,
            imbalance_threshold: 10.0, // high to avoid density signal
            ..Default::default()
        });

        // First snapshot: equal liquidity
        let input1 = make_pool_input(
            "SOL",
            vec![
                (50, 100.0),
                (75, 100.0),
                (100, 100.0),
                (125, 100.0),
                (150, 100.0),
            ],
            100,
        );
        factor.process(&input1);

        // Second snapshot: LPs moved liquidity upward
        let input2 = make_pool_input(
            "SOL",
            vec![
                (50, 10.0),
                (75, 10.0),
                (100, 100.0),
                (125, 500.0),
                (150, 500.0),
            ],
            100,
        );
        let signal = factor.process(&input2);
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert!(matches!(s.direction, Direction::Buy));
    }

    #[test]
    fn test_warmup() {
        let mut factor = AmmStateFactor::new(AmmStateConfig::default());
        assert!(!factor.warmup_complete());
        let input = make_pool_input("SOL", vec![(100, 100.0)], 100);
        factor.process(&input);
        factor.process(&input);
        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_reset() {
        let mut factor = AmmStateFactor::new(AmmStateConfig::default());
        let input = make_pool_input("SOL", vec![(100, 100.0)], 100);
        factor.process(&input);
        factor.process(&input);
        assert!(factor.warmup_complete());
        factor.reset();
        assert!(!factor.warmup_complete());
    }

    #[test]
    fn test_no_signal_on_stable_distribution() {
        let mut factor = AmmStateFactor::new(AmmStateConfig::default());
        let ticks = vec![
            (80, 100.0),
            (90, 100.0),
            (100, 100.0),
            (110, 100.0),
            (120, 100.0),
        ];
        let input = make_pool_input("SOL", ticks.clone(), 100);
        factor.process(&input);
        // Same distribution again
        let signal = factor.process(&input);
        assert!(signal.is_none());
    }
}
