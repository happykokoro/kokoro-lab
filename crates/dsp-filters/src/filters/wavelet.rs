use rustfft::num_complex::Complex;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub struct WaveletAnalyzer {
    scales: Vec<f64>,
    omega0: f64,
    trend_freq_threshold: f64,
}

impl WaveletAnalyzer {
    pub fn new() -> Self {
        Self::with_params(6.0, 0.1)
    }

    pub fn with_params(omega0: f64, trend_freq_threshold: f64) -> Self {
        let scales: Vec<f64> = (0..20)
            .map(|i| 2.0_f64.powf(1.0 + i as f64 * 0.3))
            .collect();

        Self {
            scales,
            omega0,
            trend_freq_threshold,
        }
    }

    fn scale_to_frequency(&self, scale: f64) -> f64 {
        self.omega0 / (2.0 * PI * scale)
    }

    pub fn cwt(&self, signal: &[f64]) -> WaveletSpectrum {
        let mut coefficients = vec![vec![0.0; signal.len()]; self.scales.len()];

        for (scale_idx, &scale) in self.scales.iter().enumerate() {
            for (time_idx, coeff_val) in coefficients[scale_idx].iter_mut().enumerate() {
                let coeff = self.morlet_convolution(signal, scale, time_idx);
                *coeff_val = coeff.norm();
            }
        }

        WaveletSpectrum {
            coefficients,
            scales: self.scales.clone(),
            time_points: (0..signal.len()).collect(),
        }
    }

    fn morlet_convolution(&self, signal: &[f64], scale: f64, center: usize) -> Complex<f64> {
        let omega0 = self.omega0;
        let mut sum = Complex::new(0.0, 0.0);

        let radius = (5.0 * scale) as usize;
        let start = center.saturating_sub(radius);
        let end = (center + radius).min(signal.len());

        for (t, &sample) in signal.iter().enumerate().take(end).skip(start) {
            let tau = (t as f64 - center as f64) / scale;
            let wavelet = self.morlet_wavelet(tau, omega0);
            sum += wavelet * sample;
        }

        sum / (PI.powf(0.25) * scale.sqrt())
    }

    fn morlet_wavelet(&self, t: f64, omega0: f64) -> Complex<f64> {
        let envelope = (-t.powi(2) / 2.0).exp();
        let carrier = Complex::new((omega0 * t).cos(), (omega0 * t).sin());
        carrier * envelope
    }

    pub fn detect_regime_changes(&self, spectrum: &WaveletSpectrum) -> Vec<RegimeChange> {
        let mut changes = Vec::new();
        let window = 5;

        if spectrum.time_points.len() <= 2 * window {
            return changes;
        }

        for time_idx in window..spectrum.time_points.len() - window {
            let power_before: f64 = self
                .scales
                .iter()
                .enumerate()
                .map(|(s, _)| {
                    spectrum.coefficients[s][time_idx - window..time_idx]
                        .iter()
                        .sum::<f64>()
                })
                .sum();

            let power_after: f64 = self
                .scales
                .iter()
                .enumerate()
                .map(|(s, _)| {
                    spectrum.coefficients[s][time_idx..time_idx + window]
                        .iter()
                        .sum::<f64>()
                })
                .sum();

            if power_before == 0.0 {
                continue;
            }

            let ratio = power_after / power_before;

            if ratio > 2.0 {
                changes.push(RegimeChange {
                    timestamp: time_idx,
                    change_type: RegimeType::VolatilityIncrease,
                    magnitude: ratio,
                });
            } else if ratio < 0.5 {
                changes.push(RegimeChange {
                    timestamp: time_idx,
                    change_type: RegimeType::VolatilityDecrease,
                    magnitude: 1.0 / ratio,
                });
            }
        }

        changes
    }

    pub fn classify_regime(&self, spectrum: &WaveletSpectrum, time_idx: usize) -> MarketRegime {
        if time_idx >= spectrum.time_points.len() {
            return MarketRegime::Unknown;
        }

        let mut scale_powers: Vec<f64> = self
            .scales
            .iter()
            .enumerate()
            .map(|(s, _)| spectrum.coefficients[s][time_idx])
            .collect();

        let total_power: f64 = scale_powers.iter().sum();
        if total_power == 0.0 {
            return MarketRegime::Unknown;
        }

        for p in &mut scale_powers {
            *p /= total_power;
        }

        let mut low_freq_power = 0.0;
        let mut high_freq_power = 0.0;
        for (idx, &scale) in self.scales.iter().enumerate() {
            if self.scale_to_frequency(scale) < self.trend_freq_threshold {
                low_freq_power += scale_powers[idx];
            } else {
                high_freq_power += scale_powers[idx];
            }
        }

        if low_freq_power > 0.6 {
            MarketRegime::Trending
        } else if high_freq_power > 0.7 {
            MarketRegime::Volatile
        } else {
            MarketRegime::Ranging
        }
    }
}

impl Default for WaveletAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct WaveletSpectrum {
    pub coefficients: Vec<Vec<f64>>,
    pub scales: Vec<f64>,
    pub time_points: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct RegimeChange {
    pub timestamp: usize,
    pub change_type: RegimeType,
    pub magnitude: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RegimeType {
    VolatilityIncrease,
    VolatilityDecrease,
    TrendReversal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MarketRegime {
    Trending,
    Ranging,
    Volatile,
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cwt_basic() {
        let analyzer = WaveletAnalyzer::new();
        let signal: Vec<f64> = (0..64)
            .map(|i| (2.0 * PI * i as f64 / 16.0).sin())
            .collect();

        let spectrum = analyzer.cwt(&signal);
        assert_eq!(spectrum.coefficients.len(), 20);
        assert_eq!(spectrum.coefficients[0].len(), 64);
    }

    #[test]
    fn test_market_regime_serialization() {
        let regime = MarketRegime::Trending;
        let json = serde_json::to_string(&regime).unwrap();
        assert_eq!(json, "\"Trending\"");
    }

    #[test]
    fn test_scale_to_frequency_decreases() {
        let analyzer = WaveletAnalyzer::new();
        let freqs: Vec<f64> = analyzer
            .scales
            .iter()
            .map(|&s| analyzer.scale_to_frequency(s))
            .collect();
        for i in 1..freqs.len() {
            assert!(
                freqs[i] < freqs[i - 1],
                "frequency should decrease with scale"
            );
        }
    }

    #[test]
    fn test_regime_low_frequency_signal() {
        let analyzer = WaveletAnalyzer::new();
        // Slow sine wave: period=50 samples → freq≈0.02 Hz (below 0.1 threshold)
        let signal: Vec<f64> = (0..256)
            .map(|i| (2.0 * PI * i as f64 / 50.0).sin())
            .collect();
        let spectrum = analyzer.cwt(&signal);
        let regime = analyzer.classify_regime(&spectrum, 128);
        assert_eq!(regime, MarketRegime::Trending);
    }

    #[test]
    fn test_regime_high_frequency_signal() {
        let analyzer = WaveletAnalyzer::new();
        // Fast sine wave: period=4 samples → freq≈0.25 Hz (above 0.1 threshold)
        let signal: Vec<f64> = (0..256)
            .map(|i| (2.0 * PI * i as f64 / 4.0).sin())
            .collect();
        let spectrum = analyzer.cwt(&signal);
        let regime = analyzer.classify_regime(&spectrum, 128);
        assert_eq!(regime, MarketRegime::Volatile);
    }

    #[test]
    fn test_configurable_frequency_threshold() {
        let tight = WaveletAnalyzer::with_params(6.0, 0.05);
        let loose = WaveletAnalyzer::with_params(6.0, 0.2);
        assert!((tight.trend_freq_threshold - 0.05).abs() < f64::EPSILON);
        assert!((loose.trend_freq_threshold - 0.2).abs() < f64::EPSILON);
    }
}
