use crate::cache::SentimentCache;
use crate::rate_limiter::RateLimiter;
use crate::types::{classify_text, SentimentScore, SentimentSource};
use crate::SentimentAdapter;
use anyhow::Result;
use async_trait::async_trait;
use tracing::{debug, warn};

pub struct DiscordAdapter {
    bot_token: String,
    /// Channel ID to monitor (from env DISCORD_CHANNEL_ID).
    channel_id: Option<String>,
    client: reqwest::Client,
    rate_limiter: RateLimiter,
    cache: SentimentCache,
}

impl DiscordAdapter {
    /// Create from environment variables.
    /// Returns None if DISCORD_BOT_TOKEN is not set.
    pub fn from_env() -> Option<Self> {
        let bot_token = std::env::var("DISCORD_BOT_TOKEN").ok()?;
        let channel_id = std::env::var("DISCORD_CHANNEL_ID").ok();
        Some(Self {
            bot_token,
            channel_id,
            client: reqwest::Client::new(),
            rate_limiter: RateLimiter::new(120), // 1 request/symbol/2 minutes
            cache: SentimentCache::new(300),
        })
    }

    async fn fetch_channel_messages(&self, channel_id: &str) -> Result<Vec<String>> {
        let url = format!(
            "https://discord.com/api/v10/channels/{}/messages",
            channel_id
        );

        let resp = self
            .client
            .get(&url)
            .header("Authorization", format!("Bot {}", self.bot_token))
            .query(&[("limit", "100")])
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            warn!("Discord API error {}", status);
            return Ok(Vec::new());
        }

        let messages: Vec<serde_json::Value> = resp.json().await?;
        let texts: Vec<String> = messages
            .iter()
            .filter_map(|m| m.get("content")?.as_str().map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
            .collect();

        debug!(
            "Discord: fetched {} messages from channel {}",
            texts.len(),
            channel_id
        );
        Ok(texts)
    }
}

#[async_trait]
impl SentimentAdapter for DiscordAdapter {
    fn name(&self) -> &str {
        "discord"
    }

    async fn fetch_sentiment(&self, symbol: &str) -> Result<Option<SentimentScore>> {
        let cache_key = format!("discord:{}", symbol);

        if let Some(cached) = self.cache.get(&cache_key) {
            debug!("Discord cache hit for {}", symbol);
            return Ok(Some(cached));
        }

        if !self.rate_limiter.allow(symbol) {
            debug!("Discord rate limit: skipping {}", symbol);
            return Ok(None);
        }

        let channel_id = match &self.channel_id {
            Some(id) => id.clone(),
            None => {
                warn!("Discord: DISCORD_CHANNEL_ID not set, skipping sentiment fetch");
                return Ok(None);
            }
        };

        let messages = self.fetch_channel_messages(&channel_id).await?;

        // Filter messages mentioning the symbol
        let relevant: Vec<String> = messages
            .into_iter()
            .filter(|m| m.to_uppercase().contains(&symbol.to_uppercase()))
            .collect();

        if relevant.is_empty() {
            return Ok(None);
        }

        let volume = relevant.len() as u64;
        let mut total_pos = 0.0_f64;
        let mut total_neg = 0.0_f64;
        let mut total_neu = 0.0_f64;

        for text in &relevant {
            let (pos, neg, neu) = classify_text(text);
            total_pos += pos;
            total_neg += neg;
            total_neu += neu;
        }

        let n = volume as f64;
        let score = SentimentScore {
            symbol: symbol.to_string(),
            positive_ratio: total_pos / n,
            negative_ratio: total_neg / n,
            neutral_ratio: total_neu / n,
            message_volume: volume,
            velocity: volume as f64 / 10.0, // rough: 10-minute fetch window
            source: SentimentSource::Discord,
            timestamp: chrono::Utc::now().timestamp(),
        };

        self.cache.set(&cache_key, score.clone());
        Ok(Some(score))
    }
}
