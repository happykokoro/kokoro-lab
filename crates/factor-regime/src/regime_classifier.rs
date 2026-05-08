use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MarketRegime {
    Trending,
    Ranging,
    Volatile,
    Unknown,
}

pub struct RegimeClassifier {
    volatility_window: usize,
    trend_window: usize,
}

impl RegimeClassifier {
    pub fn new(volatility_window: usize, trend_window: usize) -> Self {
        Self {
            volatility_window,
            trend_window,
        }
    }

    pub fn classify(&self, prices: &[f64]) -> RegimeClassification {
        if prices.len() < 10 {
            return RegimeClassification {
                regime: MarketRegime::Unknown,
                confidence: 0.0,
                volatility: 0.0,
                trend_score: 0.0,
                mean_reversion_score: 0.0,
            };
        }

        let volatility = self.compute_volatility(prices);
        let trend_score = self.compute_trend_score(prices);
        let mean_reversion_score = self.compute_mean_reversion_score(prices);

        let regime = self.statistical_classify(volatility, trend_score);

        let confidence = if regime == MarketRegime::Unknown {
            0.0
        } else {
            0.6
        };

        RegimeClassification {
            regime,
            confidence,
            volatility,
            trend_score,
            mean_reversion_score,
        }
    }

    fn compute_volatility(&self, prices: &[f64]) -> f64 {
        let window = self.volatility_window.min(prices.len());
        let recent = &prices[prices.len() - window..];

        if recent.len() < 2 {
            return 0.0;
        }

        let returns: Vec<f64> = recent
            .windows(2)
            .map(|w| {
                if w[0] != 0.0 {
                    (w[1] - w[0]) / w[0]
                } else {
                    0.0
                }
            })
            .collect();

        if returns.is_empty() {
            return 0.0;
        }

        let mean = returns.iter().sum::<f64>() / returns.len() as f64;
        let variance =
            returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / returns.len() as f64;

        variance.sqrt()
    }

    fn compute_trend_score(&self, prices: &[f64]) -> f64 {
        let window = self.trend_window.min(prices.len());
        let recent = &prices[prices.len() - window..];

        if recent.len() < 2 {
            return 0.0;
        }

        let n = recent.len() as f64;
        let x_mean = (n - 1.0) / 2.0;
        let y_mean = recent.iter().sum::<f64>() / n;

        let mut num = 0.0;
        let mut den = 0.0;

        for (i, &price) in recent.iter().enumerate() {
            let x = i as f64 - x_mean;
            let y = price - y_mean;
            num += x * y;
            den += x * x;
        }

        if den == 0.0 || y_mean == 0.0 {
            return 0.0;
        }

        let slope = num / den;
        (slope / y_mean * 100.0).clamp(-1.0, 1.0)
    }

    fn compute_mean_reversion_score(&self, prices: &[f64]) -> f64 {
        if prices.len() < 20 {
            return 0.0;
        }

        let window = 20.min(prices.len());
        let recent = &prices[prices.len() - window..];

        let mean = recent.iter().sum::<f64>() / recent.len() as f64;
        let deviations: Vec<f64> = recent.iter().map(|&p| p - mean).collect();

        let mut cumulative = vec![0.0; deviations.len()];
        cumulative[0] = deviations[0];
        for i in 1..deviations.len() {
            cumulative[i] = cumulative[i - 1] + deviations[i];
        }

        let range = cumulative.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            - cumulative.iter().cloned().fold(f64::INFINITY, f64::min);

        let std_dev =
            (deviations.iter().map(|d| d.powi(2)).sum::<f64>() / deviations.len() as f64).sqrt();

        if std_dev == 0.0 {
            return 0.5;
        }

        let rs = range / std_dev;
        let n = recent.len() as f64;

        let hurst = if n > 2.0 && rs > 0.0 {
            rs.ln() / (n / 2.0).ln()
        } else {
            0.5
        };

        hurst.clamp(0.0, 1.0)
    }

    fn statistical_classify(&self, volatility: f64, trend_score: f64) -> MarketRegime {
        if trend_score.abs() > 0.5 {
            MarketRegime::Trending
        } else if volatility > 0.05 {
            MarketRegime::Volatile
        } else {
            MarketRegime::Ranging
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegimeClassification {
    pub regime: MarketRegime,
    pub confidence: f64,
    pub volatility: f64,
    pub trend_score: f64,
    pub mean_reversion_score: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_insufficient_data() {
        let classifier = RegimeClassifier::new(20, 50);
        let prices = vec![100.0; 5];
        let result = classifier.classify(&prices);
        assert_eq!(result.regime, MarketRegime::Unknown);
    }

    #[test]
    fn test_classify_trending_up() {
        let classifier = RegimeClassifier::new(20, 50);
        let prices: Vec<f64> = (0..100).map(|i| 100.0 + i as f64 * 2.0).collect();
        let result = classifier.classify(&prices);
        assert!(result.trend_score > 0.0);
    }

    #[test]
    fn test_classify_constant_prices() {
        let classifier = RegimeClassifier::new(20, 50);
        let prices = vec![100.0; 100];
        let result = classifier.classify(&prices);
        assert_eq!(result.volatility, 0.0);
        assert_eq!(result.trend_score, 0.0);
    }

    #[test]
    fn test_volatile_trend_classified_as_trending() {
        let classifier = RegimeClassifier::new(20, 50);
        let regime = classifier.statistical_classify(0.08, 0.7);
        assert_eq!(regime, MarketRegime::Trending);
    }

    #[test]
    fn test_mean_reversion_score_bounded() {
        let classifier = RegimeClassifier::new(20, 50);
        // Trending series: Hurst should be > 0.5
        let trending: Vec<f64> = (0..100).map(|i| 100.0 + i as f64 * 0.5).collect();
        let score = classifier.compute_mean_reversion_score(&trending);
        assert!((0.0..=1.0).contains(&score));
    }

    #[test]
    fn test_mean_reversion_score_insufficient_data() {
        let classifier = RegimeClassifier::new(20, 50);
        let prices = vec![100.0; 10];
        let score = classifier.compute_mean_reversion_score(&prices);
        assert_eq!(score, 0.0);
    }

    #[test]
    fn test_hurst_uses_corrected_formula() {
        let classifier = RegimeClassifier::new(20, 50);
        // For a strongly trending series, Hurst exponent should be well above 0.5
        let trending: Vec<f64> = (0..50).map(|i| 100.0 + i as f64 * 2.0).collect();
        let score = classifier.compute_mean_reversion_score(&trending);
        assert!(
            score > 0.5,
            "Trending series should have Hurst > 0.5, got {}",
            score
        );
    }

    #[test]
    fn test_constant_prices_mean_reversion() {
        let classifier = RegimeClassifier::new(20, 50);
        let prices = vec![100.0; 30];
        let score = classifier.compute_mean_reversion_score(&prices);
        // Constant prices → std_dev=0 → returns 0.5 (neutral)
        assert!((score - 0.5).abs() < 0.001);
    }
}
