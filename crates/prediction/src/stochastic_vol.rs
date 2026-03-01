use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────────────────────────
//  Dual Filter: Price Kalman + Volatility Kalman
//
//  Two coupled Kalman filters:
//  - Price filter: state = [price, velocity], measurement = raw price
//  - Vol filter: state = [log_vol, vol_velocity], measurement = squared residual
//
//  The vol filter's output feeds back into the price filter's Q matrix,
//  causing confidence bounds to widen proactively when volatility accelerates.
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DualFilterConfig {
    // Price filter
    #[serde(default = "default_price_q")]
    pub price_process_noise: [f64; 2],
    #[serde(default = "default_price_r")]
    pub price_measurement_noise: f64,
    #[serde(default = "default_velocity_decay")]
    pub velocity_decay: f64,

    // Vol filter
    #[serde(default = "default_vol_q")]
    pub vol_process_noise: [f64; 2],
    #[serde(default = "default_vol_r")]
    pub vol_measurement_noise: f64,
    #[serde(default = "default_vol_mean_reversion")]
    pub vol_mean_reversion: f64,
}

fn default_price_q() -> [f64; 2] {
    [0.01, 0.001]
}
fn default_price_r() -> f64 {
    0.1
}
fn default_velocity_decay() -> f64 {
    0.98
}
fn default_vol_q() -> [f64; 2] {
    [0.1, 0.01]
}
fn default_vol_r() -> f64 {
    1.0
}
fn default_vol_mean_reversion() -> f64 {
    0.05
}

impl Default for DualFilterConfig {
    fn default() -> Self {
        Self {
            price_process_noise: default_price_q(),
            price_measurement_noise: default_price_r(),
            velocity_decay: default_velocity_decay(),
            vol_process_noise: default_vol_q(),
            vol_measurement_noise: default_vol_r(),
            vol_mean_reversion: default_vol_mean_reversion(),
        }
    }
}

#[derive(Debug, Clone)]
struct KalmanState2d {
    state: [f64; 2],
    covariance: [[f64; 2]; 2],
}

impl KalmanState2d {
    fn new(s0: f64, s1: f64) -> Self {
        Self {
            state: [s0, s1],
            covariance: [[1.0, 0.0], [0.0, 1.0]],
        }
    }
}

pub struct DualFilter {
    price_filter: KalmanState2d,
    vol_filter: KalmanState2d,
    config: DualFilterConfig,
    ticks: usize,
}

impl DualFilter {
    pub fn new(initial_price: f64, config: DualFilterConfig) -> Self {
        Self {
            price_filter: KalmanState2d::new(initial_price, 0.0),
            vol_filter: KalmanState2d::new(0.0, 0.0), // log_vol starts at 0 (vol=1.0)
            config,
            ticks: 0,
        }
    }

    pub fn update(&mut self, price: f64, dt: f64) {
        if self.ticks == 0 {
            self.price_filter.state = [price, 0.0];
            self.ticks = 1;
            return;
        }

        let dt = dt.max(0.001);

        // 1. Price filter: predict
        let lambda = self.config.velocity_decay;
        let [pp, pv] = self.price_filter.state;
        let pred_price = pp + pv * dt;
        let pred_vel = pv * lambda;

        // Propagate covariance with vol-adaptive Q
        let vol_estimate = self.vol_filter.state[0].exp().max(0.001);
        let q0 = self.config.price_process_noise[0] * vol_estimate;
        let q1 = self.config.price_process_noise[1];

        let [[c00, c01], [c10, c11]] = self.price_filter.covariance;
        let fp00 = c00 + dt * c10 + dt * (c01 + dt * c11) + q0;
        let fp01 = (c01 + dt * c11) * lambda;
        let fp10 = (c10 + dt * c11) * lambda;
        let fp11 = c11 * lambda * lambda + q1;

        // 2. Price filter: update
        let residual = price - pred_price;
        let s = fp00 + self.config.price_measurement_noise;
        let k0 = fp00 / s.max(1e-12);
        let k1 = fp10 / s.max(1e-12);

        self.price_filter.state = [pred_price + k0 * residual, pred_vel + k1 * residual];
        self.price_filter.covariance = [
            [(1.0 - k0) * fp00, (1.0 - k0) * fp01],
            [fp10 - k1 * fp00, fp11 - k1 * fp01],
        ];

        // 3. Volatility filter: use squared residual as measurement
        let sq_residual = residual * residual;
        self.update_vol_filter(sq_residual, dt);

        self.ticks += 1;
    }

    fn update_vol_filter(&mut self, sq_residual: f64, dt: f64) {
        let mr = self.config.vol_mean_reversion;
        let [lv, vv] = self.vol_filter.state;

        // Predict: mean-reverting log-vol
        let pred_lv = lv + vv * dt - mr * lv * dt;
        let pred_vv = vv * 0.95; // decay vol-velocity

        let [[c00, c01], [c10, c11]] = self.vol_filter.covariance;
        let f00 = 1.0 - mr * dt;
        let vp00 = f00 * c00 * f00
            + dt * (c10 + c01) * f00
            + dt * dt * c11
            + self.config.vol_process_noise[0];
        let vp01 = f00 * c01 * 0.95 + dt * c11 * 0.95;
        let vp10 = 0.95 * c10 * f00 + 0.95 * dt * c11;
        let vp11 = 0.95 * c11 * 0.95 + self.config.vol_process_noise[1];

        // Observation model: log(sq_residual) ≈ log_vol + noise
        let obs = sq_residual.abs().max(1e-20).ln();
        let innovation = obs - pred_lv;
        let s = vp00 + self.config.vol_measurement_noise;
        let k0 = vp00 / s.max(1e-12);
        let k1 = vp10 / s.max(1e-12);

        self.vol_filter.state = [pred_lv + k0 * innovation, pred_vv + k1 * innovation];
        self.vol_filter.covariance = [
            [(1.0 - k0) * vp00, (1.0 - k0) * vp01],
            [vp10 - k1 * vp00, vp11 - k1 * vp01],
        ];
    }

    pub fn predicted_price(&self) -> f64 {
        self.price_filter.state[0]
    }

    pub fn velocity(&self) -> f64 {
        self.price_filter.state[1]
    }

    pub fn volatility(&self) -> f64 {
        self.vol_filter.state[0].exp()
    }

    pub fn vol_velocity(&self) -> f64 {
        self.vol_filter.state[1]
    }

    pub fn price_variance(&self) -> f64 {
        self.price_filter.covariance[0][0]
    }

    /// Forecast price at horizon, accounting for velocity decay.
    pub fn forecast(&self, horizon: f64) -> f64 {
        let [p, v] = self.price_filter.state;
        let lambda = self.config.velocity_decay;
        if (lambda - 1.0).abs() < 1e-12 {
            p + v * horizon
        } else {
            p + v * (1.0 - lambda.powf(horizon)) / (1.0 - lambda).max(1e-12)
        }
    }

    /// Volatility-adjusted confidence bounds.
    pub fn prediction_bounds(&self, horizon: f64) -> (f64, f64) {
        let pred = self.forecast(horizon);
        let vol = self.volatility();
        let base_var = self.price_filter.covariance[0][0];
        let uncertainty = (base_var * vol * horizon.sqrt()).max(0.0).sqrt() * 1.96;
        (pred - uncertainty, pred + uncertainty)
    }

    pub fn ticks(&self) -> usize {
        self.ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_dual(price: f64) -> DualFilter {
        DualFilter::new(price, DualFilterConfig::default())
    }

    #[test]
    fn test_init_state() {
        let df = default_dual(100.0);
        assert!((df.predicted_price() - 100.0).abs() < f64::EPSILON);
        assert_eq!(df.ticks(), 0);
    }

    #[test]
    fn test_first_update() {
        let mut df = default_dual(0.0);
        df.update(100.0, 1.0);
        assert!((df.predicted_price() - 100.0).abs() < f64::EPSILON);
        assert_eq!(df.ticks(), 1);
    }

    #[test]
    fn test_tracks_trend() {
        let mut df = default_dual(100.0);
        df.update(100.0, 1.0);
        for i in 1..20 {
            df.update(100.0 + i as f64, 1.0);
        }
        assert!(
            df.predicted_price() > 115.0,
            "price={} should track uptrend",
            df.predicted_price()
        );
        assert!(df.velocity() > 0.0);
    }

    #[test]
    fn test_volatility_increases_on_noisy_data() {
        let mut df = default_dual(100.0);
        df.update(100.0, 1.0);
        let initial_vol = df.volatility();

        // Feed very noisy data
        for i in 1..30 {
            let price = 100.0 + if i % 2 == 0 { 5.0 } else { -5.0 };
            df.update(price, 1.0);
        }
        assert!(
            df.volatility() > initial_vol,
            "vol={} should > initial={}",
            df.volatility(),
            initial_vol
        );
    }

    #[test]
    fn test_prediction_bounds_widen_with_horizon() {
        let mut df = default_dual(100.0);
        df.update(100.0, 1.0);
        for i in 1..10 {
            df.update(100.0 + i as f64 * 0.1, 1.0);
        }
        let (lo1, hi1) = df.prediction_bounds(1.0);
        let (lo5, hi5) = df.prediction_bounds(5.0);
        assert!(
            (hi5 - lo5) >= (hi1 - lo1),
            "5s bounds [{:.2},{:.2}] should be wider than 1s [{:.2},{:.2}]",
            lo5,
            hi5,
            lo1,
            hi1
        );
    }

    #[test]
    fn test_forecast_consistent_with_predicted_price() {
        let mut df = default_dual(100.0);
        df.update(100.0, 1.0);
        df.update(101.0, 1.0);
        // forecast(0) should roughly equal current predicted price
        let f0 = df.forecast(0.0);
        assert!((f0 - df.predicted_price()).abs() < 0.01);
    }
}
