use crate::cache::SentimentCache;
use crate::rate_limiter::RateLimiter;
use crate::types::{classify_text, SentimentScore, SentimentSource};
use crate::SentimentAdapter;
use anyhow::Result;
use async_trait::async_trait;
use tracing::{debug, warn};

pub struct TelegramAdapter {
    bot_token: String,
    /// Chat ID or username to monitor (from env TELEGRAM_CHAT_ID).
    chat_id: Option<String>,
    client: reqwest::Client,
    rate_limiter: RateLimiter,
    cache: SentimentCache,
    /// Offset to track last seen update ID.
    last_update_offset: std::sync::atomic::AtomicI64,
}

impl TelegramAdapter {
    /// Create from environment variables.
    /// Returns None if TELEGRAM_BOT_TOKEN is not set.
    pub fn from_env() -> Option<Self> {
        let bot_token = std::env::var("TELEGRAM_BOT_TOKEN").ok()?;
        let chat_id = std::env::var("TELEGRAM_CHAT_ID").ok();
        Some(Self {
            bot_token,
            chat_id,
            client: reqwest::Client::new(),
            rate_limiter: RateLimiter::new(60),
            cache: SentimentCache::new(300),
            last_update_offset: std::sync::atomic::AtomicI64::new(0),
        })
    }

    fn api_url(&self, method: &str) -> String {
        format!(
            "https://api.telegram.org/bot{}/{}",
            self.bot_token, method
        )
    }

    async fn get_updates(&self) -> Result<Vec<String>> {
        let offset = self
            .last_update_offset
            .load(std::sync::atomic::Ordering::Relaxed);

        let resp = self
            .client
            .get(self.api_url("getUpdates"))
            .query(&[
                ("offset", offset.to_string()),
                ("limit", "100".to_string()),
                ("timeout", "0".to_string()),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            warn!("Telegram API error {}", status);
            return Ok(Vec::new());
        }

        let json: serde_json::Value = resp.json().await?;
        let updates = json
            .get("result")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();

        let mut texts = Vec::new();
        let mut max_update_id = offset;

        for update in &updates {
            if let Some(id) = update.get("update_id").and_then(|v| v.as_i64()) {
                if id > max_update_id {
                    max_update_id = id;
                }
            }

            // Extract message text
            let text = update
                .get("message")
                .or_else(|| update.get("channel_post"))
                .and_then(|m| m.get("text"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string());

            if let Some(t) = text {
                // Filter by chat_id if configured
                let msg_chat_id = update
                    .get("message")
                    .or_else(|| update.get("channel_post"))
                    .and_then(|m| m.get("chat"))
                    .and_then(|c| c.get("id"))
                    .and_then(|id| id.as_i64())
                    .map(|id| id.to_string());

                if let Some(ref expected) = self.chat_id {
                    if msg_chat_id.as_deref() == Some(expected.as_str()) {
                        texts.push(t);
                    }
                } else {
                    texts.push(t);
                }
            }
        }

        // Advance offset so we don't re-process the same updates
        if max_update_id > offset {
            self.last_update_offset.store(
                max_update_id + 1,
                std::sync::atomic::Ordering::Relaxed,
            );
        }

        debug!("Telegram: fetched {} messages", texts.len());
        Ok(texts)
    }
}

#[async_trait]
impl SentimentAdapter for TelegramAdapter {
    fn name(&self) -> &str {
        "telegram"
    }

    async fn fetch_sentiment(&self, symbol: &str) -> Result<Option<SentimentScore>> {
        let cache_key = format!("telegram:{}", symbol);

        if let Some(cached) = self.cache.get(&cache_key) {
            debug!("Telegram cache hit for {}", symbol);
            return Ok(Some(cached));
        }

        if !self.rate_limiter.allow(symbol) {
            debug!("Telegram rate limit: skipping {}", symbol);
            return Ok(None);
        }

        let messages = self.get_updates().await?;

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
            velocity: volume as f64 / 5.0, // rough: 5-minute fetch window
            source: SentimentSource::Telegram,
            timestamp: chrono::Utc::now().timestamp(),
        };

        self.cache.set(&cache_key, score.clone());
        Ok(Some(score))
    }
}
