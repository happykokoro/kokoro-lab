use crate::types::ProbRegime;
use rand::Rng;
use rand::SeedableRng;

/// Particle filter for tracking probability over time.
/// State space: probability p in [0, 1]
/// Observation: market price (noisy probability)
pub struct ProbabilityParticleFilter {
    particles: Vec<f64>,
    weights: Vec<f64>,
    num_particles: usize,
    process_noise: f64,
    measurement_noise: f64,
    regime: ProbRegime,
    rng: rand::rngs::StdRng,
}

impl ProbabilityParticleFilter {
    pub fn new(
        num_particles: usize,
        initial_prob: f64,
        process_noise: f64,
        measurement_noise: f64,
    ) -> Self {
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let particles: Vec<f64> = (0..num_particles)
            .map(|_| {
                let noise = (rng.gen::<f64>() - 0.5) * process_noise * 2.0;
                (initial_prob + noise).clamp(0.001, 0.999)
            })
            .collect();
        let weight = 1.0 / num_particles as f64;
        let weights = vec![weight; num_particles];

        Self {
            particles,
            weights,
            num_particles,
            process_noise,
            measurement_noise,
            regime: ProbRegime::Stable,
            rng,
        }
    }

    /// Update with new observation, return (estimated_prob, regime)
    pub fn update(&mut self, observed_price: f64) -> (f64, ProbRegime) {
        // Predict: random walk with reflecting boundaries
        for p in self.particles.iter_mut() {
            let noise = (self.rng.gen::<f64>() - 0.5) * self.process_noise * 2.0;
            *p = (*p + noise).clamp(0.001, 0.999);
        }

        // Update weights based on Gaussian likelihood
        let inv_2var = 1.0 / (2.0 * self.measurement_noise * self.measurement_noise);
        for i in 0..self.num_particles {
            let diff = self.particles[i] - observed_price;
            let likelihood = (-diff * diff * inv_2var).exp();
            self.weights[i] *= likelihood.max(1e-300);
        }

        // Normalize weights
        let sum: f64 = self.weights.iter().sum();
        if sum > 0.0 {
            for w in self.weights.iter_mut() {
                *w /= sum;
            }
        } else {
            // Reset to uniform if all weights collapsed
            let uniform = 1.0 / self.num_particles as f64;
            self.weights.fill(uniform);
        }

        // Resample if ESS too low
        if self.ess() < self.num_particles as f64 / 2.0 {
            self.resample();
        }

        self.regime = self.classify_regime();
        (self.estimate(), self.regime)
    }

    /// Effective sample size for resampling trigger
    fn ess(&self) -> f64 {
        let sum_sq: f64 = self.weights.iter().map(|w| w * w).sum();
        if sum_sq > 0.0 {
            1.0 / sum_sq
        } else {
            0.0
        }
    }

    /// Systematic resampling
    fn resample(&mut self) {
        let n = self.num_particles;
        let mut cumulative = vec![0.0; n];
        cumulative[0] = self.weights[0];
        for i in 1..n {
            cumulative[i] = cumulative[i - 1] + self.weights[i];
        }

        let step = 1.0 / n as f64;
        let start: f64 = self.rng.gen::<f64>() * step;

        let mut new_particles = Vec::with_capacity(n);
        let mut idx = 0;
        for i in 0..n {
            let target = start + i as f64 * step;
            while idx < n - 1 && cumulative[idx] < target {
                idx += 1;
            }
            new_particles.push(self.particles[idx]);
        }

        self.particles = new_particles;
        self.weights.fill(1.0 / n as f64);
    }

    /// Classify current regime from particle distribution
    fn classify_regime(&self) -> ProbRegime {
        let est = self.estimate();
        let variance = self.particle_variance();
        let std_dev = variance.sqrt();

        if std_dev > 0.15 {
            ProbRegime::Volatile
        } else if !(0.3..=0.7).contains(&est) {
            // Strong directional bias suggests trending
            ProbRegime::Trending
        } else if std_dev < 0.03 {
            ProbRegime::Stable
        } else {
            ProbRegime::MeanReverting
        }
    }

    fn particle_variance(&self) -> f64 {
        let mean = self.estimate();
        self.particles
            .iter()
            .zip(self.weights.iter())
            .map(|(&p, &w)| w * (p - mean).powi(2))
            .sum()
    }

    pub fn estimate(&self) -> f64 {
        self.particles
            .iter()
            .zip(self.weights.iter())
            .map(|(&p, &w)| p * w)
            .sum()
    }

    pub fn regime(&self) -> ProbRegime {
        self.regime
    }

    pub fn reset(&mut self, initial_prob: f64) {
        for p in self.particles.iter_mut() {
            let noise = (self.rng.gen::<f64>() - 0.5) * self.process_noise * 2.0;
            *p = (initial_prob + noise).clamp(0.001, 0.999);
        }
        self.weights.fill(1.0 / self.num_particles as f64);
        self.regime = ProbRegime::Stable;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_particles_stay_bounded() {
        let mut filter = ProbabilityParticleFilter::new(500, 0.5, 0.05, 0.1);

        // Feed extreme observations
        for _ in 0..50 {
            filter.update(0.99);
        }
        let est = filter.estimate();
        assert!(est > 0.0 && est < 1.0, "Estimate {est} should be in (0,1)");

        for _ in 0..50 {
            filter.update(0.01);
        }
        let est = filter.estimate();
        assert!(est > 0.0 && est < 1.0, "Estimate {est} should be in (0,1)");
    }

    #[test]
    fn test_filter_converges() {
        let mut filter = ProbabilityParticleFilter::new(1000, 0.5, 0.02, 0.05);
        let true_prob = 0.7;

        for _ in 0..100 {
            filter.update(true_prob);
        }

        let est = filter.estimate();
        assert!(
            (est - true_prob).abs() < 0.1,
            "Estimate {est} should converge near {true_prob}"
        );
    }

    #[test]
    fn test_regime_detection() {
        // Start stable, feed trending data
        let mut filter = ProbabilityParticleFilter::new(500, 0.5, 0.02, 0.05);

        // Feed high probability observations -> should trend
        for _ in 0..50 {
            filter.update(0.85);
        }
        let regime = filter.regime();
        assert_eq!(
            regime,
            ProbRegime::Trending,
            "Should detect trending regime"
        );
    }

    #[test]
    fn test_reset() {
        let mut filter = ProbabilityParticleFilter::new(500, 0.5, 0.02, 0.05);

        // Move filter state
        for _ in 0..20 {
            filter.update(0.9);
        }

        // Reset to new probability
        filter.reset(0.3);
        let est = filter.estimate();
        assert!(
            (est - 0.3).abs() < 0.1,
            "After reset, estimate {est} should be near 0.3"
        );
        assert_eq!(filter.regime(), ProbRegime::Stable);
    }
}
