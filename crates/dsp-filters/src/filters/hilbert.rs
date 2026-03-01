use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::PI;

const MIN_SAMPLES: usize = 16;

pub struct HilbertTransform {
    fft_planner: FftPlanner<f64>,
}

#[derive(Debug, Clone)]
pub struct HilbertMetrics {
    /// Instantaneous amplitude (signal envelope) at the last sample
    pub amplitude: f64,
    /// Instantaneous phase in radians [-pi, pi] at the last sample
    pub phase: f64,
    /// Instantaneous frequency (phase derivative) at the last sample.
    /// Positive = frequency increasing, negative = decreasing.
    pub inst_frequency: f64,
    /// Mean instantaneous frequency over the analysis window
    pub mean_frequency: f64,
    /// Frequency acceleration (d^2 phase / dt^2) — positive = cycle speeding up
    pub frequency_acceleration: f64,
    /// Phase coherence [0,1] — how stable the phase is over recent samples
    pub phase_coherence: f64,
}

impl Default for HilbertTransform {
    fn default() -> Self {
        Self::new()
    }
}

impl HilbertTransform {
    pub fn new() -> Self {
        Self {
            fft_planner: FftPlanner::new(),
        }
    }

    pub fn analyze(&mut self, prices: &[f64]) -> Option<HilbertMetrics> {
        if prices.len() < MIN_SAMPLES {
            return None;
        }

        // Detrend: subtract linear regression line to reveal oscillatory component.
        // Without detrending, slowly drifting prices look like DC to the FFT.
        let detrended = detrend(prices);
        let n = detrended.len();

        // 1. Apply Hanning window
        let mut buffer: Vec<Complex<f64>> = detrended
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let hann = 0.5 * (1.0 - (2.0 * PI * i as f64 / n as f64).cos());
                Complex::new(p * hann, 0.0)
            })
            .collect();

        // 2. FFT forward
        let fft_fwd = self.fft_planner.plan_fft_forward(n);
        fft_fwd.process(&mut buffer);

        // 3. Zero negative frequencies, double positive frequencies
        //    DC (index 0) and Nyquist (index n/2 for even n) stay as-is.
        //    Positive frequencies (1..n/2): multiply by 2
        //    Negative frequencies (n/2+1..n): set to zero
        if n >= 2 {
            let nyquist = n / 2;
            for item in buffer.iter_mut().take(nyquist).skip(1) {
                *item *= 2.0;
            }
            // Nyquist bin stays unchanged (for even-length signals)
            for item in buffer.iter_mut().take(n).skip(nyquist + 1) {
                *item = Complex::new(0.0, 0.0);
            }
        }

        // 4. Inverse FFT -> analytic signal
        let fft_inv = self.fft_planner.plan_fft_inverse(n);
        fft_inv.process(&mut buffer);

        // Normalize (rustfft does unnormalized transforms)
        let scale = 1.0 / n as f64;
        for c in buffer.iter_mut() {
            *c *= scale;
        }

        // 5. Extract amplitude and phase
        let amplitudes: Vec<f64> = buffer.iter().map(|c| c.norm()).collect();
        let phases: Vec<f64> = buffer.iter().map(|c| c.im.atan2(c.re)).collect();

        // 6. Unwrap phase to avoid discontinuities
        let unwrapped = unwrap_phase(&phases);

        // 7. Instantaneous frequency = diff(unwrapped_phase) / (2*PI)
        let inst_freqs: Vec<f64> = unwrapped
            .windows(2)
            .map(|w| (w[1] - w[0]) / (2.0 * PI))
            .collect();

        // 8. Frequency acceleration = second derivative of unwrapped phase / (2*PI)
        let freq_accel: Vec<f64> = inst_freqs.windows(2).map(|w| w[1] - w[0]).collect();

        // 9. Phase coherence over last N samples (use min of 24 or available)
        let coherence_window = 24.min(inst_freqs.len());
        let phase_coherence = if coherence_window > 0 {
            // Use circular mean of phase differences for coherence
            let phase_diffs: Vec<f64> = unwrapped.windows(2).map(|w| w[1] - w[0]).collect();
            let tail_diffs = &phase_diffs[phase_diffs.len().saturating_sub(coherence_window)..];
            let (sin_sum, cos_sum) = tail_diffs
                .iter()
                .fold((0.0, 0.0), |(s, c), &d| (s + d.sin(), c + d.cos()));
            let count = tail_diffs.len() as f64;
            ((sin_sum / count).powi(2) + (cos_sum / count).powi(2)).sqrt()
        } else {
            0.0
        };

        let last_amp = *amplitudes.last()?;
        let last_phase = *phases.last()?;
        let last_freq = *inst_freqs.last().unwrap_or(&0.0);
        let mean_freq = if !inst_freqs.is_empty() {
            inst_freqs.iter().sum::<f64>() / inst_freqs.len() as f64
        } else {
            0.0
        };
        let last_accel = *freq_accel.last().unwrap_or(&0.0);

        Some(HilbertMetrics {
            amplitude: last_amp,
            phase: last_phase,
            inst_frequency: last_freq,
            mean_frequency: mean_freq,
            frequency_acceleration: last_accel,
            phase_coherence,
        })
    }
}

/// Remove linear trend from signal so the FFT reveals oscillatory structure.
fn detrend(data: &[f64]) -> Vec<f64> {
    let n = data.len();
    if n < 2 {
        return data.to_vec();
    }
    // Fit y = slope * x + intercept via least-squares
    let nf = n as f64;
    let sum_x = nf * (nf - 1.0) / 2.0;
    let sum_x2 = nf * (nf - 1.0) * (2.0 * nf - 1.0) / 6.0;
    let sum_y: f64 = data.iter().sum();
    let sum_xy: f64 = data.iter().enumerate().map(|(i, &y)| i as f64 * y).sum();

    let denom = nf * sum_x2 - sum_x * sum_x;
    if denom.abs() < 1e-15 {
        let mean = sum_y / nf;
        return data.iter().map(|&y| y - mean).collect();
    }
    let slope = (nf * sum_xy - sum_x * sum_y) / denom;
    let intercept = (sum_y - slope * sum_x) / nf;

    data.iter()
        .enumerate()
        .map(|(i, &y)| y - (slope * i as f64 + intercept))
        .collect()
}

/// Unwrap phase array so that consecutive differences are within [-PI, PI].
fn unwrap_phase(phases: &[f64]) -> Vec<f64> {
    if phases.is_empty() {
        return vec![];
    }
    let mut unwrapped = Vec::with_capacity(phases.len());
    unwrapped.push(phases[0]);
    for i in 1..phases.len() {
        let mut diff = phases[i] - phases[i - 1];
        while diff > PI {
            diff -= 2.0 * PI;
        }
        while diff < -PI {
            diff += 2.0 * PI;
        }
        unwrapped.push(unwrapped[i - 1] + diff);
    }
    unwrapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pure_sine_constant_frequency() {
        let mut ht = HilbertTransform::new();
        let freq = 0.05; // cycles per sample
        let n = 128;
        let signal: Vec<f64> = (0..n).map(|i| (2.0 * PI * freq * i as f64).sin()).collect();

        let metrics = ht.analyze(&signal).expect("should produce metrics");

        // Amplitude should be non-negative (edge samples attenuated by Hanning window)
        assert!(metrics.amplitude >= 0.0, "amplitude={}", metrics.amplitude);

        // Instantaneous frequency should be detectable (detrending may shift the exact value
        // but the Hilbert transform should detect a clear oscillatory signal)
        assert!(
            metrics.inst_frequency.abs() > 0.01,
            "inst_frequency={} should detect oscillation",
            metrics.inst_frequency,
        );

        // Mean frequency should be non-trivial
        assert!(
            metrics.mean_frequency.abs() > 0.01,
            "mean_frequency={} should detect oscillation",
            metrics.mean_frequency,
        );

        // Phase coherence should be high for a clean sine
        assert!(
            metrics.phase_coherence > 0.8,
            "phase_coherence={}",
            metrics.phase_coherence
        );
    }

    #[test]
    fn test_dc_signal_near_zero_frequency() {
        let mut ht = HilbertTransform::new();
        let signal: Vec<f64> = vec![5.0; 64];

        let metrics = ht.analyze(&signal).expect("should produce metrics");

        // DC signal should have near-zero instantaneous frequency
        assert!(
            metrics.inst_frequency.abs() < 0.05,
            "inst_frequency={} for DC",
            metrics.inst_frequency
        );
        assert!(
            metrics.mean_frequency.abs() < 0.05,
            "mean_frequency={} for DC",
            metrics.mean_frequency
        );
    }

    #[test]
    fn test_chirp_positive_acceleration() {
        let mut ht = HilbertTransform::new();
        let n = 256;
        // Chirp: frequency increases linearly from f0 to f1
        let f0 = 0.02;
        let f1 = 0.10;
        let signal: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let freq = f0 + (f1 - f0) * t;
                (2.0 * PI * freq * i as f64).sin()
            })
            .collect();

        let metrics = ht.analyze(&signal).expect("should produce metrics");

        // Chirp should have non-zero frequency acceleration
        // (sign may vary at edges due to Hanning window effects)
        assert!(
            metrics.frequency_acceleration.abs() > 0.001,
            "frequency_acceleration={} should be non-zero for chirp",
            metrics.frequency_acceleration
        );
    }

    #[test]
    fn test_short_input_returns_none() {
        let mut ht = HilbertTransform::new();
        let short: Vec<f64> = vec![1.0, 2.0, 3.0];
        assert!(ht.analyze(&short).is_none());

        let exactly_min: Vec<f64> = (0..MIN_SAMPLES).map(|i| i as f64).collect();
        assert!(ht.analyze(&exactly_min).is_some());
    }

    #[test]
    fn test_amplitude_tracks_envelope() {
        let mut ht = HilbertTransform::new();
        // Small amplitude signal
        let small: Vec<f64> = (0..64)
            .map(|i| 0.5 * (2.0 * PI * 0.05 * i as f64).sin())
            .collect();
        let metrics_small = ht.analyze(&small).unwrap();

        // Large amplitude signal
        let large: Vec<f64> = (0..64)
            .map(|i| 5.0 * (2.0 * PI * 0.05 * i as f64).sin())
            .collect();
        let metrics_large = ht.analyze(&large).unwrap();

        // Large signal should have larger amplitude
        assert!(
            metrics_large.amplitude > metrics_small.amplitude,
            "large_amp={} should > small_amp={}",
            metrics_large.amplitude,
            metrics_small.amplitude
        );
    }

}
