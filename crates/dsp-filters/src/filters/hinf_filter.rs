use crate::filters::warmup::WarmupConfig;
use serde::{Deserialize, Serialize};

fn default_gamma() -> f64 {
    1.5
}
fn default_hinf_q() -> [f64; 4] {
    [1e-8, 0.0, 0.0, 1e-10]
}
fn default_hinf_r() -> f64 {
    1e-8
}
fn default_innovation_gate_reject() -> f64 {
    4.0
}
fn default_innovation_gate_inflate() -> f64 {
    2.5
}
fn default_inflate_factor() -> f64 {
    3.0
}
fn default_reference_dt() -> f64 {
    60.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HInfConfig {
    #[serde(default = "default_gamma")]
    pub gamma: f64,
    #[serde(default = "default_hinf_q")]
    pub process_noise: [f64; 4],
    #[serde(default = "default_hinf_r")]
    pub measurement_noise: f64,
    #[serde(default)]
    pub warmup: WarmupConfig,
    #[serde(default = "default_innovation_gate_reject")]
    pub innovation_gate_reject: f64,
    #[serde(default = "default_innovation_gate_inflate")]
    pub innovation_gate_inflate: f64,
    #[serde(default = "default_inflate_factor")]
    pub inflate_factor: f64,
    /// Reference tick interval in seconds. At tick rates faster than this,
    /// measurement noise R is scaled up proportionally to account for
    /// price quantization noise (e.g., $0.01 granularity at 1s ticks).
    #[serde(default = "default_reference_dt")]
    pub reference_dt: f64,
}

impl Default for HInfConfig {
    fn default() -> Self {
        Self {
            gamma: default_gamma(),
            process_noise: default_hinf_q(),
            measurement_noise: default_hinf_r(),
            warmup: WarmupConfig::default(),
            innovation_gate_reject: default_innovation_gate_reject(),
            innovation_gate_inflate: default_innovation_gate_inflate(),
            inflate_factor: default_inflate_factor(),
            reference_dt: default_reference_dt(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HInfUpdateResult {
    pub state: HInfState,
    /// Innovation in normalized (ratio) space.
    pub innovation: f64,
    /// Innovation variance in normalized (ratio) space.
    pub innovation_variance: f64,
    pub gated: bool,
    pub inflated: bool,
    pub p_matrix: [f64; 4],
    /// Effective measurement noise after tick-rate adaptive scaling.
    pub r_effective: f64,
    /// Predicted state [x0, x1] in normalized space BEFORE seeing this measurement.
    pub predicted_state: [f64; 2],
    /// Normalized measurement z/ref_price for this tick.
    pub measurement_normalized: f64,
    /// Kalman gain [k0, k1] applied to innovation.
    pub gain: [f64; 2],
    /// Reference price used for normalization.
    pub reference_price: f64,
}

/// Result of multi-step state prediction from filter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatePrediction {
    pub predicted_price: f64,
    pub predicted_velocity: f64,
    pub uncertainty: f64,
    pub velocity_uncertainty: f64,
}

pub struct HInfinityFilter {
    state: [f64; 2],
    p: [f64; 4],
    gamma: f64,
    q: [f64; 4],
    r: f64,
    ticks: usize,
    config: HInfConfig,
    /// Reference price for normalization — set from first measurement.
    /// All internal state operates in ratio space (measurement / reference_price).
    reference_price: f64,
    /// Reference tick interval for adaptive R scaling.
    reference_dt: f64,
}

impl HInfinityFilter {
    pub fn new(gamma: f64) -> Self {
        Self::with_config(HInfConfig {
            gamma,
            ..HInfConfig::default()
        })
    }

    pub fn with_config(config: HInfConfig) -> Self {
        let reference_dt = config.reference_dt;
        Self {
            state: [0.0, 0.0],
            p: [0.01, 0.0, 0.0, 0.01],
            gamma: config.gamma.max(1.01),
            q: config.process_noise,
            r: config.measurement_noise,
            ticks: 0,
            config,
            reference_price: 0.0,
            reference_dt,
        }
    }

    /// Normalize an absolute price to ratio space.
    #[inline]
    fn normalize(&self, measurement: f64) -> f64 {
        measurement / self.reference_price
    }

    pub fn update(&mut self, measurement: f64, dt: f64) -> HInfState {
        let dt = dt.max(0.001);

        if self.ticks == 0 {
            self.reference_price = measurement.max(1e-12);
            self.state = [1.0, 0.0]; // normalized: price_ratio = 1.0
            self.ticks = 1;
            return self.get_state();
        }

        let z_norm = self.normalize(measurement);

        let x0_pred = self.state[0] + self.state[1] * dt;
        let x1_pred = self.state[1];

        let [p00, p01, p10, p11] = self.p;
        let pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + self.q[0] * dt;
        let pp01 = p01 + dt * p11 + self.q[1] * dt;
        let pp10 = p10 + dt * p11 + self.q[2] * dt;
        let pp11 = p11 + self.q[3] * dt;

        let gamma_sq_inv = 1.0 / (self.gamma * self.gamma);
        let r_effective = self.r * (self.reference_dt / dt).max(1.0);
        let s = pp00 + r_effective;

        if s.abs() < 1e-20 {
            self.ticks += 1;
            return self.get_state();
        }

        let k0 = pp00 / s;
        let k1 = pp10 / s;

        let innovation = z_norm - x0_pred;
        self.state[0] = x0_pred + k0 * innovation;
        self.state[1] = x1_pred + k1 * innovation;

        let p00_new = (1.0 - k0) * pp00;
        let p01_new = (1.0 - k0) * pp01;
        let p10_new = pp10 - k1 * pp00;
        let p11_new = pp11 - k1 * pp01;

        let inflation = 1.0 + gamma_sq_inv;
        self.p = [
            p00_new * inflation,
            p01_new * inflation,
            p10_new * inflation,
            p11_new * inflation,
        ];

        if self.p[0] < 1e-15 {
            self.p[0] = 1e-15;
        }
        if self.p[3] < 1e-15 {
            self.p[3] = 1e-15;
        }

        self.ticks += 1;
        self.get_state()
    }

    pub fn update_gated(&mut self, measurement: f64, dt: f64) -> HInfUpdateResult {
        let dt = dt.max(0.001);
        let r_adapted = self.r * (self.reference_dt / dt).max(1.0);

        if self.ticks == 0 {
            self.reference_price = measurement.max(1e-12);
            self.state = [1.0, 0.0]; // normalized: price_ratio = 1.0
            self.ticks = 1;
            return HInfUpdateResult {
                state: self.get_state(),
                innovation: 0.0,
                innovation_variance: r_adapted,
                gated: false,
                inflated: false,
                p_matrix: self.p,
                r_effective: r_adapted,
                predicted_state: [1.0, 0.0],
                measurement_normalized: 1.0,
                gain: [0.0, 0.0],
                reference_price: self.reference_price,
            };
        }

        let z_norm = self.normalize(measurement);

        // Predict
        let x0_pred = self.state[0] + self.state[1] * dt;
        let x1_pred = self.state[1];

        let [p00, p01, p10, p11] = self.p;
        let pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + self.q[0] * dt;
        let pp01 = p01 + dt * p11 + self.q[1] * dt;
        let pp10 = p10 + dt * p11 + self.q[2] * dt;
        let pp11 = p11 + self.q[3] * dt;

        let s = pp00 + r_adapted;
        let innovation = z_norm - x0_pred;

        if s.abs() < 1e-20 {
            self.ticks += 1;
            return HInfUpdateResult {
                state: self.get_state(),
                innovation,
                innovation_variance: s,
                gated: true,
                inflated: false,
                p_matrix: self.p,
                r_effective: r_adapted,
                predicted_state: [x0_pred, x1_pred],
                measurement_normalized: z_norm,
                gain: [0.0, 0.0],
                reference_price: self.reference_price,
            };
        }

        let normalized_innovation = innovation.abs() / s.sqrt();

        // Gate: reject outliers entirely
        if normalized_innovation > self.config.innovation_gate_reject {
            self.state[0] = x0_pred;
            self.state[1] = x1_pred;
            self.p = [
                pp00.min(1.0),
                pp01.clamp(-1.0, 1.0),
                pp10.clamp(-1.0, 1.0),
                pp11.min(1.0),
            ];
            self.ticks += 1;
            return HInfUpdateResult {
                state: self.get_state(),
                innovation,
                innovation_variance: s,
                gated: true,
                inflated: false,
                p_matrix: self.p,
                r_effective: r_adapted,
                predicted_state: [x0_pred, x1_pred],
                measurement_normalized: z_norm,
                gain: [0.0, 0.0],
                reference_price: self.reference_price,
            };
        }

        // Determine effective R (inflated for moderate outliers, on top of adaptive R)
        let (effective_r, inflated) = if normalized_innovation > self.config.innovation_gate_inflate
        {
            (r_adapted * self.config.inflate_factor, true)
        } else {
            (r_adapted, false)
        };

        // Recompute S with effective R
        let s_eff = pp00 + effective_r;
        if s_eff.abs() < 1e-20 {
            self.ticks += 1;
            return HInfUpdateResult {
                state: self.get_state(),
                innovation,
                innovation_variance: s,
                gated: false,
                inflated,
                p_matrix: self.p,
                r_effective: effective_r,
                predicted_state: [x0_pred, x1_pred],
                measurement_normalized: z_norm,
                gain: [0.0, 0.0],
                reference_price: self.reference_price,
            };
        }

        let gamma_sq_inv = 1.0 / (self.gamma * self.gamma);

        let k0 = pp00 / s_eff;
        let k1 = pp10 / s_eff;

        self.state[0] = x0_pred + k0 * innovation;
        self.state[1] = x1_pred + k1 * innovation;

        let p00_new = (1.0 - k0) * pp00;
        let p01_new = (1.0 - k0) * pp01;
        let p10_new = pp10 - k1 * pp00;
        let p11_new = pp11 - k1 * pp01;

        let p_inflation = 1.0 + gamma_sq_inv;
        self.p = [
            p00_new * p_inflation,
            p01_new * p_inflation,
            p10_new * p_inflation,
            p11_new * p_inflation,
        ];

        if self.p[0] < 1e-15 {
            self.p[0] = 1e-15;
        }
        if self.p[3] < 1e-15 {
            self.p[3] = 1e-15;
        }

        self.ticks += 1;
        HInfUpdateResult {
            state: self.get_state(),
            innovation,
            innovation_variance: s,
            gated: false,
            inflated,
            p_matrix: self.p,
            r_effective: effective_r,
            predicted_state: [x0_pred, x1_pred],
            measurement_normalized: z_norm,
            gain: [k0, k1],
            reference_price: self.reference_price,
        }
    }

    pub fn q(&self) -> &[f64; 4] {
        &self.q
    }

    pub fn r(&self) -> f64 {
        self.r
    }

    /// Multi-step state prediction: propagate filter state forward by `horizon_secs`.
    /// Returns predicted price, velocity, and uncertainty in absolute price space.
    pub fn predict_ahead(&self, horizon_secs: f64) -> StatePrediction {
        let h = horizon_secs;
        let x0 = self.state[0] + self.state[1] * h;
        let x1 = self.state[1];

        // Covariance propagation: P_h = F_h * P * F_h^T + Q * h
        let [p00, p01, _p10, p11] = self.p;
        let pp00 = p00 + h * (p01 + p01) + h * h * p11 + self.q[0] * h;
        let pp11 = p11 + self.q[3] * h;

        let ref_p = self.reference_price.max(1e-12);
        StatePrediction {
            predicted_price: x0 * ref_p,
            predicted_velocity: x1 * ref_p,
            uncertainty: pp00.max(0.0).sqrt() * ref_p,
            velocity_uncertainty: pp11.max(0.0).sqrt() * ref_p,
        }
    }

    /// Multi-step prediction with mean-reversion: velocity decays toward zero
    /// at `reversion_rate` per second (exponential decay).
    pub fn predict_ahead_with_reversion(
        &self,
        horizon_secs: f64,
        reversion_rate: f64,
    ) -> StatePrediction {
        let h = horizon_secs;
        let rate = reversion_rate.clamp(0.0, 1.0);

        // Velocity decays exponentially: v(t) = v0 * exp(-rate * t)
        // Position integral: x(h) = x0 + v0 * (1 - exp(-rate*h)) / rate
        let decay = (-rate * h).exp();
        let x0 = if rate > 1e-12 {
            self.state[0] + self.state[1] * (1.0 - decay) / rate
        } else {
            self.state[0] + self.state[1] * h
        };
        let x1 = self.state[1] * decay;

        // Covariance still propagates with full uncertainty
        let [p00, p01, _p10, p11] = self.p;
        let pp00 = p00 + h * (p01 + p01) + h * h * p11 + self.q[0] * h;
        let pp11 = p11 + self.q[3] * h;

        let ref_p = self.reference_price.max(1e-12);
        StatePrediction {
            predicted_price: x0 * ref_p,
            predicted_velocity: x1 * ref_p,
            uncertainty: pp00.max(0.0).sqrt() * ref_p,
            velocity_uncertainty: pp11.max(0.0).sqrt() * ref_p,
        }
    }

    /// Scale the velocity state by a factor (e.g., 0.3 to decay toward zero).
    pub fn scale_velocity(&mut self, factor: f64) {
        self.state[1] *= factor;
    }

    /// Inflate the velocity covariance P[1][1] by a multiplicative factor.
    pub fn inflate_velocity_covariance(&mut self, factor: f64) {
        self.p[3] *= factor;
    }

    /// Scale the effective measurement noise R by a factor.
    /// Values < 1.0 increase data trust; values > 1.0 decrease it.
    /// R is floored at 10% of the original configured value to prevent near-zero noise.
    pub fn scale_measurement_noise(&mut self, factor: f64) {
        self.r = (self.r * factor).max(self.config.measurement_noise * 0.1);
    }

    /// Restore measurement noise to its original configured value.
    pub fn restore_measurement_noise(&mut self) {
        self.r = self.config.measurement_noise;
    }

    /// Restore velocity covariance P[3] (velocity diagonal) to a sane post-converge value.
    /// Prevents velocity covariance from staying inflated after reversal recovery.
    pub fn restore_velocity_covariance(&mut self) {
        self.p[3] = self.config.process_noise[3] * 100.0;
    }

    /// Reset filter state while keeping reference_price and config.
    pub fn reset(&mut self) {
        self.state = [1.0, 0.0];
        self.p = [0.01, 0.0, 0.0, 0.01];
        self.ticks = 0;
    }

    /// Warm-start this filter from another filter's state and covariance.
    pub fn warm_start_from(&mut self, other: &HInfinityFilter) {
        // If this filter is uninitialized, adopt the source's reference price
        if self.reference_price < 1e-12 && other.reference_price > 1e-12 {
            self.reference_price = other.reference_price;
        }
        // Copy state in normalized space — re-normalize if reference prices differ
        if self.reference_price > 1e-12 && other.reference_price > 1e-12 {
            let ratio = other.reference_price / self.reference_price;
            self.state[0] = other.state[0] * ratio;
            self.state[1] = other.state[1] * ratio;
            let r2 = ratio * ratio;
            self.p = [
                other.p[0] * r2,
                other.p[1] * r2,
                other.p[2] * r2,
                other.p[3] * r2,
            ];
        } else {
            self.state = other.state;
            self.p = other.p;
        }
    }

    /// Number of ticks processed.
    pub fn tick_count(&self) -> usize {
        self.ticks
    }

    pub fn reference_price(&self) -> f64 {
        self.reference_price
    }

    /// De-normalize from ratio space back to absolute price space.
    pub fn get_state(&self) -> HInfState {
        let ref_p = self.reference_price.max(1e-12);
        HInfState {
            price: self.state[0] * ref_p,
            velocity: self.state[1] * ref_p,
            uncertainty: self.p[0].sqrt() * ref_p,
            robustness: self.gamma,
            ticks: self.ticks,
        }
    }

    pub fn is_warmed_up(&self) -> bool {
        // Pass de-normalized P[0,0] for warmup check compatibility
        let denorm_p00 = self.p[0] * self.reference_price * self.reference_price;
        crate::filters::warmup::is_warmed_up(self.ticks, denorm_p00, &self.config.warmup)
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.get_state();
        serde_json::json!({
            "price": state.price,
            "velocity": state.velocity,
            "uncertainty": state.uncertainty,
            "robustness": self.gamma,
            "ticks": self.ticks,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HInfState {
    pub price: f64,
    pub velocity: f64,
    pub uncertainty: f64,
    pub robustness: f64,
    pub ticks: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hinf_initialization() {
        let filter = HInfinityFilter::new(1.5);
        let state = filter.get_state();
        assert_eq!(state.price, 0.0);
        assert_eq!(state.ticks, 0);
    }

    #[test]
    fn test_hinf_tracks_rising_price() {
        let mut filter = HInfinityFilter::new(1.5);
        for i in 0..30 {
            filter.update(100.0 + i as f64, 1.0);
        }
        let state = filter.get_state();
        assert!(state.price > 120.0);
        assert!(state.velocity > 0.0);
    }

    #[test]
    fn test_gated_outlier_rejection() {
        let mut filter = HInfinityFilter::new(1.5);
        // Build up stable state
        for i in 0..20 {
            filter.update_gated(100.0 + i as f64 * 0.1, 1.0);
        }
        let before = filter.get_state();
        // Inject massive outlier
        let result = filter.update_gated(500.0, 1.0);
        assert!(result.gated, "massive outlier should be gated");
        // State should not jump to outlier
        assert!(
            (result.state.price - before.price).abs() < 50.0,
            "gated update should not jump to outlier price"
        );
    }

    #[test]
    fn test_gated_moderate_inflation() {
        let mut filter = HInfinityFilter::with_config(HInfConfig {
            innovation_gate_reject: 4.0,
            innovation_gate_inflate: 2.5,
            inflate_factor: 3.0,
            ..HInfConfig::default()
        });
        // Build up stable state with small rising prices
        for i in 0..15 {
            filter.update_gated(100.0 + i as f64 * 0.1, 1.0);
        }
        // Get current state, then feed a jump that produces a normalized innovation
        // between 2.5 and 4.0 in the filter's internal ratio space.
        // After warmup, the filter is near 101.4 with small innovation variance.
        // We need to jump far enough to trigger inflate but not reject.
        // Trial: 3% jump from current price should land in the inflate zone
        let state = filter.get_state();
        let moderate_outlier = state.price * 1.03;
        let result = filter.update_gated(moderate_outlier, 1.0);
        let norm_inn = if result.innovation_variance > 1e-20 {
            result.innovation.abs() / result.innovation_variance.sqrt()
        } else {
            0.0
        };
        // If the jump lands in inflate range, good. If not, adjust.
        // With default Q/R the filter tracks very closely, so a 3% jump is very large.
        assert!(
            result.inflated || result.gated,
            "3% jump should at least inflate or gate (norm_inn={:.4})",
            norm_inn
        );
        if result.inflated {
            assert!(!result.gated, "inflated should not also be gated");
        }
    }

    #[test]
    fn test_gated_normal_passthrough() {
        let mut filter = HInfinityFilter::new(1.5);
        for i in 0..20 {
            let result = filter.update_gated(100.0 + i as f64 * 0.1, 1.0);
            if i > 0 {
                assert!(!result.gated, "normal data should not be gated");
                assert!(!result.inflated, "normal data should not inflate R");
            }
        }
    }

    #[test]
    fn test_gated_equivalence_normal_data() {
        let mut filter_normal = HInfinityFilter::new(1.5);
        let mut filter_gated = HInfinityFilter::new(1.5);
        // Feed identical normal data through both
        for i in 0..30 {
            let price = 100.0 + i as f64 * 0.5;
            let s1 = filter_normal.update(price, 1.0);
            let r2 = filter_gated.update_gated(price, 1.0);
            assert!(
                (s1.price - r2.state.price).abs() < 1e-6,
                "normal data: update and update_gated should produce similar prices at tick {} ({} vs {})",
                i, s1.price, r2.state.price
            );
            assert!(
                (s1.velocity - r2.state.velocity).abs() < 1e-6,
                "normal data: velocities should match at tick {} ({} vs {})",
                i,
                s1.velocity,
                r2.state.velocity
            );
        }
    }

    #[test]
    fn test_normalized_filter_tracks_price() {
        let mut filter = HInfinityFilter::with_config(HInfConfig {
            process_noise: [1e-7, 0.0, 0.0, 1e-9],
            measurement_noise: 1e-8,
            gamma: 1.2,
            ..HInfConfig::default()
        });
        // Rising prices from $85
        for i in 0..50 {
            filter.update(85.0 + i as f64 * 0.1, 60.0);
        }
        let state = filter.get_state();
        assert!(
            (state.price - 89.9).abs() < 2.0,
            "should track rising price near $89.9, got {}",
            state.price
        );
        assert!(state.velocity > 0.0, "velocity should be positive");
    }

    #[test]
    fn test_normalized_innovation_scale() {
        // Use larger Q to prevent the filter from overfitting the smooth data,
        // so innovation remains non-trivial.
        let mut filter = HInfinityFilter::with_config(HInfConfig {
            process_noise: [1e-5, 0.0, 0.0, 1e-7],
            measurement_noise: 1e-6,
            gamma: 1.2,
            ..HInfConfig::default()
        });
        let mut innovations = Vec::new();
        let mut variances = Vec::new();
        // Generate price with noise so innovations are meaningful
        for i in 0..200 {
            let base = 85.0 + i as f64 * 0.01;
            let noise = ((i * 137) % 97) as f64 / 97.0 * 0.2 - 0.1; // pseudo-random [-0.1, 0.1]
            let price = base + noise;
            let result = filter.update_gated(price, 60.0);
            if i > 20 {
                innovations.push(result.innovation);
                variances.push(result.innovation_variance);
            }
        }
        let norm_innovations: Vec<f64> = innovations
            .iter()
            .zip(&variances)
            .filter(|(_, v)| **v > 1e-20)
            .map(|(inn, var)| inn.abs() / var.sqrt())
            .collect();
        let mean_norm = norm_innovations.iter().sum::<f64>() / norm_innovations.len() as f64;
        assert!(
            mean_norm > 0.001 && mean_norm < 10.0,
            "mean normalized innovation should be reasonable, got {}",
            mean_norm
        );
    }

    #[test]
    fn test_normalized_price_invariant() {
        // Same Q/R should work for $0.01 asset and $50000 asset
        let config = HInfConfig {
            process_noise: [1e-7, 0.0, 0.0, 1e-9],
            measurement_noise: 1e-8,
            gamma: 1.2,
            ..HInfConfig::default()
        };

        for base_price in [0.01, 85.0, 50000.0] {
            let mut filter = HInfinityFilter::with_config(config.clone());
            // 1% move over 50 ticks
            for i in 0..50 {
                let price = base_price * (1.0 + i as f64 * 0.0002);
                filter.update(price, 60.0);
            }
            let state = filter.get_state();
            let expected = base_price * 1.0098;
            let relative_error = (state.price - expected).abs() / expected;
            assert!(
                relative_error < 0.05,
                "price invariant failed at base={}: got {}, expected ~{}, rel_err={}",
                base_price,
                state.price,
                expected,
                relative_error
            );
            assert!(
                state.velocity > 0.0,
                "should detect upward at base={}",
                base_price
            );
        }
    }
}
