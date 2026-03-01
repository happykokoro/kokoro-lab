use crate::filters::hinf_filter::{HInfConfig, HInfinityFilter};
use serde::{Deserialize, Serialize};

fn default_bias_strength() -> f64 {
    0.6
}
fn default_max_extrapolation_secs() -> f64 {
    120.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrecisionFilterConfig {
    #[serde(default)]
    pub hinf: HInfConfig,
    #[serde(default = "default_bias_strength")]
    pub bias_strength: f64,
    #[serde(default = "default_max_extrapolation_secs")]
    pub max_extrapolation_secs: f64,
}

impl Default for PrecisionFilterConfig {
    fn default() -> Self {
        Self {
            hinf: HInfConfig {
                gamma: 1.2,
                process_noise: [0.005, 0.0, 0.0, 0.0005],
                ..HInfConfig::default()
            },
            bias_strength: default_bias_strength(),
            max_extrapolation_secs: default_max_extrapolation_secs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrecisionOutput {
    pub filtered_price: f64,
    pub velocity: f64,
    pub conditioned_velocity: f64,
    pub uncertainty: f64,
}

pub struct PrecisionFilter {
    hinf: HInfinityFilter,
    bias_strength: f64,
    max_extrapolation_secs: f64,
    ticks: usize,
}

impl Default for PrecisionFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl PrecisionFilter {
    pub fn new() -> Self {
        Self::with_config(PrecisionFilterConfig::default())
    }

    pub fn with_config(config: PrecisionFilterConfig) -> Self {
        Self {
            hinf: HInfinityFilter::with_config(config.hinf),
            bias_strength: config.bias_strength.clamp(0.0, 1.0),
            max_extrapolation_secs: config.max_extrapolation_secs.max(1.0),
            ticks: 0,
        }
    }

    pub fn update(&mut self, price: f64, dt: f64, trend_direction: f64) -> PrecisionOutput {
        let hinf_state = self.hinf.update(price, dt);
        self.ticks += 1;

        // Direction bias: attenuate velocity when it opposes trend direction.
        // This post-processes the output without modifying internal H-inf state,
        // preserving the minimax guarantee.
        let conditioned_velocity = if trend_direction.abs() > 0.5 {
            let agrees = (hinf_state.velocity > 0.0 && trend_direction > 0.0)
                || (hinf_state.velocity < 0.0 && trend_direction < 0.0);
            if agrees {
                hinf_state.velocity
            } else {
                hinf_state.velocity * (1.0 - self.bias_strength)
            }
        } else {
            // Trend direction ambiguous — use raw velocity
            hinf_state.velocity
        };

        PrecisionOutput {
            filtered_price: hinf_state.price,
            velocity: hinf_state.velocity,
            conditioned_velocity,
            uncertainty: hinf_state.uncertainty,
        }
    }

    /// Predict price at a given horizon (seconds), clamped at max_extrapolation_secs.
    /// Beyond the clamp, the predicted price holds flat.
    pub fn predict_price(
        &self,
        base_price: f64,
        conditioned_velocity: f64,
        horizon_secs: f64,
    ) -> f64 {
        let effective_horizon = horizon_secs.min(self.max_extrapolation_secs);
        let pred = base_price + conditioned_velocity * effective_horizon;
        if pred <= 0.0 {
            base_price * 0.01 // floor: never predict negative/zero
        } else {
            pred
        }
    }

    pub fn is_warmed_up(&self) -> bool {
        self.hinf.is_warmed_up()
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let hinf_snap = self.hinf.snapshot();
        serde_json::json!({
            "hinf": hinf_snap,
            "bias_strength": self.bias_strength,
            "max_extrapolation_secs": self.max_extrapolation_secs,
            "ticks": self.ticks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tracks_price() {
        let mut pf = PrecisionFilter::new();
        for i in 0..20 {
            pf.update(100.0 + i as f64, 1.0, 1.0);
        }
        let output = pf.update(120.0, 1.0, 1.0);
        assert!(output.filtered_price > 110.0, "should track rising price");
        assert!(output.velocity > 0.0);
    }

    #[test]
    fn test_direction_bias_attenuates_opposing_velocity() {
        let mut pf = PrecisionFilter::new();
        // Build up positive velocity
        for i in 0..20 {
            pf.update(100.0 + i as f64 * 0.5, 1.0, 1.0);
        }
        // Now tell it trend is down — should attenuate positive velocity
        let output = pf.update(110.0, 1.0, -1.0);
        assert!(
            output.conditioned_velocity.abs() < output.velocity.abs(),
            "opposing trend should attenuate velocity"
        );
    }

    #[test]
    fn test_direction_bias_preserves_agreeing_velocity() {
        let mut pf = PrecisionFilter::new();
        for i in 0..20 {
            pf.update(100.0 + i as f64 * 0.5, 1.0, 1.0);
        }
        let output = pf.update(110.0, 1.0, 1.0);
        assert!(
            (output.conditioned_velocity - output.velocity).abs() < 1e-12,
            "agreeing trend should preserve velocity"
        );
    }

    #[test]
    fn test_predict_price_clamped() {
        let pf = PrecisionFilter::new(); // max_extrapolation_secs = 120
        let base = 100.0;
        let velocity = 0.01;

        let short_pred = pf.predict_price(base, velocity, 30.0);
        let long_pred = pf.predict_price(base, velocity, 3600.0);
        let clamp_pred = pf.predict_price(base, velocity, 120.0);

        // 3600s prediction should be same as 120s (clamped)
        assert!(
            (long_pred - clamp_pred).abs() < 1e-12,
            "3600s should clamp to 120s: got {} vs {}",
            long_pred,
            clamp_pred
        );
        assert!(short_pred < clamp_pred, "30s < 120s extrapolation");
    }

    #[test]
    fn test_predict_price_never_negative() {
        let pf = PrecisionFilter::new();
        let pred = pf.predict_price(1.0, -100.0, 120.0);
        assert!(pred > 0.0, "predicted price must be positive");
    }

    #[test]
    fn test_ambiguous_trend_uses_raw_velocity() {
        let mut pf = PrecisionFilter::new();
        for i in 0..20 {
            pf.update(100.0 + i as f64 * 0.5, 1.0, 0.0);
        }
        let output = pf.update(110.0, 1.0, 0.0);
        assert!(
            (output.conditioned_velocity - output.velocity).abs() < 1e-12,
            "ambiguous trend should use raw velocity"
        );
    }

    #[test]
    fn test_snapshot() {
        let mut pf = PrecisionFilter::new();
        pf.update(100.0, 1.0, 1.0);
        let snap = pf.snapshot();
        assert!(snap.get("hinf").is_some());
        assert!(snap.get("bias_strength").is_some());
    }
}
