use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::PI;

pub struct FrequencyAnalyzer {
    fft_planner: FftPlanner<f64>,
    window_size: usize,
}

impl FrequencyAnalyzer {
    pub fn new(window_size: usize) -> Self {
        Self {
            fft_planner: FftPlanner::new(),
            window_size,
        }
    }

    pub fn analyze_cycles(&mut self, prices: &[f64]) -> CycleAnalysis {
        if prices.len() < self.window_size {
            return CycleAnalysis::empty();
        }

        let windowed: Vec<Complex<f64>> = prices[prices.len() - self.window_size..]
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let hann = 0.5 * (1.0 - (2.0 * PI * i as f64 / self.window_size as f64).cos());
                Complex::new(p * hann, 0.0)
            })
            .collect();

        let mut buffer = windowed;
        let fft = self.fft_planner.plan_fft_forward(buffer.len());
        fft.process(&mut buffer);

        let psd: Vec<f64> = buffer
            .iter()
            .take(buffer.len() / 2)
            .map(|c| c.norm_sqr())
            .collect();

        let mut peaks = Vec::new();
        if psd.len() > 4 {
            for i in 2..psd.len() - 2 {
                if psd[i] > psd[i - 1]
                    && psd[i] > psd[i + 1]
                    && psd[i] > psd[i - 2]
                    && psd[i] > psd[i + 2]
                {
                    let period = self.window_size as f64 / i as f64;
                    let power = psd[i];
                    peaks.push((period, power));
                }
            }
        }

        peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        peaks.truncate(5);

        let dominant_periods: Vec<f64> = peaks.iter().map(|(p, _)| *p).collect();

        let total_power: f64 = psd.iter().sum();
        let peak_power: f64 = peaks.iter().map(|(_, p)| p).sum();
        let cycle_strength = if total_power > 0.0 {
            (peak_power / total_power).min(1.0)
        } else {
            0.0
        };

        CycleAnalysis {
            dominant_periods,
            cycle_strength,
            noise_floor: if !psd.is_empty() {
                psd.iter().sum::<f64>() / psd.len() as f64
            } else {
                0.0
            },
            spectral_entropy: calculate_spectral_entropy(&psd),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CycleAnalysis {
    pub dominant_periods: Vec<f64>,
    pub cycle_strength: f64,
    pub noise_floor: f64,
    pub spectral_entropy: f64,
}

impl CycleAnalysis {
    pub fn empty() -> Self {
        Self {
            dominant_periods: vec![],
            cycle_strength: 0.0,
            noise_floor: 0.0,
            spectral_entropy: 0.0,
        }
    }
}

fn calculate_spectral_entropy(psd: &[f64]) -> f64 {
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
    fn test_cycle_detection() {
        let mut analyzer = FrequencyAnalyzer::new(128);
        let signal: Vec<f64> = (0..256)
            .map(|i| (2.0 * PI * i as f64 / 20.0).sin())
            .collect();

        let analysis = analyzer.analyze_cycles(&signal);
        assert!(!analysis.dominant_periods.is_empty());
    }

    #[test]
    fn test_empty_on_insufficient_data() {
        let mut analyzer = FrequencyAnalyzer::new(128);
        let short_signal: Vec<f64> = (0..10).map(|i| i as f64).collect();
        let analysis = analyzer.analyze_cycles(&short_signal);
        assert!(analysis.dominant_periods.is_empty());
    }
}
