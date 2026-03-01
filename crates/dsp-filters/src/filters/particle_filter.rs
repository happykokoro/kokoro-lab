use crate::filters::warmup::WarmupConfig;
use crate::filters::wavelet::MarketRegime;
use rand::distributions::WeightedIndex;
use rand::prelude::*;
use rand::Rng;
use serde::{Deserialize, Serialize};

fn default_num_particles() -> usize {
    1000
}
fn default_price_noise() -> f64 {
    0.002
}
fn default_velocity_noise() -> f64 {
    0.001
}
fn default_measurement_var() -> f64 {
    0.002
}
fn default_regime_switch_prob() -> f64 {
    0.05
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParticleConfig {
    #[serde(default = "default_num_particles")]
    pub num_particles: usize,
    #[serde(default = "default_price_noise")]
    pub price_noise: f64,
    #[serde(default = "default_velocity_noise")]
    pub velocity_noise: f64,
    #[serde(default = "default_measurement_var")]
    pub measurement_var: f64,
    #[serde(default = "default_regime_switch_prob")]
    pub regime_switch_prob: f64,
    #[serde(default)]
    pub warmup: WarmupConfig,
}

impl Default for ParticleConfig {
    fn default() -> Self {
        Self {
            num_particles: default_num_particles(),
            price_noise: default_price_noise(),
            velocity_noise: default_velocity_noise(),
            measurement_var: default_measurement_var(),
            regime_switch_prob: default_regime_switch_prob(),
            warmup: WarmupConfig::default(),
        }
    }
}

pub struct ParticleFilter {
    particles: Vec<Particle>,
    num_particles: usize,
    ticks: usize,
    config: ParticleConfig,
    reference_price: f64,
}

#[derive(Clone)]
struct Particle {
    state: PriceState,
    weight: f64,
}

#[derive(Clone)]
struct PriceState {
    price: f64,
    velocity: f64,
    regime: MarketRegime,
}

impl ParticleFilter {
    pub fn new(initial_price: f64, num_particles: usize) -> Self {
        Self::with_config(
            initial_price,
            ParticleConfig {
                num_particles,
                ..ParticleConfig::default()
            },
        )
    }

    pub fn with_config(initial_price: f64, config: ParticleConfig) -> Self {
        let mut rng = rand::thread_rng();
        let num_particles = config.num_particles;

        // 1C: Multiplicative noise — particles spread as fraction of price
        let particles: Vec<Particle> = (0..num_particles)
            .map(|_| Particle {
                state: PriceState {
                    price: initial_price
                        * (1.0 + rng.gen_range(-config.price_noise..config.price_noise)),
                    velocity: initial_price
                        * rng.gen_range(-config.velocity_noise..config.velocity_noise),
                    regime: if rng.gen_bool(0.5) {
                        MarketRegime::Trending
                    } else {
                        MarketRegime::Ranging
                    },
                },
                weight: 1.0 / num_particles as f64,
            })
            .collect();

        Self {
            particles,
            num_particles,
            ticks: 0,
            config,
            reference_price: initial_price,
        }
    }

    pub fn update(&mut self, measurement: f64, dt: f64) -> PriceDistribution {
        let mut rng = rand::thread_rng();
        let dt = dt.max(0.001);

        // Slowly track current price level for adaptive variance
        self.reference_price = 0.99 * self.reference_price + 0.01 * measurement;

        // 1B: Pass measurement to transition model so ranging particles
        // mean-revert toward current price, not a hardcoded target
        for particle in &mut self.particles {
            particle.state = transition_model(&particle.state, dt, measurement, &mut rng);
        }

        // 1A: Adaptive measurement variance scaled by reference price
        // For SOL at $84 with measurement_var=0.002: adaptive_var = (84*0.002)^2 = 0.028
        // Any particle within ~$0.24 of measurement gets meaningful weight
        let adaptive_var = (self.reference_price * self.config.measurement_var).powi(2);

        for particle in &mut self.particles {
            let error = (measurement - particle.state.price).abs();
            particle.weight = (-error.powi(2) / (2.0 * adaptive_var)).exp();
        }

        let total_weight: f64 = self.particles.iter().map(|p| p.weight).sum();
        if total_weight > 0.0 {
            for particle in &mut self.particles {
                particle.weight /= total_weight;
            }
        } else {
            let uniform = 1.0 / self.num_particles as f64;
            for particle in &mut self.particles {
                particle.weight = uniform;
            }
        }

        let ess: f64 = 1.0 / self.particles.iter().map(|p| p.weight.powi(2)).sum::<f64>();

        if ess < self.num_particles as f64 / 2.0 {
            self.resample();
        }

        self.ticks += 1;
        self.estimate_distribution()
    }

    pub fn is_warmed_up(&self) -> bool {
        let dist = self.estimate_distribution();
        // Normalize price_std by reference_price so the warmup threshold
        // works at any price scale
        let normalized_std = dist.price_std / self.reference_price.max(1e-6);
        crate::filters::warmup::is_warmed_up(self.ticks, normalized_std, &self.config.warmup)
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let dist = self.estimate_distribution();
        let ess: f64 = 1.0 / self.particles.iter().map(|p| p.weight.powi(2)).sum::<f64>();
        serde_json::json!({
            "price_mean": dist.price_mean,
            "price_std": dist.price_std,
            "trending_prob": dist.trending_probability,
            "regime": format!("{:?}", dist.most_likely_regime),
            "effective_particles": ess as u64,
            "ticks": self.ticks,
        })
    }

    fn resample(&mut self) {
        let weights: Vec<f64> = self.particles.iter().map(|p| p.weight).collect();

        let total: f64 = weights.iter().sum();
        if total == 0.0 {
            return;
        }

        let dist = match WeightedIndex::new(&weights) {
            Ok(d) => d,
            Err(_) => return,
        };
        let mut rng = rand::thread_rng();

        let new_particles: Vec<Particle> = (0..self.num_particles)
            .map(|_| {
                let idx = dist.sample(&mut rng);
                Particle {
                    state: self.particles[idx].state.clone(),
                    weight: 1.0 / self.num_particles as f64,
                }
            })
            .collect();

        self.particles = new_particles;
    }

    fn estimate_distribution(&self) -> PriceDistribution {
        let trending_weight: f64 = self
            .particles
            .iter()
            .filter(|p| matches!(p.state.regime, MarketRegime::Trending))
            .map(|p| p.weight)
            .sum();

        let ranging_weight: f64 = self
            .particles
            .iter()
            .filter(|p| matches!(p.state.regime, MarketRegime::Ranging))
            .map(|p| p.weight)
            .sum();

        let price_mean: f64 = self
            .particles
            .iter()
            .map(|p| p.state.price * p.weight)
            .sum();

        let price_var: f64 = self
            .particles
            .iter()
            .map(|p| (p.state.price - price_mean).powi(2) * p.weight)
            .sum();

        PriceDistribution {
            most_likely_regime: if trending_weight > ranging_weight {
                MarketRegime::Trending
            } else {
                MarketRegime::Ranging
            },
            trending_probability: trending_weight,
            ranging_probability: ranging_weight,
            price_mean,
            price_std: price_var.sqrt(),
        }
    }
}

/// Transition model with price-relative noise scaling.
/// `measurement` is the latest observed price, used as the mean-reversion
/// target for Ranging particles and as a scale reference for noise.
fn transition_model(
    state: &PriceState,
    dt: f64,
    measurement: f64,
    rng: &mut ThreadRng,
) -> PriceState {
    let price_scale = measurement.abs().max(1.0);
    match state.regime {
        MarketRegime::Trending => {
            // Noise proportional to price: ~0.02% of price per tick
            let noise = rng.gen_range(-1.0..1.0) * price_scale * 0.0002;
            PriceState {
                price: state.price + state.velocity * dt + noise,
                velocity: state.velocity * 0.99 + rng.gen_range(-1.0..1.0) * price_scale * 0.00002,
                regime: if rng.gen_bool(0.05) {
                    MarketRegime::Ranging
                } else {
                    MarketRegime::Trending
                },
            }
        }
        MarketRegime::Ranging => {
            // 1B: Mean-revert toward current measurement, not $1
            let target = measurement;
            let mean_rev = 0.1;
            PriceState {
                price: state.price + mean_rev * (target - state.price) * dt,
                velocity: -mean_rev * (state.price - target),
                regime: if rng.gen_bool(0.05) {
                    MarketRegime::Trending
                } else {
                    MarketRegime::Ranging
                },
            }
        }
        MarketRegime::Volatile => {
            // Noise proportional to price: ~0.1% of price per tick
            let noise_scale = price_scale * 0.001;
            PriceState {
                price: state.price + rng.gen_range(-1.0..1.0) * noise_scale,
                velocity: rng.gen_range(-1.0..1.0) * noise_scale * 0.4,
                regime: MarketRegime::Volatile,
            }
        }
        MarketRegime::Unknown => state.clone(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceDistribution {
    pub most_likely_regime: MarketRegime,
    pub trending_probability: f64,
    pub ranging_probability: f64,
    pub price_mean: f64,
    pub price_std: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_particle_filter_update() {
        let mut pf = ParticleFilter::new(100.0, 500);
        let dist = pf.update(100.5, 1.0);
        assert!(dist.price_mean.is_finite());
        assert!(dist.price_std >= 0.0);
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_particle_filter_at_high_price() {
        // Verify adaptive variance works at real asset prices
        let mut pf = ParticleFilter::new(84.0, 500);
        for _ in 0..30 {
            let dist = pf.update(84.0, 1.0);
            assert!(dist.price_mean.is_finite());
        }
        let dist = pf.update(84.5, 1.0);
        // Particles should track measurement, not collapse to uniform
        assert!((dist.price_mean - 84.5).abs() < 2.0);
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_ranging_targets_current_price() {
        // Verify ranging particles mean-revert to current price, not $1
        let mut pf = ParticleFilter::new(84.0, 1000);
        for _ in 0..50 {
            pf.update(84.0, 1.0);
        }
        let dist = pf.update(84.0, 1.0);
        // Price mean should be near $84, not pulled toward $1
        assert!(
            (dist.price_mean - 84.0).abs() < 5.0,
            "price_mean={} should be near 84.0",
            dist.price_mean
        );
    }
}
