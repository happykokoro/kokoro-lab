use serde::{Deserialize, Serialize};

/// A sentiment measurement for a given token symbol from a single source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentimentScore {
    /// Token symbol (e.g. "SOL", "BONK").
    pub symbol: String,
    /// Fraction of messages classified as positive (0.0–1.0).
    pub positive_ratio: f64,
    /// Fraction of messages classified as negative (0.0–1.0).
    pub negative_ratio: f64,
    /// Fraction of messages classified as neutral (0.0–1.0).
    pub neutral_ratio: f64,
    /// Total number of messages in the observation window.
    pub message_volume: u64,
    /// Rate of new messages per minute (velocity indicator).
    pub velocity: f64,
    /// Data source that produced this score.
    pub source: SentimentSource,
    /// Unix timestamp of observation.
    pub timestamp: i64,
}

impl SentimentScore {
    /// Net sentiment score in [-1, +1]. Positive means bullish leaning.
    pub fn net_sentiment(&self) -> f64 {
        self.positive_ratio - self.negative_ratio
    }

    /// True if message volume is above a simple threshold (crude spike detector).
    pub fn is_volume_spike(&self, baseline: u64) -> bool {
        baseline > 0 && self.message_volume > baseline * 3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SentimentSource {
    Twitter,
    Discord,
    Telegram,
    Aggregated,
}

/// Simple rule-based sentiment classifier for a single message.
/// Returns (positive_score, negative_score, neutral_score).
pub fn classify_text(text: &str) -> (f64, f64, f64) {
    let lower = text.to_lowercase();

    let positive_words = [
        "bullish",
        "moon",
        "pump",
        "buy",
        "long",
        "up",
        "gain",
        "profit",
        "ath",
        "breakout",
        "surge",
        "skyrocket",
        "hodl",
        "accumulate",
        "strong",
        "great",
        "excellent",
        "amazing",
        "love",
        "🚀",
        "💎",
        "🔥",
    ];
    let negative_words = [
        "bearish", "dump", "sell", "short", "down", "loss", "crash", "rug", "scam", "dead", "rekt",
        "falling", "drop", "collapse", "weak", "terrible", "awful", "hate", "💀", "📉", "🩸",
    ];

    let pos_count = positive_words.iter().filter(|w| lower.contains(*w)).count() as f64;
    let neg_count = negative_words.iter().filter(|w| lower.contains(*w)).count() as f64;

    let total = pos_count + neg_count;
    if total < 0.5 {
        return (0.0, 0.0, 1.0);
    }

    let positive = pos_count / (total + 1.0);
    let negative = neg_count / (total + 1.0);
    let neutral = 1.0 - positive - negative;

    (positive, negative, neutral.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_net_sentiment() {
        let score = SentimentScore {
            symbol: "SOL".into(),
            positive_ratio: 0.7,
            negative_ratio: 0.2,
            neutral_ratio: 0.1,
            message_volume: 100,
            velocity: 5.0,
            source: SentimentSource::Twitter,
            timestamp: 0,
        };
        assert!((score.net_sentiment() - 0.5).abs() < 0.001);
    }

    #[test]
    fn test_volume_spike() {
        let score = SentimentScore {
            symbol: "SOL".into(),
            positive_ratio: 0.5,
            negative_ratio: 0.3,
            neutral_ratio: 0.2,
            message_volume: 400,
            velocity: 10.0,
            source: SentimentSource::Twitter,
            timestamp: 0,
        };
        assert!(score.is_volume_spike(100));
        assert!(!score.is_volume_spike(200));
    }

    #[test]
    fn test_classify_text_bullish() {
        let (pos, neg, _neutral) = classify_text("SOL is so bullish, going to moon 🚀");
        assert!(pos > neg);
    }

    #[test]
    fn test_classify_text_bearish() {
        let (pos, neg, _neutral) = classify_text("dump incoming, massive crash ahead 📉");
        assert!(neg > pos);
    }

    #[test]
    fn test_classify_text_neutral() {
        let (_pos, _neg, neutral) = classify_text("just checking the price");
        assert!(neutral > 0.5);
    }
}
