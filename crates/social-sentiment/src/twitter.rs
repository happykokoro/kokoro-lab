use crate::cache::SentimentCache;
use crate::rate_limiter::RateLimiter;
use crate::types::{classify_text, SentimentScore, SentimentSource};
use crate::SentimentAdapter;
use anyhow::Result;
use async_trait::async_trait;
use tracing::{debug, warn};

pub struct TwitterAdapter {
    bearer_token: String,
    client: reqwest::Client,
    rate_limiter: RateLimiter,
    cache: SentimentCache,
    /// LLM classification via Anthropic API (optional, requires ANTHROPIC_API_KEY).
    anthropic_key: Option<String>,
}

impl TwitterAdapter {
    /// Create from environment variables.
    /// Returns None if TWITTER_BEARER_TOKEN is not set.
    pub fn from_env() -> Option<Self> {
        let bearer_token = std::env::var("TWITTER_BEARER_TOKEN").ok()?;
        let anthropic_key = std::env::var("ANTHROPIC_API_KEY").ok();
        Some(Self {
            bearer_token,
            client: reqwest::Client::new(),
            rate_limiter: RateLimiter::new(60), // 1 request/symbol/minute
            cache: SentimentCache::new(300),     // cache 5 minutes
            anthropic_key,
        })
    }

    /// Search recent tweets for a token symbol using Twitter API v2.
    async fn search_tweets(&self, symbol: &str) -> Result<Vec<String>> {
        let query = format!("${} lang:en -is:retweet", symbol);
        let url = "https://api.twitter.com/2/tweets/search/recent";

        let resp = self
            .client
            .get(url)
            .bearer_auth(&self.bearer_token)
            .query(&[
                ("query", query.as_str()),
                ("max_results", "100"),
                ("tweet.fields", "text"),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            warn!("Twitter API error {}: {}", status, body);
            return Ok(Vec::new());
        }

        let json: serde_json::Value = resp.json().await?;
        let texts: Vec<String> = json
            .get("data")
            .and_then(|d| d.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("text")?.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        debug!("Twitter: fetched {} tweets for ${}", texts.len(), symbol);
        Ok(texts)
    }

    /// Classify a batch of tweets. Uses LLM if available, otherwise rule-based.
    async fn classify_tweets(&self, texts: &[String], symbol: &str) -> (f64, f64, f64) {
        if let Some(key) = &self.anthropic_key {
            if let Ok(result) = self.classify_with_llm(texts, symbol, key).await {
                return result;
            }
        }

        // Fallback: rule-based classification
        self.classify_rule_based(texts)
    }

    fn classify_rule_based(&self, texts: &[String]) -> (f64, f64, f64) {
        if texts.is_empty() {
            return (0.0, 0.0, 1.0);
        }

        let mut total_pos = 0.0_f64;
        let mut total_neg = 0.0_f64;
        let mut total_neu = 0.0_f64;

        for text in texts {
            let (pos, neg, neu) = classify_text(text);
            total_pos += pos;
            total_neg += neg;
            total_neu += neu;
        }

        let n = texts.len() as f64;
        (total_pos / n, total_neg / n, total_neu / n)
    }

    async fn classify_with_llm(
        &self,
        texts: &[String],
        symbol: &str,
        api_key: &str,
    ) -> Result<(f64, f64, f64)> {
        // Batch classify up to 20 tweets in a single prompt to minimize API calls
        let batch: Vec<&String> = texts.iter().take(20).collect();
        let tweet_list = batch
            .iter()
            .enumerate()
            .map(|(i, t)| format!("{}. {}", i + 1, t))
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            "Classify each tweet as bullish, bearish, or neutral about the token {}.\n\
             For each tweet number, respond with only: NUMBER: bullish|bearish|neutral\n\n\
             Tweets:\n{}",
            symbol, tweet_list
        );

        let body = serde_json::json!({
            "model": "claude-haiku-4-5-20251001",
            "max_tokens": 512,
            "messages": [{"role": "user", "content": prompt}]
        });

        let resp = self
            .client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            warn!("Anthropic API error {}", status);
            return Err(anyhow::anyhow!("LLM classification failed"));
        }

        let json: serde_json::Value = resp.json().await?;
        let content = json
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("");

        let mut bullish = 0u32;
        let mut bearish = 0u32;
        let mut neutral = 0u32;

        for line in content.lines() {
            let lower = line.to_lowercase();
            if lower.contains("bullish") {
                bullish += 1;
            } else if lower.contains("bearish") {
                bearish += 1;
            } else if lower.contains("neutral") {
                neutral += 1;
            }
        }

        let total = (bullish + bearish + neutral) as f64;
        if total < 0.5 {
            return Ok((0.0, 0.0, 1.0));
        }

        Ok((
            bullish as f64 / total,
            bearish as f64 / total,
            neutral as f64 / total,
        ))
    }
}

#[async_trait]
impl SentimentAdapter for TwitterAdapter {
    fn name(&self) -> &str {
        "twitter"
    }

    async fn fetch_sentiment(&self, symbol: &str) -> Result<Option<SentimentScore>> {
        let cache_key = format!("twitter:{}", symbol);

        if let Some(cached) = self.cache.get(&cache_key) {
            debug!("Twitter cache hit for {}", symbol);
            return Ok(Some(cached));
        }

        if !self.rate_limiter.allow(symbol) {
            debug!("Twitter rate limit: skipping {}", symbol);
            return Ok(None);
        }

        let texts = self.search_tweets(symbol).await?;
        if texts.is_empty() {
            return Ok(None);
        }

        let volume = texts.len() as u64;
        let (positive, negative, neutral) = self.classify_tweets(&texts, symbol).await;

        // Rough velocity: messages per minute (assuming 15-minute search window)
        let velocity = volume as f64 / 15.0;

        let score = SentimentScore {
            symbol: symbol.to_string(),
            positive_ratio: positive,
            negative_ratio: negative,
            neutral_ratio: neutral,
            message_volume: volume,
            velocity,
            source: SentimentSource::Twitter,
            timestamp: chrono::Utc::now().timestamp(),
        };

        self.cache.set(&cache_key, score.clone());
        Ok(Some(score))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rule_based_classification() {
        let adapter = TwitterAdapter {
            bearer_token: "test".into(),
            client: reqwest::Client::new(),
            rate_limiter: RateLimiter::new(60),
            cache: SentimentCache::new(300),
            anthropic_key: None,
        };

        let texts = vec![
            "SOL is going to moon 🚀".to_string(),
            "dump is coming, sell everything".to_string(),
            "just watching the price".to_string(),
        ];

        let (pos, neg, neu) = adapter.classify_rule_based(&texts);
        assert!(pos + neg + neu > 0.0);
        assert!((pos + neg + neu - 1.0).abs() < 0.1);
    }
}
