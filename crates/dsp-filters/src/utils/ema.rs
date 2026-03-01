/// Exponential moving average with auto-initialization on first sample.
pub struct Ema {
    pub value: f64,
    alpha: f64,
    initialized: bool,
}

impl Ema {
    /// Create an EMA from a window size. Alpha = 2 / (window + 1).
    pub fn new(window: usize) -> Self {
        Self {
            value: 0.0,
            alpha: 2.0 / (window.max(1) as f64 + 1.0),
            initialized: false,
        }
    }

    /// Create an EMA from a raw alpha value.
    pub fn from_alpha(alpha: f64) -> Self {
        Self {
            value: 0.0,
            alpha,
            initialized: false,
        }
    }

    /// Feed a new sample and return the updated EMA value.
    /// On the first call, the EMA is initialized to the sample value.
    pub fn update(&mut self, sample: f64) -> f64 {
        if !self.initialized {
            self.value = sample;
            self.initialized = true;
        } else {
            self.value = self.alpha * sample + (1.0 - self.alpha) * self.value;
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_first_sample_initializes() {
        let mut ema = Ema::new(5);
        assert_eq!(ema.update(10.0), 10.0);
    }

    #[test]
    fn test_converges_to_constant() {
        let mut ema = Ema::new(5);
        for _ in 0..100 {
            ema.update(42.0);
        }
        assert!((ema.value - 42.0).abs() < 1e-10);
    }

    #[test]
    fn test_from_alpha() {
        let mut ema = Ema::from_alpha(0.5);
        ema.update(10.0);
        ema.update(20.0);
        assert!((ema.value - 15.0).abs() < 1e-10);
    }

    #[test]
    fn test_alpha_matches_window() {
        let ema = Ema::new(9);
        assert!((ema.alpha - 0.2).abs() < 1e-10);
    }
}
