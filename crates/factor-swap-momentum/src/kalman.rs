use factor_core::warmup::WarmupConfig;
use serde::{Deserialize, Serialize};
use tracing::debug;

// ──────────────────────────────────────────────────────────────────
//  1D Kalman Filter — tracks [price, velocity]
//
//  State space model:
//    State:       x = [price, velocity]
//    Transition:  F = [[1, dt], [0, 1]]
//    Observation: H = [[1, 0]]
//    Process noise Q, Measurement noise R
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KalmanConfig {
    pub q_price: f64,
    pub q_velocity: f64,
    pub r_measurement: f64,
    #[serde(default)]
    pub warmup: WarmupConfig,
    pub velocity_decay: f64,
}

impl Default for KalmanConfig {
    fn default() -> Self {
        Self {
            q_price: 0.001,
            q_velocity: 0.0001,
            r_measurement: 0.01,
            warmup: WarmupConfig::default(),
            velocity_decay: 0.98,
        }
    }
}

#[derive(Debug, Clone)]
pub struct KalmanState {
    pub x0: f64,
    pub x1: f64,
    pub p: [f64; 4],
    pub last_ts: f64,
    pub ticks: usize,
}

impl Default for KalmanState {
    fn default() -> Self {
        Self::new()
    }
}

impl KalmanState {
    pub fn new() -> Self {
        Self {
            x0: 0.0,
            x1: 0.0,
            p: [1000.0, 0.0, 0.0, 1000.0],
            last_ts: 0.0,
            ticks: 0,
        }
    }
}

pub fn kalman_update(
    state: &mut KalmanState,
    measurement: f64,
    timestamp_ms: f64,
    config: &KalmanConfig,
) -> (f64, f64) {
    if state.ticks == 0 {
        state.x0 = measurement;
        state.x1 = 0.0;
        state.last_ts = timestamp_ms;
        state.ticks = 1;
        return (measurement, 0.0);
    }

    let dt = (timestamp_ms - state.last_ts) / 1000.0;
    let dt = dt.max(0.001);
    state.last_ts = timestamp_ms;

    // Predict (F = [[1, dt], [0, λ]] where λ = velocity_decay)
    let lambda = config.velocity_decay;
    let x0_pred = state.x0 + state.x1 * dt;
    let x1_pred = state.x1 * lambda;

    let [p00, p01, p10, p11] = state.p;
    let pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + config.q_price;
    let pp01 = (p01 + dt * p11) * lambda;
    let pp10 = (p10 + dt * p11) * lambda;
    let pp11 = p11 * lambda * lambda + config.q_velocity;

    // Update
    let innovation = measurement - x0_pred;
    let s = pp00 + config.r_measurement;
    let k0 = pp00 / s;
    let k1 = pp10 / s;

    state.x0 = x0_pred + k0 * innovation;
    state.x1 = x1_pred + k1 * innovation;

    state.p = [
        (1.0 - k0) * pp00,
        (1.0 - k0) * pp01,
        pp10 - k1 * pp00,
        pp11 - k1 * pp01,
    ];

    state.ticks += 1;

    debug!(
        "Kalman tick={} meas={:.6} filt={:.6} vel={:.8}",
        state.ticks, measurement, state.x0, state.x1
    );

    (state.x0, state.x1)
}

// ──────────────────────────────────────────────────────────────────
//  Trend analysis from Kalman state
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TrendDirection {
    StrongUp,
    WeakUp,
    Neutral,
    WeakDown,
    StrongDown,
}

pub fn get_trend(
    velocity: f64,
    price: f64,
    neutral_threshold: f64,
    strong_threshold: f64,
) -> TrendDirection {
    // Normalize velocity by price to get percentage rate (scale-independent)
    let norm_v = if price.abs() > f64::EPSILON {
        (velocity / price).abs()
    } else {
        0.0
    };

    if norm_v < neutral_threshold {
        TrendDirection::Neutral
    } else if velocity > 0.0 {
        if norm_v > strong_threshold {
            TrendDirection::StrongUp
        } else {
            TrendDirection::WeakUp
        }
    } else if norm_v > strong_threshold {
        TrendDirection::StrongDown
    } else {
        TrendDirection::WeakDown
    }
}

pub fn get_confidence(state: &KalmanState, config: &KalmanConfig) -> f64 {
    if !factor_core::warmup::is_warmed_up(state.ticks, state.p[0].abs(), &config.warmup) {
        return 0.0;
    }

    let price_var = state.p[0].abs();
    let base_confidence = 1.0 - (price_var / (price_var + 1.0));
    let ticks_past_warmup = state.ticks.saturating_sub(config.warmup.min_observations);
    let maturity = (ticks_past_warmup as f64 / 20.0).min(1.0);

    (base_confidence * 0.7 + maturity * 0.3).clamp(0.0, 1.0)
}

pub fn get_momentum(velocity: f64) -> f64 {
    (velocity * 200.0).tanh()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_cfg() -> KalmanConfig {
        KalmanConfig::default()
    }

    #[test]
    fn test_kalman_first_observation_initializes_state() {
        let mut state = KalmanState::new();
        let cfg = default_cfg();

        let (price, vel) = kalman_update(&mut state, 100.0, 1000.0, &cfg);

        assert_eq!(price, 100.0);
        assert_eq!(vel, 0.0);
        assert_eq!(state.ticks, 1);
        assert_eq!(state.last_ts, 1000.0);
    }

    #[test]
    fn test_kalman_tracks_rising_price() {
        let mut state = KalmanState::new();
        let cfg = default_cfg();

        for i in 0..20 {
            let price = 100.0 + i as f64;
            let ts = 1000.0 + (i as f64) * 1000.0;
            kalman_update(&mut state, price, ts, &cfg);
        }

        assert!(
            (state.x0 - 119.0).abs() < 2.0,
            "filtered price={}",
            state.x0
        );
        assert!(state.x1 > 0.0);
    }

    #[test]
    fn test_kalman_confidence_zero_before_warmup() {
        let mut state = KalmanState::new();
        let cfg = KalmanConfig {
            warmup: WarmupConfig {
                min_observations: 5,
                covariance_threshold: 1000.0, // high threshold so ticks is the gating factor
            },
            ..default_cfg()
        };

        for i in 0..3 {
            kalman_update(&mut state, 100.0, 1000.0 + (i as f64) * 1000.0, &cfg);
        }

        let conf = get_confidence(&state, &cfg);
        assert_eq!(conf, 0.0);
    }

    #[test]
    fn test_kalman_confidence_positive_after_warmup() {
        let mut state = KalmanState::new();
        let cfg = KalmanConfig {
            warmup: WarmupConfig {
                min_observations: 5,
                covariance_threshold: 1000.0,
            },
            ..default_cfg()
        };

        for i in 0..10 {
            kalman_update(&mut state, 100.0, 1000.0 + (i as f64) * 1000.0, &cfg);
        }

        let conf = get_confidence(&state, &cfg);
        assert!(conf > 0.0);
        assert!(conf <= 1.0);
    }

    #[test]
    fn test_get_momentum_bounds() {
        assert!(get_momentum(0.0) == 0.0);
        assert!(get_momentum(1.0) > 0.99);
        assert!(get_momentum(-1.0) < -0.99);
    }

    #[test]
    fn test_get_trend_normalized_across_price_scales() {
        let neutral = 0.0001;
        let strong = 0.005;

        // Same 1% velocity rate on a $150 token and a $0.001 token
        let sol_vel = 1.5; // 1.5 $/s on $150 = 1%/s
        let meme_vel = 0.00001; // on $0.001 = 1%/s

        let sol_trend = get_trend(sol_vel, 150.0, neutral, strong);
        let meme_trend = get_trend(meme_vel, 0.001, neutral, strong);

        assert!(matches!(sol_trend, TrendDirection::StrongUp));
        assert!(matches!(meme_trend, TrendDirection::StrongUp));
    }

    #[test]
    fn test_get_trend_directions_normalized() {
        let neutral = 0.0001;
        let strong = 0.005;
        let price = 100.0;

        assert!(matches!(
            get_trend(1.0, price, neutral, strong),
            TrendDirection::StrongUp
        )); // 1%/s
        assert!(matches!(
            get_trend(0.005, price, neutral, strong),
            TrendDirection::Neutral
        )); // 0.005%/s
        assert!(matches!(
            get_trend(-1.0, price, neutral, strong),
            TrendDirection::StrongDown
        ));
    }

    #[test]
    fn test_velocity_decays_without_confirming_observations() {
        let mut state = KalmanState::new();
        let cfg = KalmanConfig {
            velocity_decay: 0.9,
            ..default_cfg()
        };

        // Build up velocity with rising prices
        for i in 0..10 {
            let price = 100.0 + i as f64;
            let ts = 1000.0 + (i as f64) * 1000.0;
            kalman_update(&mut state, price, ts, &cfg);
        }

        let peak_velocity = state.x1;
        assert!(peak_velocity > 0.0);

        // Feed constant price — velocity should decay
        for i in 10..30 {
            let ts = 1000.0 + (i as f64) * 1000.0;
            kalman_update(&mut state, 109.0, ts, &cfg);
        }

        assert!(
            state.x1.abs() < peak_velocity.abs() * 0.5,
            "velocity should decay: peak={:.6} final={:.6}",
            peak_velocity,
            state.x1
        );
    }
}
