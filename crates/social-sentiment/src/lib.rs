pub mod cache;
pub mod rate_limiter;
pub mod types;

#[cfg(feature = "twitter")]
pub mod twitter;
#[cfg(feature = "discord")]
pub mod discord;
#[cfg(feature = "telegram")]
pub mod telegram;

pub use types::{SentimentScore, SentimentSource};

use anyhow::Result;
use async_trait::async_trait;

/// Common interface for all social media sentiment adapters.
#[async_trait]
pub trait SentimentAdapter: Send + Sync {
    /// Name of this adapter (e.g. "twitter", "discord", "telegram").
    fn name(&self) -> &str;

    /// Fetch recent sentiment for a token symbol (e.g. "SOL", "BONK").
    /// Returns None if credentials are missing or the request fails.
    async fn fetch_sentiment(&self, symbol: &str) -> Result<Option<SentimentScore>>;
}

/// Build all enabled sentiment adapters based on environment variables.
/// Adapters that lack credentials are silently skipped.
pub fn build_adapters() -> Vec<Box<dyn SentimentAdapter>> {
    #[allow(unused_mut)]
    let mut adapters: Vec<Box<dyn SentimentAdapter>> = Vec::new();

    #[cfg(feature = "twitter")]
    {
        if let Some(adapter) = twitter::TwitterAdapter::from_env() {
            adapters.push(Box::new(adapter));
        } else {
            tracing::info!("Twitter adapter not configured (TWITTER_BEARER_TOKEN not set)");
        }
    }

    #[cfg(feature = "discord")]
    {
        if let Some(adapter) = discord::DiscordAdapter::from_env() {
            adapters.push(Box::new(adapter));
        } else {
            tracing::info!("Discord adapter not configured (DISCORD_BOT_TOKEN not set)");
        }
    }

    #[cfg(feature = "telegram")]
    {
        if let Some(adapter) = telegram::TelegramAdapter::from_env() {
            adapters.push(Box::new(adapter));
        } else {
            tracing::info!("Telegram adapter not configured (TELEGRAM_BOT_TOKEN not set)");
        }
    }

    adapters
}

/// Aggregate sentiment scores from multiple adapters into a single score.
/// Returns None if no adapters produced a score.
pub fn aggregate_scores(scores: &[SentimentScore]) -> Option<SentimentScore> {
    if scores.is_empty() {
        return None;
    }

    let total_volume: u64 = scores.iter().map(|s| s.message_volume).sum();
    if total_volume == 0 {
        return None;
    }

    // Weighted average by message volume
    let weight_sum = total_volume as f64;
    let positive = scores
        .iter()
        .map(|s| s.positive_ratio * s.message_volume as f64)
        .sum::<f64>()
        / weight_sum;
    let negative = scores
        .iter()
        .map(|s| s.negative_ratio * s.message_volume as f64)
        .sum::<f64>()
        / weight_sum;
    let neutral = (1.0 - positive - negative).max(0.0);

    let velocity_avg = scores
        .iter()
        .map(|s| s.velocity)
        .sum::<f64>()
        / scores.len() as f64;

    Some(SentimentScore {
        symbol: scores[0].symbol.clone(),
        positive_ratio: positive,
        negative_ratio: negative,
        neutral_ratio: neutral,
        message_volume: total_volume,
        velocity: velocity_avg,
        source: SentimentSource::Aggregated,
        timestamp: chrono::Utc::now().timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SentimentSource;

    fn make_score(symbol: &str, positive: f64, negative: f64, volume: u64) -> SentimentScore {
        SentimentScore {
            symbol: symbol.to_string(),
            positive_ratio: positive,
            negative_ratio: negative,
            neutral_ratio: 1.0 - positive - negative,
            message_volume: volume,
            velocity: 1.0,
            source: SentimentSource::Twitter,
            timestamp: chrono::Utc::now().timestamp(),
        }
    }

    #[test]
    fn test_aggregate_empty() {
        assert!(aggregate_scores(&[]).is_none());
    }

    #[test]
    fn test_aggregate_single() {
        let score = make_score("SOL", 0.6, 0.2, 100);
        let result = aggregate_scores(&[score]).unwrap();
        assert!((result.positive_ratio - 0.6).abs() < 0.001);
    }

    #[test]
    fn test_aggregate_weighted() {
        // 100 msgs at 80% positive, 200 msgs at 20% positive → 40% weighted average
        let s1 = make_score("SOL", 0.8, 0.1, 100);
        let s2 = make_score("SOL", 0.2, 0.1, 200);
        let result = aggregate_scores(&[s1, s2]).unwrap();
        let expected = (0.8 * 100.0 + 0.2 * 200.0) / 300.0;
        assert!((result.positive_ratio - expected).abs() < 0.001);
        assert_eq!(result.message_volume, 300);
    }

    #[test]
    fn test_aggregate_zero_volume() {
        let s1 = make_score("SOL", 0.5, 0.3, 0);
        assert!(aggregate_scores(&[s1]).is_none());
    }
}
