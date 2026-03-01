use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::PI;

const MIN_SAMPLES: usize = 32;

pub struct MellinTransform {
    fft_planner: FftPlanner<f64>,
    window_size: usize,
    num_log_bins: usize,
}

#[derive(Debug, Clone)]
pub struct MellinSpectrum {
    /// Scale-invariant power spectrum (magnitudes in Mellin domain)
    pub coefficients: Vec<f64>,
    /// Dominant scale-invariant period (if any pattern detected)
    pub dominant_scale: Option<f64>,
    /// Pattern strength [0,1] — how much energy is concentrated in peaks vs noise
    pub pattern_strength: f64,
    /// Self-similarity score [0,1] — high means the signal repeats at different scales
    pub self_similarity: f64,
    /// Scale entropy — low means dominated by one scale, high means broadband
    pub scale_entropy: f64,
}

impl Default for MellinTransform {
    fn default() -> Self {
        Self::new()
    }
}

impl MellinTransform {
    pub fn new() -> Self {
        Self::with_params(64, 64)
    }

    pub fn with_params(window_size: usize, num_log_bins: usize) -> Self {
        Self {
            fft_planner: FftPlanner::new(),
            window_size,
            num_log_bins,
        }
    }

    pub fn analyze(&mut self, prices: &[f64]) -> Option<MellinSpectrum> {
        if prices.len() < MIN_SAMPLES {
            return None;
        }

        // Reject non-positive prices
        if prices.iter().any(|&p| p <= 0.0 || !p.is_finite()) {
            return None;
        }

        let n = prices.len().min(self.window_size);
        let tail = &prices[prices.len() - n..];

        // Step 1: Convert to log-prices
        let log_prices: Vec<f64> = tail.iter().map(|&p| p.ln()).collect();

        // Step 1b: Detrend log-prices to remove slow drift.
        // Without detrending, nearly constant log-prices put all energy at DC.
        let detrended = detrend_signal(&log_prices);

        // Step 2: Resample onto uniform log-time grid
        let resampled = self.log_resample(&detrended);

        // Step 3: Apply Hanning window
        let windowed: Vec<Complex<f64>> = resampled
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let hann = 0.5 * (1.0 - (2.0 * PI * i as f64 / resampled.len() as f64).cos());
                Complex::new(v * hann, 0.0)
            })
            .collect();

        // Step 4: FFT → Mellin coefficients
        let mut buffer = windowed;
        let fft = self.fft_planner.plan_fft_forward(buffer.len());
        fft.process(&mut buffer);

        // Step 5: Power spectrum (first half only — symmetric)
        let half = buffer.len() / 2;
        let psd: Vec<f64> = buffer.iter().take(half).map(|c| c.norm_sqr()).collect();

        if psd.is_empty() {
            return None;
        }

        // Step 6: Find dominant scale via peak detection
        let total_power: f64 = psd.iter().sum();
        let dominant_scale = self.find_dominant_scale(&psd);

        // Step 7: pattern_strength = peak_power / total_power
        let peak_power = dominant_scale
            .map(|(idx, _)| {
                // Sum power in a small window around the peak
                let lo = idx.saturating_sub(1);
                let hi = (idx + 2).min(psd.len());
                psd[lo..hi].iter().sum::<f64>()
            })
            .unwrap_or(0.0);

        let pattern_strength = if total_power > 0.0 {
            (peak_power / total_power).min(1.0)
        } else {
            0.0
        };

        // Step 8: self_similarity = autocorrelation of power spectrum at lag 1
        let self_similarity = autocorrelation_lag1(&psd);

        // Step 9: scale_entropy = Shannon entropy of normalized power spectrum
        let scale_entropy = shannon_entropy(&psd);

        Some(MellinSpectrum {
            coefficients: psd,
            dominant_scale: dominant_scale.map(|(_, scale)| scale),
            pattern_strength,
            self_similarity,
            scale_entropy,
        })
    }

    /// Resample signal onto a uniform log-time grid.
    /// Index k maps to original index: N * exp(k * ln(N) / num_log_bins) / N,
    /// with linear interpolation between samples.
    fn log_resample(&self, signal: &[f64]) -> Vec<f64> {
        let n = signal.len();
        let bins = self.num_log_bins;
        let ln_n = (n as f64).ln();

        (0..bins)
            .map(|k| {
                // Map bin k to a fractional index in [0, N-1]
                let frac = (k as f64 * ln_n / bins as f64).exp();
                // frac ranges from exp(0)=1 to exp(ln_n)=N, map to [0, N-1]
                let idx = (frac - 1.0).clamp(0.0, (n - 1) as f64);
                let lo = idx.floor() as usize;
                let hi = (lo + 1).min(n - 1);
                let t = idx - lo as f64;
                signal[lo] * (1.0 - t) + signal[hi] * t
            })
            .collect()
    }

    /// Find dominant peak in power spectrum, skipping DC component.
    /// Returns (peak_index, scale_period) or None.
    fn find_dominant_scale(&self, psd: &[f64]) -> Option<(usize, f64)> {
        if psd.len() < 3 {
            return None;
        }

        // Compute mean power (excluding DC at index 0) for significance threshold
        let non_dc = &psd[1..];
        let mean_power = non_dc.iter().sum::<f64>() / non_dc.len().max(1) as f64;

        let mut best: Option<(usize, f64)> = None;

        // Local peak = exceeds immediate neighbors (±1) and above mean power
        for i in 1..psd.len() - 1 {
            if psd[i] > psd[i - 1] && psd[i] > psd[i + 1] && psd[i] > mean_power {
                let scale = self.num_log_bins as f64 / i as f64;
                match best {
                    None => best = Some((i, scale)),
                    Some((best_idx, _)) if psd[i] > psd[best_idx] => {
                        best = Some((i, scale));
                    }
                    _ => {}
                }
            }
        }

        best
    }
}

/// Remove linear trend from signal to reveal oscillatory structure.
fn detrend_signal(data: &[f64]) -> Vec<f64> {
    let n = data.len();
    if n < 2 {
        return data.to_vec();
    }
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

/// Autocorrelation at lag 1, normalized to [0, 1].
fn autocorrelation_lag1(series: &[f64]) -> f64 {
    if series.len() < 2 {
        return 0.0;
    }

    let n = series.len();
    let mean = series.iter().sum::<f64>() / n as f64;

    let mut numerator = 0.0;
    let mut denominator = 0.0;

    for i in 0..n {
        let d = series[i] - mean;
        denominator += d * d;
        if i < n - 1 {
            numerator += d * (series[i + 1] - mean);
        }
    }

    if denominator == 0.0 {
        return 0.0;
    }

    // Clamp to [0, 1] — negative autocorrelation maps to 0 for our purposes
    (numerator / denominator).clamp(0.0, 1.0)
}

/// Shannon entropy of a power spectrum (treated as probability distribution).
fn shannon_entropy(psd: &[f64]) -> f64 {
    let total: f64 = psd.iter().sum();
    if total == 0.0 {
        return 0.0;
    }

    -psd.iter()
        .filter(|&&p| p > 0.0)
        .map(|&p| {
            let prob = p / total;
            prob * prob.ln()
        })
        .sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constant_price_near_zero_pattern_strength() {
        let mut mt = MellinTransform::new();
        let prices = vec![100.0; 64];
        let result = mt.analyze(&prices);
        // Constant signal after log → constant → windowed → only DC, no peaks
        // Should return Some but with near-zero pattern_strength
        if let Some(spectrum) = result {
            assert!(
                spectrum.pattern_strength < 0.1,
                "constant price should have near-zero pattern_strength, got {}",
                spectrum.pattern_strength
            );
        }
    }

    #[test]
    fn test_short_input_returns_none() {
        let mut mt = MellinTransform::new();
        let prices = vec![100.0; 10];
        assert!(mt.analyze(&prices).is_none());
    }

    #[test]
    fn test_negative_prices_returns_none() {
        let mut mt = MellinTransform::new();
        let prices: Vec<f64> = (0..64).map(|i| if i == 5 { -1.0 } else { 100.0 }).collect();
        assert!(mt.analyze(&prices).is_none());
    }

    #[test]
    fn test_zero_price_returns_none() {
        let mut mt = MellinTransform::new();
        let mut prices = vec![100.0; 64];
        prices[10] = 0.0;
        assert!(mt.analyze(&prices).is_none());
    }

    #[test]
    fn test_sine_in_log_space_has_dominant_scale() {
        let mut mt = MellinTransform::with_params(128, 128);
        // Create a sine wave in log-price space: prices = exp(sin(2*pi*t/period))
        let period = 20.0;
        let prices: Vec<f64> = (0..128)
            .map(|i| (2.0 * (2.0 * PI * i as f64 / period).sin()).exp())
            .collect();

        let spectrum = mt.analyze(&prices).expect("should produce spectrum");
        assert!(
            spectrum.dominant_scale.is_some(),
            "sine in log-space should yield a dominant scale"
        );
        assert!(
            spectrum.pattern_strength > 0.05,
            "sine should have noticeable pattern_strength, got {}",
            spectrum.pattern_strength
        );
    }

    #[test]
    fn test_self_similar_signal_high_self_similarity() {
        let mut mt = MellinTransform::with_params(128, 128);
        // Fractal-like: sum of sines at doubling frequencies (self-similar structure)
        let prices: Vec<f64> = (0..128)
            .map(|i| {
                let t = i as f64;
                let log_p = (2.0 * PI * t / 8.0).sin()
                    + 0.5 * (2.0 * PI * t / 16.0).sin()
                    + 0.25 * (2.0 * PI * t / 32.0).sin()
                    + 0.125 * (2.0 * PI * t / 64.0).sin();
                (log_p + 5.0).exp() // shift to positive
            })
            .collect();

        let spectrum = mt.analyze(&prices).expect("should produce spectrum");
        // Self-similar signals should have structured power spectrum → positive autocorrelation
        assert!(
            spectrum.self_similarity > 0.1,
            "fractal-like signal should have self_similarity > 0.1, got {}",
            spectrum.self_similarity
        );
    }

    #[test]
    fn test_random_noise_high_entropy() {
        let mut mt = MellinTransform::with_params(64, 64);
        // Pseudo-random prices using a simple LCG to avoid extra deps
        let mut seed: u64 = 42;
        let prices: Vec<f64> = (0..64)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                // Map to price range [50, 150]
                50.0 + (seed >> 33) as f64 / (u32::MAX as f64 / 100.0)
            })
            .collect();

        let spectrum = mt.analyze(&prices).expect("should produce spectrum");
        // Noise should have relatively high entropy (energy spread across frequencies)
        // and low self-similarity. With 32 frequency bins, entropy maxes at ln(32)≈3.47.
        assert!(
            spectrum.scale_entropy > 0.3,
            "random noise should have measurable scale_entropy, got {}",
            spectrum.scale_entropy
        );
    }

    #[test]
    fn test_scale_invariance_similar_spectra() {
        let mut mt = MellinTransform::with_params(64, 64);

        // Same pattern at two different price scales
        let pattern_low: Vec<f64> = (0..64)
            .map(|i| 85.0 * (1.0 + 0.1 * (2.0 * PI * i as f64 / 16.0).sin()))
            .collect();
        let pattern_high: Vec<f64> = (0..64)
            .map(|i| 200.0 * (1.0 + 0.1 * (2.0 * PI * i as f64 / 16.0).sin()))
            .collect();

        let spec_low = mt.analyze(&pattern_low).expect("low-scale spectrum");
        let spec_high = mt.analyze(&pattern_high).expect("high-scale spectrum");

        // Normalize both coefficient vectors and compare cosine similarity
        let norm_low: f64 = spec_low
            .coefficients
            .iter()
            .map(|x| x * x)
            .sum::<f64>()
            .sqrt();
        let norm_high: f64 = spec_high
            .coefficients
            .iter()
            .map(|x| x * x)
            .sum::<f64>()
            .sqrt();

        if norm_low > 0.0 && norm_high > 0.0 {
            let dot: f64 = spec_low
                .coefficients
                .iter()
                .zip(spec_high.coefficients.iter())
                .map(|(a, b)| a * b)
                .sum::<f64>();
            let cosine_sim = dot / (norm_low * norm_high);

            assert!(
                cosine_sim > 0.9,
                "same pattern at different scales should have similar Mellin spectra, cosine_sim={}",
                cosine_sim
            );
        }
    }
}
