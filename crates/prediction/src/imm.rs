use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────────────────────────
//  Regime definitions
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Regime {
    Trending,
    Ranging,
    Volatile,
}

// ──────────────────────────────────────────────────────────────────
//  Velocity model per regime
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VelocityModel {
    Persistent { decay: f64 },
    MeanReverting { kappa: f64, mu: f64 },
    RandomWalk,
}

// ──────────────────────────────────────────────────────────────────
//  Kalman branch — one per regime
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct KalmanBranch {
    pub regime: Regime,
    pub state: [f64; 2],           // [price, velocity]
    pub covariance: [[f64; 2]; 2], // 2x2 covariance
    pub config: KalmanBranchConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KalmanBranchConfig {
    pub velocity_model: VelocityModel,
    pub process_noise: [f64; 2],
    pub measurement_noise: f64,
}

impl KalmanBranch {
    pub fn new(regime: Regime, initial_price: f64, config: KalmanBranchConfig) -> Self {
        Self {
            regime,
            state: [initial_price, 0.0],
            covariance: [[1.0, 0.0], [0.0, 1.0]],
            config,
        }
    }

    /// Kalman predict step with regime-specific dynamics.
    pub fn predict_step(&mut self, dt: f64) {
        let [p, v] = self.state;

        // Regime-specific state transition
        let (new_p, new_v) = match &self.config.velocity_model {
            VelocityModel::Persistent { decay } => (p + v * dt, v * decay),
            VelocityModel::MeanReverting { kappa, mu } => (p + v * dt, v - kappa * (p - mu) * dt),
            VelocityModel::RandomWalk => (p + v * dt, v),
        };
        self.state = [new_p, new_v];

        // F matrix (linearized transition)
        let (f00, f01, f10, f11) = match &self.config.velocity_model {
            VelocityModel::Persistent { decay } => (1.0, dt, 0.0, *decay),
            VelocityModel::MeanReverting { kappa, .. } => (1.0, dt, -kappa * dt, 1.0),
            VelocityModel::RandomWalk => (1.0, dt, 0.0, 1.0),
        };

        // P = F * P * F' + Q
        let [[c00, c01], [c10, c11]] = self.covariance;
        let fp00 = f00 * c00 + f01 * c10;
        let fp01 = f00 * c01 + f01 * c11;
        let fp10 = f10 * c00 + f11 * c10;
        let fp11 = f10 * c01 + f11 * c11;

        // (F*P) * F' — multiply rows of FP by columns of F' (= rows of F)
        self.covariance = [
            [
                fp00 * f00 + fp01 * f01 + self.config.process_noise[0],
                fp00 * f01 + fp01 * f11,
            ],
            [
                fp10 * f00 + fp11 * f01,
                fp10 * f01 + fp11 * f11 + self.config.process_noise[1],
            ],
        ];
    }

    /// Kalman update step. Returns innovation likelihood.
    pub fn update_step(&mut self, measurement: f64) -> f64 {
        let innovation = measurement - self.state[0]; // H = [1, 0]
        let s = self.covariance[0][0] + self.config.measurement_noise;

        if s <= 0.0 {
            return 1e-300;
        }

        // Kalman gain
        let k0 = self.covariance[0][0] / s;
        let k1 = self.covariance[1][0] / s;

        self.state[0] += k0 * innovation;
        self.state[1] += k1 * innovation;

        // P = (I - K*H) * P
        let [[c00, c01], [c10, c11]] = self.covariance;
        self.covariance = [
            [(1.0 - k0) * c00, (1.0 - k0) * c01],
            [c10 - k1 * c00, c11 - k1 * c01],
        ];

        // Gaussian likelihood for weight update
        (-0.5 * (innovation * innovation / s + s.ln() + std::f64::consts::TAU.ln())).exp()
    }

    /// Propagate forward by horizon seconds, return predicted price.
    pub fn forecast(&self, horizon: f64) -> f64 {
        let [p, v] = self.state;
        match &self.config.velocity_model {
            VelocityModel::Persistent { decay } => {
                if (*decay - 1.0).abs() < 1e-12 {
                    p + v * horizon
                } else if decay.abs() < 1e-12 {
                    p // velocity decays instantly
                } else {
                    // Geometric sum of decaying velocity
                    let denom = (1.0 - decay).abs().max(1e-12);
                    p + v * (1.0 - decay.powf(horizon).max(0.0)) / denom
                }
            }
            VelocityModel::MeanReverting { kappa, mu } => {
                // Price mean-reverts to mu
                mu + (p - mu) * (-kappa * horizon).exp()
            }
            VelocityModel::RandomWalk => p + v * horizon,
        }
    }
}

// ──────────────────────────────────────────────────────────────────
//  IMM Filter — Interacting Multiple Model
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImmConfig {
    pub transition_matrix: Vec<Vec<f64>>,
    pub branches: Vec<ImmBranchConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImmBranchConfig {
    pub regime: Regime,
    pub velocity_model: VelocityModel,
    pub process_noise: [f64; 2],
    #[serde(default = "default_measurement_noise")]
    pub measurement_noise: f64,
}

fn default_measurement_noise() -> f64 {
    0.1
}

impl Default for ImmConfig {
    fn default() -> Self {
        Self {
            transition_matrix: vec![
                vec![0.90, 0.07, 0.03],
                vec![0.10, 0.85, 0.05],
                vec![0.05, 0.10, 0.85],
            ],
            branches: vec![
                ImmBranchConfig {
                    regime: Regime::Trending,
                    velocity_model: VelocityModel::Persistent { decay: 0.98 },
                    process_noise: [0.01, 0.001],
                    measurement_noise: 0.1,
                },
                ImmBranchConfig {
                    regime: Regime::Ranging,
                    velocity_model: VelocityModel::MeanReverting {
                        kappa: 0.1,
                        mu: 0.0,
                    },
                    process_noise: [0.005, 0.005],
                    measurement_noise: 0.1,
                },
                ImmBranchConfig {
                    regime: Regime::Volatile,
                    velocity_model: VelocityModel::RandomWalk,
                    process_noise: [0.05, 0.01],
                    measurement_noise: 0.1,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchPrediction {
    pub regime: Regime,
    pub predicted_price: f64,
    pub regime_weight: f64,
}

pub struct ImmFilter {
    branches: Vec<KalmanBranch>,
    transition_matrix: Vec<Vec<f64>>,
    weights: Vec<f64>,
    ticks: usize,
}

impl ImmFilter {
    pub fn new(initial_price: f64, config: &ImmConfig) -> Self {
        let n = config.branches.len();
        let branches: Vec<KalmanBranch> = config
            .branches
            .iter()
            .map(|bc| {
                KalmanBranch::new(
                    bc.regime,
                    initial_price,
                    KalmanBranchConfig {
                        velocity_model: bc.velocity_model.clone(),
                        process_noise: bc.process_noise,
                        measurement_noise: bc.measurement_noise,
                    },
                )
            })
            .collect();

        let uniform = 1.0 / n as f64;
        Self {
            branches,
            transition_matrix: config.transition_matrix.clone(),
            weights: vec![uniform; n],
            ticks: 0,
        }
    }

    /// IMM interaction step: mix states before predict.
    #[allow(clippy::needless_range_loop)]
    fn interact(&mut self) {
        let n = self.branches.len();
        let mut mixing_weights = vec![vec![0.0; n]; n];

        // c_j = sum_i(pi_ij * w_i) — predicted weight for branch j
        let mut c = vec![0.0; n];
        for j in 0..n {
            for i in 0..n {
                c[j] += self.transition_matrix[i][j] * self.weights[i];
            }
            c[j] = c[j].max(1e-300);
        }

        // mixing_weights[i][j] = pi_ij * w_i / c_j
        for j in 0..n {
            for i in 0..n {
                mixing_weights[i][j] = self.transition_matrix[i][j] * self.weights[i] / c[j];
            }
        }

        // Mix states: x_j = sum_i(mixing_weights[i][j] * x_i)
        let old_branches = self.branches.clone();
        for j in 0..n {
            let mut mixed_state = [0.0; 2];
            for i in 0..n {
                let w = mixing_weights[i][j];
                mixed_state[0] += w * old_branches[i].state[0];
                mixed_state[1] += w * old_branches[i].state[1];
            }
            self.branches[j].state = mixed_state;

            // Mix covariances (simplified — use mixed state spread)
            let mut mixed_cov = [[0.0; 2]; 2];
            for i in 0..n {
                let w = mixing_weights[i][j];
                let dp = old_branches[i].state[0] - mixed_state[0];
                let dv = old_branches[i].state[1] - mixed_state[1];
                mixed_cov[0][0] += w * (old_branches[i].covariance[0][0] + dp * dp);
                mixed_cov[0][1] += w * (old_branches[i].covariance[0][1] + dp * dv);
                mixed_cov[1][0] += w * (old_branches[i].covariance[1][0] + dv * dp);
                mixed_cov[1][1] += w * (old_branches[i].covariance[1][1] + dv * dv);
            }
            self.branches[j].covariance = mixed_cov;
        }
    }

    pub fn update(&mut self, price: f64, dt: f64) {
        if self.ticks == 0 {
            // Initialize all branches at this price
            for b in &mut self.branches {
                b.state = [price, 0.0];
            }
            self.ticks = 1;
            return;
        }

        // 1. Interact — mix states
        self.interact();

        // 2. Predict + Update each branch, collect likelihoods
        let mut likelihoods = Vec::with_capacity(self.branches.len());
        for branch in &mut self.branches {
            branch.predict_step(dt);
            let lik = branch.update_step(price);
            likelihoods.push(lik);
        }

        // 3. Update regime weights via Bayes
        let n = self.branches.len();
        let mut c = vec![0.0; n];
        for (j, c_j) in c.iter_mut().enumerate() {
            for (row, w) in self.transition_matrix.iter().zip(self.weights.iter()) {
                *c_j += row[j] * w;
            }
        }

        for (w, (lik, c_j)) in self
            .weights
            .iter_mut()
            .zip(likelihoods.iter().zip(c.iter()))
        {
            *w = lik * c_j;
        }
        let sum: f64 = self.weights.iter().sum();
        if sum > 0.0 {
            for w in &mut self.weights {
                *w /= sum;
            }
        }

        self.ticks += 1;
    }

    pub fn predict(&self, horizon: f64) -> Vec<BranchPrediction> {
        self.branches
            .iter()
            .zip(self.weights.iter())
            .map(|(branch, &weight)| BranchPrediction {
                regime: branch.regime,
                predicted_price: branch.forecast(horizon),
                regime_weight: weight,
            })
            .collect()
    }

    /// Weighted combined prediction across all branches.
    pub fn combined_prediction(&self, horizon: f64) -> f64 {
        self.branches
            .iter()
            .zip(self.weights.iter())
            .map(|(b, &w)| w * b.forecast(horizon))
            .sum()
    }

    pub fn regime_probabilities(&self) -> Vec<(Regime, f64)> {
        self.branches
            .iter()
            .zip(self.weights.iter())
            .map(|(b, &w)| (b.regime, w))
            .collect()
    }

    pub fn ticks(&self) -> usize {
        self.ticks
    }

    /// Price variance from dominant branch.
    pub fn price_variance(&self) -> f64 {
        // Weighted average of branch price variances + spread
        let mean_price: f64 = self
            .branches
            .iter()
            .zip(self.weights.iter())
            .map(|(b, &w)| w * b.state[0])
            .sum();

        self.branches
            .iter()
            .zip(self.weights.iter())
            .map(|(b, &w)| {
                let dp = b.state[0] - mean_price;
                w * (b.covariance[0][0] + dp * dp)
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_imm(price: f64) -> ImmFilter {
        ImmFilter::new(price, &ImmConfig::default())
    }

    #[test]
    fn test_init_uniform_weights() {
        let imm = default_imm(100.0);
        for (_, w) in imm.regime_probabilities() {
            assert!((w - 1.0 / 3.0).abs() < 1e-10);
        }
    }

    #[test]
    fn test_first_update_initializes() {
        let mut imm = default_imm(0.0);
        imm.update(100.0, 1.0);
        assert_eq!(imm.ticks(), 1);
        for branch in &imm.branches {
            assert_eq!(branch.state[0], 100.0);
        }
    }

    #[test]
    fn test_trending_regime_gains_weight_on_trend() {
        let mut imm = default_imm(100.0);
        imm.update(100.0, 1.0);
        // Feed a clear uptrend
        for i in 1..30 {
            imm.update(100.0 + i as f64 * 0.5, 1.0);
        }
        let probs = imm.regime_probabilities();
        let trending_w = probs
            .iter()
            .find(|(r, _)| *r == Regime::Trending)
            .map(|(_, w)| *w)
            .unwrap();
        let ranging_w = probs
            .iter()
            .find(|(r, _)| *r == Regime::Ranging)
            .map(|(_, w)| *w)
            .unwrap();
        assert!(
            trending_w > ranging_w,
            "trending={:.4} should > ranging={:.4}",
            trending_w,
            ranging_w
        );
    }

    #[test]
    fn test_combined_prediction_reasonable() {
        let mut imm = default_imm(100.0);
        imm.update(100.0, 1.0);
        for i in 1..10 {
            imm.update(100.0 + i as f64 * 0.1, 1.0);
        }
        let pred = imm.combined_prediction(5.0);
        // Should be reasonably close to latest price
        assert!((pred - 100.9).abs() < 5.0);
    }

    #[test]
    fn test_weights_sum_to_one() {
        let mut imm = default_imm(100.0);
        imm.update(100.0, 1.0);
        for i in 1..20 {
            imm.update(100.0 + (i as f64).sin(), 1.0);
        }
        let sum: f64 = imm.weights.iter().sum();
        assert!((sum - 1.0).abs() < 1e-10, "sum={}", sum);
    }

    #[test]
    fn test_branch_prediction_output() {
        let mut imm = default_imm(100.0);
        imm.update(100.0, 1.0);
        imm.update(101.0, 1.0);
        let preds = imm.predict(10.0);
        assert_eq!(preds.len(), 3);
        for p in &preds {
            assert!(p.predicted_price.is_finite());
            assert!(p.regime_weight >= 0.0 && p.regime_weight <= 1.0);
        }
    }

    #[test]
    fn test_kalman_branch_forecast_persistent() {
        let branch = KalmanBranch::new(
            Regime::Trending,
            100.0,
            KalmanBranchConfig {
                velocity_model: VelocityModel::Persistent { decay: 1.0 },
                process_noise: [0.01, 0.001],
                measurement_noise: 0.1,
            },
        );
        // velocity=0, so forecast = price regardless of horizon
        assert!((branch.forecast(10.0) - 100.0).abs() < 1e-10);
    }

    #[test]
    fn test_kalman_branch_forecast_mean_reverting() {
        let mut branch = KalmanBranch::new(
            Regime::Ranging,
            110.0,
            KalmanBranchConfig {
                velocity_model: VelocityModel::MeanReverting {
                    kappa: 0.1,
                    mu: 100.0,
                },
                process_noise: [0.01, 0.001],
                measurement_noise: 0.1,
            },
        );
        branch.state = [110.0, 0.0];
        // Should forecast toward mu=100
        let pred = branch.forecast(100.0);
        assert!(pred < 110.0 && pred > 99.0, "pred={}", pred);
    }
}
