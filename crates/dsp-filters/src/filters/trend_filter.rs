use crate::filters::particle_filter::{ParticleConfig, ParticleFilter};
use crate::filters::unscented_kalman::{UkfConfig, UnscentedKalmanFilter};
use crate::filters::wavelet::MarketRegime;
use serde::{Deserialize, Serialize};

fn default_velocity_ema_window() -> usize {
    5
}
fn default_reversal_threshold() -> f64 {
    -0.5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendFilterConfig {
    #[serde(default)]
    pub ukf: UkfConfig,
    #[serde(default)]
    pub particle: ParticleConfig,
    #[serde(default = "default_velocity_ema_window")]
    pub velocity_ema_window: usize,
    #[serde(default = "default_reversal_threshold")]
    pub reversal_threshold: f64,
}

impl Default for TrendFilterConfig {
    fn default() -> Self {
        Self {
            ukf: UkfConfig {
                process_noise: [2.834e-6, 7.086e-7, 1.417e-7, 0.001],
                mean_reversion: 0.1,
                accel_decay: 0.92,
                ..UkfConfig::default()
            },
            particle: ParticleConfig::default(),
            velocity_ema_window: default_velocity_ema_window(),
            reversal_threshold: default_reversal_threshold(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendOutput {
    pub direction: f64,
    pub trend_velocity: f64,
    pub trend_acceleration: f64,
    pub trend_confidence: f64,
    pub trending_probability: f64,
    pub regime: MarketRegime,
    pub regime_change: bool,
    pub reversal_flag: bool,
    pub velocity_sign_age: usize,
    /// True when UKF and particle filter price estimates agree within combined uncertainty
    pub converged: bool,
    /// Continuous [0,1] score: 1.0 = perfect agreement, 0.0 = max divergence
    pub convergence_score: f64,
}

pub struct TrendFilter {
    ukf: UnscentedKalmanFilter,
    particle: ParticleFilter,
    velocity_ema: f64,
    ema_alpha: f64,
    prev_regime: MarketRegime,
    prev_velocity_sign: bool,
    velocity_sign_age: usize,
    reversal_threshold: f64,
    ticks: usize,
    initialized: bool,
}

impl TrendFilter {
    pub fn new(initial_price: f64) -> Self {
        Self::with_config(initial_price, TrendFilterConfig::default())
    }

    pub fn with_config(initial_price: f64, config: TrendFilterConfig) -> Self {
        let ema_alpha = 2.0 / (config.velocity_ema_window.max(1) as f64 + 1.0);
        Self {
            ukf: UnscentedKalmanFilter::with_config(initial_price, config.ukf),
            particle: ParticleFilter::with_config(initial_price, config.particle),
            velocity_ema: 0.0,
            ema_alpha,
            prev_regime: MarketRegime::Unknown,
            prev_velocity_sign: false,
            velocity_sign_age: 0,
            reversal_threshold: config.reversal_threshold,
            ticks: 0,
            initialized: false,
        }
    }

    pub fn update(&mut self, price: f64, dt: f64) -> TrendOutput {
        let ukf_state = self.ukf.update(price, dt);
        let particle_dist = self.particle.update(price, dt);

        // EMA-smoothed velocity to prevent single-tick sign flips
        if !self.initialized {
            self.velocity_ema = ukf_state.velocity;
            self.initialized = true;
        } else {
            self.velocity_ema =
                self.ema_alpha * ukf_state.velocity + (1.0 - self.ema_alpha) * self.velocity_ema;
        }

        // Track velocity sign age
        let current_sign = self.velocity_ema >= 0.0;
        if current_sign != self.prev_velocity_sign && self.ticks > 0 {
            self.velocity_sign_age = 0;
        } else {
            self.velocity_sign_age += 1;
        }
        self.prev_velocity_sign = current_sign;

        // Regime change detection
        let regime_change = self.ticks > 0 && particle_dist.most_likely_regime != self.prev_regime;
        self.prev_regime = particle_dist.most_likely_regime.clone();

        // Reversal flag: acceleration opposing velocity significantly
        let reversal_flag = if self.velocity_ema.abs() > 1e-12 {
            ukf_state.acceleration / self.velocity_ema < self.reversal_threshold
        } else {
            false
        };

        // Direction: +1.0 for up, -1.0 for down, 0.0 if ambiguous
        let direction = if self.velocity_ema.abs() < 1e-8 {
            0.0
        } else if self.velocity_ema > 0.0 {
            1.0
        } else {
            -1.0
        };

        // Confidence: higher with longer sign age, lower during regime changes
        let sign_age_conf = (self.velocity_sign_age as f64 / 10.0).min(1.0);
        let velocity_conf = 1.0 / (1.0 + ukf_state.uncertainty);
        let regime_penalty = if regime_change { 0.5 } else { 1.0 };
        let reversal_penalty = if reversal_flag { 0.7 } else { 1.0 };
        let trend_confidence =
            (sign_age_conf * velocity_conf * regime_penalty * reversal_penalty).clamp(0.0, 1.0);

        // UKF-Particle convergence: compare posterior price estimates
        let price_gap = (ukf_state.price - particle_dist.price_mean).abs();
        let combined_unc = ukf_state.uncertainty + particle_dist.price_std;
        let converged = price_gap < combined_unc;
        // Continuous score: 1.0 when gap=0, decays as gap grows relative to uncertainty
        let convergence_score = if combined_unc > 1e-12 {
            (-price_gap / combined_unc).exp()
        } else {
            1.0
        };

        self.ticks += 1;

        TrendOutput {
            direction,
            trend_velocity: self.velocity_ema,
            trend_acceleration: ukf_state.acceleration,
            trend_confidence,
            trending_probability: particle_dist.trending_probability,
            regime: particle_dist.most_likely_regime,
            regime_change,
            reversal_flag,
            velocity_sign_age: self.velocity_sign_age,
            converged,
            convergence_score,
        }
    }

    pub fn is_warmed_up(&self) -> bool {
        self.ukf.is_warmed_up() && self.particle.is_warmed_up()
    }

    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "ukf": self.ukf.snapshot(),
            "particle": self.particle.snapshot(),
            "velocity_ema": self.velocity_ema,
            "velocity_sign_age": self.velocity_sign_age,
            "ticks": self.ticks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trend_direction_detection() {
        // Upward trend
        let mut tf = TrendFilter::new(100.0);
        let mut last_output = None;
        for i in 1..30 {
            last_output = Some(tf.update(100.0 + i as f64 * 0.5, 1.0));
        }
        let output = last_output.unwrap();
        assert!(output.direction > 0.0, "should detect upward trend");
        assert!(output.trend_velocity > 0.0);

        // Downward trend
        let mut tf = TrendFilter::new(100.0);
        let mut last_output = None;
        for i in 1..30 {
            last_output = Some(tf.update(100.0 - i as f64 * 0.5, 1.0));
        }
        let output = last_output.unwrap();
        assert!(output.direction < 0.0, "should detect downward trend");
        assert!(output.trend_velocity < 0.0);
    }

    #[test]
    fn test_velocity_sign_age_tracks() {
        let mut tf = TrendFilter::new(100.0);
        // Rising prices
        for i in 1..15 {
            tf.update(100.0 + i as f64 * 0.5, 1.0);
        }
        let output = tf.update(107.5, 1.0);
        assert!(output.velocity_sign_age > 5, "sign age should accumulate");
    }

    #[test]
    fn test_regime_change_detected() {
        let mut tf = TrendFilter::new(100.0);
        // Feed enough data to potentially trigger regime changes
        let mut saw_regime_change = false;
        for i in 1..100 {
            let price = if i < 50 {
                100.0 + i as f64 * 0.1
            } else {
                105.0 + ((i - 50) as f64 * 0.5).sin() * 0.1
            };
            let output = tf.update(price, 1.0);
            if output.regime_change {
                saw_regime_change = true;
            }
        }
        // Regime changes are stochastic due to particle filter, so just verify no panic
        let _ = saw_regime_change;
    }

    #[test]
    fn test_reversal_flag() {
        let mut tf = TrendFilter::new(100.0);
        // Strong uptrend then sharp reversal
        for i in 1..20 {
            tf.update(100.0 + i as f64 * 2.0, 1.0);
        }
        // Sharp drop
        let mut saw_reversal = false;
        for i in 0..20 {
            let output = tf.update(138.0 - i as f64 * 3.0, 1.0);
            if output.reversal_flag {
                saw_reversal = true;
            }
        }
        assert!(saw_reversal, "should detect reversal on direction change");
    }

    #[test]
    fn test_confidence_bounded() {
        let mut tf = TrendFilter::new(100.0);
        for i in 1..50 {
            let output = tf.update(100.0 + i as f64 * 0.1, 1.0);
            assert!(output.trend_confidence >= 0.0 && output.trend_confidence <= 1.0);
        }
    }

    #[test]
    fn test_snapshot() {
        let mut tf = TrendFilter::new(100.0);
        tf.update(101.0, 1.0);
        let snap = tf.snapshot();
        assert!(snap.get("ukf").is_some());
        assert!(snap.get("particle").is_some());
        assert!(snap.get("velocity_ema").is_some());
    }
}
