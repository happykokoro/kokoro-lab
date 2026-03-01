use crate::filters::warmup::WarmupConfig;
use nalgebra::{Cholesky, DMatrix, DVector};
use serde::{Deserialize, Serialize};

fn default_process_noise() -> [f64; 4] {
    [1.417e-6, 1.417e-7, 1.417e-8, 1.0e-4]
}
fn default_measurement_noise() -> f64 {
    0.1
}
fn default_alpha() -> f64 {
    0.001
}
fn default_beta() -> f64 {
    2.0
}
fn default_kappa() -> f64 {
    0.0
}
fn default_mean_reversion() -> f64 {
    0.05
}
fn default_accel_decay() -> f64 {
    0.95
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UkfConfig {
    #[serde(default = "default_process_noise")]
    pub process_noise: [f64; 4],
    #[serde(default = "default_measurement_noise")]
    pub measurement_noise: f64,
    #[serde(default = "default_alpha")]
    pub alpha: f64,
    #[serde(default = "default_beta")]
    pub beta: f64,
    #[serde(default = "default_kappa")]
    pub kappa: f64,
    #[serde(default = "default_mean_reversion")]
    pub mean_reversion: f64,
    #[serde(default = "default_accel_decay")]
    pub accel_decay: f64,
    #[serde(default)]
    pub warmup: WarmupConfig,
}

impl Default for UkfConfig {
    fn default() -> Self {
        Self {
            process_noise: default_process_noise(),
            measurement_noise: default_measurement_noise(),
            alpha: default_alpha(),
            beta: default_beta(),
            kappa: default_kappa(),
            mean_reversion: default_mean_reversion(),
            accel_decay: default_accel_decay(),
            warmup: WarmupConfig::default(),
        }
    }
}

pub struct UnscentedKalmanFilter {
    state_dim: usize,
    state: DVector<f64>,
    covariance: DMatrix<f64>,
    alpha: f64,
    beta: f64,
    kappa: f64,
    process_noise: DMatrix<f64>,
    measurement_noise: f64,
    mean_reversion: f64,
    accel_decay: f64,
    ticks: usize,
    _initial_price: f64,
    config: UkfConfig,
}

impl UnscentedKalmanFilter {
    pub fn new(initial_price: f64) -> Self {
        Self::with_config(initial_price, UkfConfig::default())
    }

    pub fn with_config(initial_price: f64, config: UkfConfig) -> Self {
        let state = DVector::from_vec(vec![initial_price, 0.0, 0.0, 0.5]);

        // Scale process noise and initial covariance by initial_price^2
        // for price/velocity/accel dimensions (not trend_strength)
        let p2 = initial_price * initial_price;
        let scaled_pn = [
            config.process_noise[0] * p2,
            config.process_noise[1] * p2,
            config.process_noise[2] * p2,
            config.process_noise[3], // trend_strength: dimensionless
        ];
        let process_noise = DMatrix::from_diagonal(&DVector::from_vec(scaled_pn.to_vec()));

        let cov_factor = 0.01417; // 100.0 / 84^2 — matches old absolute value at $84
        let covariance = DMatrix::from_diagonal(&DVector::from_vec(vec![
            cov_factor * p2,
            cov_factor * p2,
            cov_factor * p2,
            100.0, // trend_strength: dimensionless
        ]));

        Self {
            state_dim: 4,
            state,
            covariance,
            alpha: config.alpha,
            beta: config.beta,
            kappa: config.kappa,
            process_noise,
            measurement_noise: config.measurement_noise,
            mean_reversion: config.mean_reversion,
            accel_decay: config.accel_decay,
            ticks: 0,
            _initial_price: initial_price,
            config,
        }
    }

    pub fn update(&mut self, measurement: f64, dt: f64) -> UKFState {
        let dt = dt.max(0.001);

        let sigma_points = self.generate_sigma_points();

        let predicted_points: Vec<DVector<f64>> = sigma_points
            .iter()
            .map(|sp| self.state_transition(sp, dt))
            .collect();

        let (predicted_state, predicted_cov) = self.compute_statistics(&predicted_points);
        let predicted_cov = predicted_cov + &self.process_noise;

        let measurement_points: Vec<f64> = predicted_points
            .iter()
            .map(|sp| self.measurement_model(sp))
            .collect();

        let weights = self.compute_weights();
        let predicted_measurement: f64 = measurement_points
            .iter()
            .zip(weights.iter())
            .map(|(m, w)| m * w)
            .sum();

        let innovation = measurement - predicted_measurement;

        let mut innovation_cov = self.measurement_noise;
        for (i, &mp) in measurement_points.iter().enumerate() {
            let diff = mp - predicted_measurement;
            innovation_cov += weights[i] * diff * diff;
        }

        let mut cross_cov = DVector::zeros(self.state_dim);
        for (i, sp) in predicted_points.iter().enumerate() {
            let state_diff = sp - &predicted_state;
            let meas_diff = measurement_points[i] - predicted_measurement;
            cross_cov += state_diff * (weights[i] * meas_diff);
        }

        let kalman_gain = &cross_cov / innovation_cov;

        self.state = &predicted_state + &kalman_gain * innovation;

        let kg_outer = &kalman_gain * kalman_gain.transpose();
        self.covariance = predicted_cov - kg_outer * innovation_cov;

        self.covariance = (&self.covariance + self.covariance.transpose()) * 0.5;
        for i in 0..self.state_dim {
            if self.covariance[(i, i)] < 1e-10 {
                self.covariance[(i, i)] = 1e-10;
            }
        }

        self.ticks += 1;

        UKFState {
            price: self.state[0],
            velocity: self.state[1],
            acceleration: self.state[2],
            trend_strength: self.state[3].clamp(0.0, 1.0),
            uncertainty: self.covariance[(0, 0)].sqrt(),
        }
    }

    fn state_transition(&self, state: &DVector<f64>, dt: f64) -> DVector<f64> {
        let price = state[0];
        let velocity = state[1];
        let accel = state[2];
        let trend = state[3];

        let new_price = price + velocity * dt + 0.5 * accel * dt.powi(2);
        let new_velocity = velocity + accel * dt - self.mean_reversion * velocity * dt;
        let new_accel = accel * self.accel_decay;
        let volatility = velocity.abs();
        let new_trend = trend * 0.9 + 0.1 * (1.0 / (1.0 + volatility));

        DVector::from_vec(vec![new_price, new_velocity, new_accel, new_trend])
    }

    fn measurement_model(&self, state: &DVector<f64>) -> f64 {
        state[0]
    }

    fn generate_sigma_points(&self) -> Vec<DVector<f64>> {
        let n = self.state_dim as f64;
        let lambda = self.alpha.powi(2) * (n + self.kappa) - n;

        let mut cov = self.covariance.clone();
        for i in 0..self.state_dim {
            cov[(i, i)] += 1e-8;
        }

        let chol = Cholesky::new(cov).expect("Covariance not positive definite");
        let sqrt_cov = chol.l();
        let scaled_sqrt = sqrt_cov * (n + lambda).sqrt();

        let mut points = vec![self.state.clone()];

        for i in 0..self.state_dim {
            points.push(&self.state + scaled_sqrt.column(i));
            points.push(&self.state - scaled_sqrt.column(i));
        }

        points
    }

    fn compute_weights(&self) -> Vec<f64> {
        let n = self.state_dim as f64;
        let lambda = self.alpha.powi(2) * (n + self.kappa) - n;

        let mut weights = vec![lambda / (n + lambda)];

        let w_i = 0.5 / (n + lambda);
        for _ in 0..2 * self.state_dim {
            weights.push(w_i);
        }

        weights
    }

    fn compute_statistics(&self, points: &[DVector<f64>]) -> (DVector<f64>, DMatrix<f64>) {
        let weights = self.compute_weights();

        let mut mean = DVector::zeros(self.state_dim);
        for (i, point) in points.iter().enumerate() {
            mean += point * weights[i];
        }

        let n = self.state_dim as f64;
        let lambda = self.alpha.powi(2) * (n + self.kappa) - n;
        let w0_cov = lambda / (n + lambda) + (1.0 - self.alpha.powi(2) + self.beta);

        let mut cov = DMatrix::zeros(self.state_dim, self.state_dim);

        let diff0 = &points[0] - &mean;
        cov += &diff0 * diff0.transpose() * w0_cov;

        for (i, point) in points.iter().enumerate().skip(1) {
            let diff = point - &mean;
            cov += &diff * diff.transpose() * weights[i];
        }

        (mean, cov)
    }

    pub fn get_state(&self) -> UKFState {
        UKFState {
            price: self.state[0],
            velocity: self.state[1],
            acceleration: self.state[2],
            trend_strength: self.state[3].clamp(0.0, 1.0),
            uncertainty: self.covariance[(0, 0)].sqrt(),
        }
    }

    pub fn is_warmed_up(&self) -> bool {
        crate::filters::warmup::is_warmed_up(
            self.ticks,
            self.covariance[(0, 0)],
            &self.config.warmup,
        )
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let diag: Vec<f64> = (0..self.state_dim)
            .map(|i| self.covariance[(i, i)])
            .collect();
        serde_json::json!({
            "state": {
                "price": self.state[0],
                "velocity": self.state[1],
                "acceleration": self.state[2],
                "trend_strength": self.state[3].clamp(0.0, 1.0),
            },
            "covariance_diag": diag,
            "ticks": self.ticks,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UKFState {
    pub price: f64,
    pub velocity: f64,
    pub acceleration: f64,
    pub trend_strength: f64,
    pub uncertainty: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ukf_tracks_rising_price() {
        let mut ukf = UnscentedKalmanFilter::new(100.0);
        for i in 1..30 {
            ukf.update(100.0 + i as f64 * 0.5, 1.0);
        }
        let state = ukf.get_state();
        assert!(state.price > 110.0);
        assert!(state.velocity > 0.0);
    }
}
