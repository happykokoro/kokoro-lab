use crate::imm::{KalmanBranch, KalmanBranchConfig, Regime, VelocityModel};
use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────────────────────────
//  RBPF — Rao-Blackwellized Particle Filter
//
//  Each particle carries a discrete regime label AND a Kalman filter
//  for continuous state estimation within that regime.
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbpfConfig {
    #[serde(default = "default_num_particles")]
    pub num_particles: usize,
    #[serde(default = "default_resample_threshold")]
    pub resample_threshold: f64,
    #[serde(default = "default_regime_switch_prob")]
    pub regime_switch_prob: f64,
    #[serde(default)]
    pub regime_configs: Vec<RegimeConfig>,
}

fn default_num_particles() -> usize {
    200
}
fn default_resample_threshold() -> f64 {
    0.5
}
fn default_regime_switch_prob() -> f64 {
    0.05
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegimeConfig {
    pub regime: Regime,
    pub velocity_model: VelocityModel,
    pub process_noise: [f64; 2],
    #[serde(default = "default_meas_noise")]
    pub measurement_noise: f64,
}

fn default_meas_noise() -> f64 {
    0.1
}

impl Default for RbpfConfig {
    fn default() -> Self {
        Self {
            num_particles: default_num_particles(),
            resample_threshold: default_resample_threshold(),
            regime_switch_prob: default_regime_switch_prob(),
            regime_configs: vec![
                RegimeConfig {
                    regime: Regime::Trending,
                    velocity_model: VelocityModel::Persistent { decay: 0.98 },
                    process_noise: [0.01, 0.001],
                    measurement_noise: 0.1,
                },
                RegimeConfig {
                    regime: Regime::Ranging,
                    velocity_model: VelocityModel::MeanReverting {
                        kappa: 0.1,
                        mu: 0.0,
                    },
                    process_noise: [0.005, 0.005],
                    measurement_noise: 0.1,
                },
                RegimeConfig {
                    regime: Regime::Volatile,
                    velocity_model: VelocityModel::RandomWalk,
                    process_noise: [0.05, 0.01],
                    measurement_noise: 0.1,
                },
            ],
        }
    }
}

#[derive(Debug, Clone)]
struct RbpfParticle {
    regime: Regime,
    kalman: KalmanBranch,
    weight: f64,
}

pub struct RbpfFilter {
    particles: Vec<RbpfParticle>,
    config: RbpfConfig,
    ticks: usize,
}

impl RbpfFilter {
    pub fn new(initial_price: f64, config: RbpfConfig) -> Self {
        let n = config.num_particles;
        let num_regimes = config.regime_configs.len().max(1);
        let uniform_weight = 1.0 / n as f64;

        let particles: Vec<RbpfParticle> = (0..n)
            .map(|i| {
                let rc = &config.regime_configs[i % num_regimes];
                RbpfParticle {
                    regime: rc.regime,
                    kalman: KalmanBranch::new(
                        rc.regime,
                        initial_price,
                        KalmanBranchConfig {
                            velocity_model: rc.velocity_model.clone(),
                            process_noise: rc.process_noise,
                            measurement_noise: rc.measurement_noise,
                        },
                    ),
                    weight: uniform_weight,
                }
            })
            .collect();

        Self {
            particles,
            config,
            ticks: 0,
        }
    }

    pub fn update(&mut self, price: f64, dt: f64) {
        if self.ticks == 0 {
            for p in &mut self.particles {
                p.kalman.state = [price, 0.0];
            }
            self.ticks = 1;
            return;
        }

        // For each particle: predict, update, stochastic regime switch
        for particle in &mut self.particles {
            particle.kalman.predict_step(dt);
            let lik = particle.kalman.update_step(price);
            particle.weight *= lik;

            // Stochastic regime switch using simple hash-based pseudo-randomness
            // (deterministic for reproducibility, based on state)
            let switch_score = (particle.kalman.state[0] * 1e6 + particle.kalman.state[1] * 1e8)
                .fract()
                .abs();
            if switch_score < self.config.regime_switch_prob
                && !self.config.regime_configs.is_empty()
            {
                let new_regime_idx =
                    ((switch_score * 1e4) as usize) % self.config.regime_configs.len();
                let rc = &self.config.regime_configs[new_regime_idx];
                particle.regime = rc.regime;
                particle.kalman.regime = rc.regime;
                particle.kalman.config.velocity_model = rc.velocity_model.clone();
                particle.kalman.config.process_noise = rc.process_noise;
            }
        }

        // Normalize weights
        let sum: f64 = self.particles.iter().map(|p| p.weight).sum();
        if sum > 0.0 {
            for p in &mut self.particles {
                p.weight /= sum;
            }
        }

        // Resample if effective N is too low
        let eff_n = self.effective_n();
        let threshold = self.config.resample_threshold * self.particles.len() as f64;
        if eff_n < threshold {
            self.systematic_resample();
        }

        self.ticks += 1;
    }

    fn effective_n(&self) -> f64 {
        let sum_sq: f64 = self.particles.iter().map(|p| p.weight * p.weight).sum();
        if sum_sq > 0.0 {
            1.0 / sum_sq
        } else {
            0.0
        }
    }

    fn systematic_resample(&mut self) {
        let n = self.particles.len();
        let uniform_w = 1.0 / n as f64;

        // Build CDF
        let mut cdf = Vec::with_capacity(n);
        let mut cumsum = 0.0;
        for p in &self.particles {
            cumsum += p.weight;
            cdf.push(cumsum);
        }

        // Systematic resampling with deterministic offset
        let offset = 0.5 * uniform_w;
        let old_particles = self.particles.clone();
        let mut idx = 0;

        for i in 0..n {
            let u = offset + i as f64 * uniform_w;
            while idx < n - 1 && cdf[idx] < u {
                idx += 1;
            }
            self.particles[i] = old_particles[idx].clone();
            self.particles[i].weight = uniform_w;
        }
    }

    /// Combined prediction: weight-averaged forecast across all particles.
    pub fn combined_prediction(&self, horizon: f64) -> f64 {
        self.particles
            .iter()
            .map(|p| p.weight * p.kalman.forecast(horizon))
            .sum()
    }

    /// Regime probabilities from particle weights.
    pub fn regime_probabilities(&self) -> Vec<(Regime, f64)> {
        let mut regime_weights = std::collections::HashMap::new();
        for p in &self.particles {
            *regime_weights.entry(p.regime).or_insert(0.0) += p.weight;
        }
        regime_weights.into_iter().collect()
    }

    /// Price variance across particles.
    pub fn price_variance(&self) -> f64 {
        let mean: f64 = self
            .particles
            .iter()
            .map(|p| p.weight * p.kalman.state[0])
            .sum();
        self.particles
            .iter()
            .map(|p| {
                let diff = p.kalman.state[0] - mean;
                p.weight * diff * diff
            })
            .sum()
    }

    pub fn ticks(&self) -> usize {
        self.ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_rbpf(price: f64) -> RbpfFilter {
        RbpfFilter::new(price, RbpfConfig::default())
    }

    #[test]
    fn test_init_particle_count() {
        let rbpf = default_rbpf(100.0);
        assert_eq!(rbpf.particles.len(), 200);
    }

    #[test]
    fn test_weights_sum_to_one_init() {
        let rbpf = default_rbpf(100.0);
        let sum: f64 = rbpf.particles.iter().map(|p| p.weight).sum();
        assert!((sum - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_update_increments_ticks() {
        let mut rbpf = default_rbpf(100.0);
        rbpf.update(100.0, 1.0);
        assert_eq!(rbpf.ticks(), 1);
        rbpf.update(101.0, 1.0);
        assert_eq!(rbpf.ticks(), 2);
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_weights_sum_after_updates() {
        let mut rbpf = default_rbpf(100.0);
        rbpf.update(100.0, 1.0);
        for i in 1..20 {
            rbpf.update(100.0 + i as f64 * 0.5, 1.0);
        }
        let sum: f64 = rbpf.particles.iter().map(|p| p.weight).sum();
        assert!((sum - 1.0).abs() < 1e-6, "sum={}", sum);
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_combined_prediction_near_price() {
        let mut rbpf = default_rbpf(100.0);
        rbpf.update(100.0, 1.0);
        for i in 1..10 {
            rbpf.update(100.0 + i as f64 * 0.1, 1.0);
        }
        let pred = rbpf.combined_prediction(1.0);
        assert!(
            (pred - 100.9).abs() < 5.0,
            "pred={} should be near 100.9",
            pred
        );
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_regime_probabilities_sum() {
        let mut rbpf = default_rbpf(100.0);
        rbpf.update(100.0, 1.0);
        for i in 1..10 {
            rbpf.update(100.0 + i as f64 * 0.1, 1.0);
        }
        let probs = rbpf.regime_probabilities();
        let sum: f64 = probs.iter().map(|(_, w)| w).sum();
        assert!((sum - 1.0).abs() < 1e-6, "sum={}", sum);
    }

    #[test]
    fn test_effective_n_uniform() {
        let rbpf = default_rbpf(100.0);
        let eff = rbpf.effective_n();
        // Uniform weights → effective N ≈ num_particles
        assert!((eff - 200.0).abs() < 1.0, "eff_n={} should be ~200", eff);
    }
}
