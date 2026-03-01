use super::HierarchicalSignalGenerator;
use dsp_filters::filters::wavelet::MarketRegime;

impl HierarchicalSignalGenerator {
    /// Compute trade direction from momentum consensus, velocity fallback.
    pub(crate) fn compute_direction(&self) -> f64 {
        let momentum = self.compute_momentum_signal();

        // Momentum-first: use momentum direction when confidence is sufficient
        if momentum.confidence > 0.3 && momentum.direction.abs() > 1e-6 {
            return momentum.direction.signum();
        }

        // Velocity fallback
        let near_zero = self.config.trade_gate.near_zero_velocity;
        if self.velocity.ema_medium.value.abs() >= near_zero {
            return self.velocity.ema_medium.value.signum();
        }

        // No signal — abstain
        0.0
    }

    pub(crate) fn detect_regime(&self, rv: f64, swap_intensity: f64) -> MarketRegime {
        let regime_cfg = &self.config.regime;
        let effective_vol_threshold = if swap_intensity > regime_cfg.swap_intensity_threshold {
            self.vol_high_threshold * regime_cfg.swap_vol_reduction
        } else {
            self.vol_high_threshold
        };

        let rv_baseline = self.realized_volatility_window(200);
        let rv_elevated =
            rv > effective_vol_threshold && rv > rv_baseline * regime_cfg.rv_elevation_multiplier;

        let stats_available = self.price_history.len() >= 20;

        if rv_elevated {
            MarketRegime::Volatile
        } else if self.velocity.sign_age >= self.trending_sign_age {
            if stats_available && self.cached_hurst < 0.45 {
                MarketRegime::Ranging
            } else {
                MarketRegime::Trending
            }
        } else {
            MarketRegime::Ranging
        }
    }

    pub(crate) fn realized_volatility_window(&self, window: usize) -> f64 {
        if self.price_history.len() < 3 {
            return 0.01;
        }
        let effective = window.min(self.price_history.len());
        let start = self.price_history.len() - effective;
        let slice = &self.price_history.as_slices().0[start..];
        let log_returns: Vec<f64> = slice
            .windows(2)
            .map(|w| (w[1] / w[0].max(1e-12)).ln())
            .collect();
        if log_returns.is_empty() {
            return 0.01;
        }
        let n = log_returns.len() as f64;
        let mean = log_returns.iter().sum::<f64>() / n;
        let variance = log_returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n;
        variance.sqrt().max(1e-8)
    }

    pub(crate) fn realized_volatility(&self) -> f64 {
        self.realized_volatility_window(self.price_history.len())
    }
}
