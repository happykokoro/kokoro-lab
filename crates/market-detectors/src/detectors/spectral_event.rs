use crate::config::SpectralEventConfig;
use dsp_filters::filters::hilbert::{HilbertMetrics, HilbertTransform};
use dsp_filters::Ema;
use serde::{Deserialize, Serialize};

/// Spectral event detector: Hilbert-based anomaly detection on price series.
///
/// Detects market manipulation (pump-dump spikes) and retail herding
/// (elevated high-frequency one-sided trading) by comparing the current
/// spectral properties against dual baselines (fast + slow EMA).
///
/// The key pattern: a smooth price curve → sudden amplitude spike →
/// followed by elevated frequency (many small one-sided trades).
/// This is the fingerprint of pump-dump and herding behavior.
///
/// Uses ratio-of-ratios: `(current / fast_ema) * (current / slow_ema)`
/// to produce a single intensity score that fires when the signal is
/// unusual at BOTH the local (~1 min) and structural (~30 min) timescales.
pub struct SpectralEventDetector {
    hilbert: HilbertTransform,

    // Fast baselines (recent "normal")
    amplitude_fast_ema: Ema,
    frequency_fast_ema: Ema,

    // Slow baselines (structural "normal")
    amplitude_slow_ema: Ema,
    frequency_slow_ema: Ema,

    tick_count: usize,

    /// Cached last Hilbert metrics for diagnostics access.
    last_hilbert: Option<HilbertMetrics>,

    // Phase deceleration tracking
    prev_inst_phase: f64,
    phase_velocity_ema: Ema,
    prev_phase_velocity_ema: f64,

    config: SpectralEventConfig,
}

/// Output of the spectral event detector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectralEventState {
    /// Amplitude ratio: current / fast_ema (>1 = spike).
    pub amplitude_ratio: f64,
    /// Frequency ratio: current / fast_ema (>1 = elevated trading frequency).
    pub frequency_ratio: f64,
    /// Amplitude intensity: ratio-of-ratios (current/fast)*(current/slow).
    pub amplitude_intensity: f64,
    /// Frequency intensity: ratio-of-ratios.
    pub frequency_intensity: f64,
    /// Combined event intensity: max of amplitude and frequency intensity.
    pub event_intensity: f64,
    /// Event detected: intensity exceeds threshold.
    pub event_detected: bool,
    /// Hilbert phase coherence [0,1] (how structured the price cycle is).
    pub phase_coherence: f64,
    /// Raw instantaneous frequency from Hilbert.
    pub inst_frequency: f64,
    /// Raw amplitude from Hilbert.
    pub amplitude: f64,
    /// Instantaneous phase from Hilbert analytic signal.
    pub inst_phase: f64,
    /// Rate of phase change (phase velocity).
    pub phase_velocity: f64,
    /// EMA-smoothed phase velocity.
    pub phase_velocity_ema: f64,
    /// Phase is decelerating (reversal precursor).
    pub phase_decelerating: bool,
}

impl Default for SpectralEventState {
    fn default() -> Self {
        Self {
            amplitude_ratio: 1.0,
            frequency_ratio: 1.0,
            amplitude_intensity: 1.0,
            frequency_intensity: 1.0,
            event_intensity: 1.0,
            event_detected: false,
            phase_coherence: 0.0,
            inst_frequency: 0.0,
            amplitude: 0.0,
            inst_phase: 0.0,
            phase_velocity: 0.0,
            phase_velocity_ema: 0.0,
            phase_decelerating: false,
        }
    }
}

impl SpectralEventDetector {
    pub fn new(config: SpectralEventConfig) -> Self {
        let fast_window = config.fast_ema_window;
        let slow_window = config.slow_ema_window;
        let pv_window = config.phase_velocity_ema_window;
        Self {
            hilbert: HilbertTransform::new(),
            amplitude_fast_ema: Ema::new(fast_window),
            frequency_fast_ema: Ema::new(fast_window),
            amplitude_slow_ema: Ema::new(slow_window),
            frequency_slow_ema: Ema::new(slow_window),
            tick_count: 0,
            last_hilbert: None,
            prev_inst_phase: 0.0,
            phase_velocity_ema: Ema::new(pv_window),
            prev_phase_velocity_ema: 0.0,
            config,
        }
    }

    /// Update with the current price history slice.
    ///
    /// The slice should be the contiguous price_history (after make_contiguous).
    /// Returns the spectral event state with anomaly detection results.
    pub fn update(&mut self, prices: &[f64]) -> SpectralEventState {
        self.tick_count += 1;

        let hm = match self.hilbert.analyze(prices) {
            Some(hm) => hm,
            None => return SpectralEventState::default(),
        };

        let amplitude = hm.amplitude;
        let frequency = hm.inst_frequency.abs(); // Use absolute frequency

        // Update baselines
        self.amplitude_fast_ema.update(amplitude);
        self.amplitude_slow_ema.update(amplitude);
        self.frequency_fast_ema.update(frequency);
        self.frequency_slow_ema.update(frequency);

        // Phase deceleration tracking
        let inst_phase = hm.phase;
        // Skip phase velocity computation on tick 1 when prev_inst_phase is uninitialized (0.0)
        let phase_velocity = if self.tick_count <= 1 {
            0.0
        } else {
            let mut pv = inst_phase - self.prev_inst_phase;
            // Handle wrapping: phase is in [-pi, pi], so delta can wrap
            if pv > std::f64::consts::PI {
                pv -= 2.0 * std::f64::consts::PI;
            } else if pv < -std::f64::consts::PI {
                pv += 2.0 * std::f64::consts::PI;
            }
            pv
        };
        let pv_ema = self.phase_velocity_ema.update(phase_velocity);
        // Phase decelerating = EMA of phase velocity dropped significantly vs previous
        // Need enough data for EMA to be meaningful (fast_ema_window ticks)
        let phase_decelerating = if self.tick_count > self.config.fast_ema_window
            && self.prev_phase_velocity_ema.abs() > 1e-4
        {
            pv_ema.abs() < self.prev_phase_velocity_ema.abs() * 0.8
        } else {
            false
        };
        self.prev_phase_velocity_ema = pv_ema;
        self.prev_inst_phase = inst_phase;

        // Cache for diagnostics
        let mut state = self.compute_state(&hm, amplitude, frequency);
        state.inst_phase = inst_phase;
        state.phase_velocity = phase_velocity;
        state.phase_velocity_ema = pv_ema;
        state.phase_decelerating = phase_decelerating;
        self.last_hilbert = Some(hm);
        state
    }

    fn compute_state(
        &self,
        hm: &HilbertMetrics,
        amplitude: f64,
        frequency: f64,
    ) -> SpectralEventState {
        // During warmup, don't fire events
        if self.tick_count < self.config.min_warmup_ticks {
            return SpectralEventState {
                phase_coherence: hm.phase_coherence,
                inst_frequency: hm.inst_frequency,
                amplitude,
                ..SpectralEventState::default()
            };
        }

        // Floor baselines to prevent division by near-zero
        let amp_fast = self
            .amplitude_fast_ema
            .value
            .max(self.config.baseline_floor);
        let amp_slow = self
            .amplitude_slow_ema
            .value
            .max(self.config.baseline_floor);
        let freq_fast = self
            .frequency_fast_ema
            .value
            .max(self.config.baseline_floor);
        let freq_slow = self
            .frequency_slow_ema
            .value
            .max(self.config.baseline_floor);

        // Ratios vs fast baseline
        let amplitude_ratio = amplitude / amp_fast;
        let frequency_ratio = frequency / freq_fast;

        // Ratio-of-ratios: unusual at BOTH local and structural timescales
        let amplitude_intensity = (amplitude / amp_fast) * (amplitude / amp_slow);
        let frequency_intensity = (frequency / freq_fast) * (frequency / freq_slow);

        // Combined intensity: either amplitude spike OR frequency elevation can trigger
        let event_intensity = amplitude_intensity.max(frequency_intensity);

        let event_detected = event_intensity > self.config.event_threshold;

        SpectralEventState {
            amplitude_ratio,
            frequency_ratio,
            amplitude_intensity,
            frequency_intensity,
            event_intensity,
            event_detected,
            phase_coherence: hm.phase_coherence,
            inst_frequency: hm.inst_frequency,
            amplitude,
            ..SpectralEventState::default()
        }
    }

    /// Access the last Hilbert metrics (for diagnostics compatibility).
    pub fn last_hilbert_metrics(&self) -> Option<&HilbertMetrics> {
        self.last_hilbert.as_ref()
    }

    /// Current phase coherence (for downstream conditioning, e.g., Hurst reversion weight).
    pub fn phase_coherence(&self) -> f64 {
        self.last_hilbert
            .as_ref()
            .map(|h| h.phase_coherence)
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn default_config() -> SpectralEventConfig {
        SpectralEventConfig::default()
    }

    fn sine_prices(n: usize, freq: f64, amplitude: f64, offset: f64) -> Vec<f64> {
        (0..n)
            .map(|i| offset + amplitude * (2.0 * PI * freq * i as f64).sin())
            .collect()
    }

    #[test]
    fn test_no_event_on_stable_sine() {
        let mut det = SpectralEventDetector::new(default_config());
        // Build up stable baseline with consistent sine
        let prices = sine_prices(200, 0.05, 1.0, 100.0);
        let mut last_state = SpectralEventState::default();
        for i in 16..prices.len() {
            last_state = det.update(&prices[..=i]);
        }
        assert!(
            !last_state.event_detected,
            "stable sine should not trigger event, intensity={}",
            last_state.event_intensity
        );
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_detects_amplitude_spike() {
        let mut det = SpectralEventDetector::new(default_config());
        // Stable baseline — long enough to exceed warmup (200 ticks)
        let mut prices = sine_prices(300, 0.05, 1.0, 100.0);
        for i in 16..prices.len() {
            det.update(&prices[..=i]);
        }
        // Inject a spike: amplitude jumps 10x
        let spike_prices = sine_prices(50, 0.05, 10.0, 100.0);
        prices.extend_from_slice(&spike_prices);

        let mut max_intensity = 0.0_f64;
        for i in 300..prices.len() {
            let start = i.saturating_sub(200);
            let state = det.update(&prices[start..=i]);
            max_intensity = max_intensity.max(state.amplitude_intensity);
        }
        assert!(
            max_intensity > 2.0,
            "amplitude spike should elevate intensity, got {max_intensity}"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_detects_frequency_elevation() {
        // Use shorter fast EMA so the ratio-of-ratios is more sensitive
        let config = SpectralEventConfig {
            fast_ema_window: 20,
            ..default_config()
        };
        let mut det = SpectralEventDetector::new(config);
        // Stable baseline: slow oscillation
        let mut prices = sine_prices(200, 0.02, 1.0, 100.0);
        for i in 16..prices.len() {
            det.update(&prices[..=i]);
        }
        // Inject high-frequency trading: frequency jumps 10x
        let hf_prices = sine_prices(80, 0.20, 1.0, 100.0);
        prices.extend_from_slice(&hf_prices);

        let mut max_freq_intensity = 0.0_f64;
        for i in 200..prices.len() {
            let start = i.saturating_sub(200);
            let state = det.update(&prices[start..=i]);
            max_freq_intensity = max_freq_intensity.max(state.frequency_intensity);
        }
        assert!(
            max_freq_intensity > 1.0,
            "frequency elevation should be detected, got {max_freq_intensity}"
        );
    }

    #[test]
    fn test_warmup_suppresses_events() {
        let config = SpectralEventConfig {
            min_warmup_ticks: 50,
            ..default_config()
        };
        let mut det = SpectralEventDetector::new(config);
        // Even with wild data during warmup, no events
        let prices = sine_prices(60, 0.05, 10.0, 100.0);
        for i in 16..50 {
            let state = det.update(&prices[..=i]);
            assert!(!state.event_detected, "should not fire during warmup");
        }
    }

    #[test]
    fn test_phase_coherence_exposed() {
        let mut det = SpectralEventDetector::new(default_config());
        let prices = sine_prices(128, 0.05, 1.0, 100.0);
        det.update(&prices);
        assert!(
            det.phase_coherence() > 0.0,
            "coherence should be available after update"
        );
    }

    #[test]
    fn test_hilbert_metrics_cached() {
        let mut det = SpectralEventDetector::new(default_config());
        let prices = sine_prices(64, 0.05, 1.0, 100.0);
        det.update(&prices);
        assert!(
            det.last_hilbert_metrics().is_some(),
            "Hilbert metrics should be cached after update"
        );
    }

    #[test]
    fn test_event_intensity_ratio_of_ratios() {
        let mut det = SpectralEventDetector::new(default_config());
        // Build baseline
        let prices = sine_prices(200, 0.05, 1.0, 100.0);
        for i in 16..prices.len() {
            det.update(&prices[..=i]);
        }
        // At steady state, intensity should be near 1.0 (current ≈ baselines)
        let state = det.update(&prices);
        assert!(
            (state.amplitude_intensity - 1.0).abs() < 1.0,
            "steady state intensity should be near 1.0, got {}",
            state.amplitude_intensity
        );
    }

    #[test]
    fn test_phase_wrap_boundary() {
        // Feed prices that cause phase angle to wrap around +/- pi.
        // Verify detector handles wrap correctly (no NaN, no spurious spikes).
        let mut det = SpectralEventDetector::new(default_config());
        // A rapidly oscillating sine produces phase that wraps frequently.
        let prices = sine_prices(300, 0.45, 1.0, 100.0);
        let mut any_nan = false;
        for i in 16..prices.len() {
            let state = det.update(&prices[..=i]);
            if state.phase_velocity.is_nan() || state.phase_velocity_ema.is_nan() {
                any_nan = true;
            }
        }
        assert!(
            !any_nan,
            "phase velocity should not be NaN even with rapid phase wrapping"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore)]
    fn test_deceleration_fewer_on_calm_than_reversal() {
        // Comparative: on a steady sine, deceleration should fire LESS than
        // on a sine that abruptly changes frequency (simulating reversal).

        // Calm baseline: stable sine
        let mut det_calm = SpectralEventDetector::new(default_config());
        let calm_prices = sine_prices(300, 0.05, 1.0, 100.0);
        let mut calm_decel = 0;
        for i in 16..calm_prices.len() {
            let state = det_calm.update(&calm_prices[..=i]);
            if state.phase_decelerating {
                calm_decel += 1;
            }
        }

        // Reversal scenario: sine that abruptly changes frequency mid-way
        let mut det_rev = SpectralEventDetector::new(default_config());
        let mut rev_prices = sine_prices(150, 0.05, 1.0, 100.0);
        // Abrupt frequency shift = phase deceleration
        rev_prices.extend(sine_prices(150, 0.20, 1.0, 100.0));
        let mut rev_decel = 0;
        for i in 16..rev_prices.len() {
            let state = det_rev.update(&rev_prices[..=i]);
            if state.phase_decelerating {
                rev_decel += 1;
            }
        }

        assert!(
            rev_decel > calm_decel,
            "reversal scenario should produce more deceleration signals than calm: reversal={}, calm={}",
            rev_decel,
            calm_decel,
        );
    }
}
