use crate::types::SentimentScore;
use std::collections::HashMap;
use std::sync::Mutex;

/// In-memory TTL cache for sentiment scores.
/// Avoids redundant API calls by reusing recent results.
pub struct SentimentCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
    ttl_secs: i64,
}

struct CacheEntry {
    score: SentimentScore,
    cached_at: i64,
}

impl SentimentCache {
    pub fn new(ttl_secs: i64) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl_secs,
        }
    }

    pub fn get(&self, key: &str) -> Option<SentimentScore> {
        let now = chrono::Utc::now().timestamp();
        let map = self.entries.lock().unwrap();
        map.get(key).and_then(|entry| {
            if now - entry.cached_at < self.ttl_secs {
                Some(entry.score.clone())
            } else {
                None
            }
        })
    }

    pub fn set(&self, key: &str, score: SentimentScore) {
        let mut map = self.entries.lock().unwrap();
        map.insert(
            key.to_string(),
            CacheEntry {
                score,
                cached_at: chrono::Utc::now().timestamp(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SentimentSource;

    fn make_score(symbol: &str) -> SentimentScore {
        SentimentScore {
            symbol: symbol.to_string(),
            positive_ratio: 0.5,
            negative_ratio: 0.2,
            neutral_ratio: 0.3,
            message_volume: 50,
            velocity: 2.0,
            source: SentimentSource::Twitter,
            timestamp: chrono::Utc::now().timestamp(),
        }
    }

    #[test]
    fn test_cache_miss() {
        let cache = SentimentCache::new(60);
        assert!(cache.get("SOL").is_none());
    }

    #[test]
    fn test_cache_hit() {
        let cache = SentimentCache::new(60);
        cache.set("SOL", make_score("SOL"));
        assert!(cache.get("SOL").is_some());
    }

    #[test]
    fn test_cache_expired() {
        let cache = SentimentCache::new(0); // 0-second TTL — always expired
        cache.set("SOL", make_score("SOL"));
        // TTL is 0 so it should be expired immediately
        // (now - cached_at >= 0 which fails the < check)
        // Actually with ttl=0, now - cached_at = 0 which is NOT < 0, so expired
        assert!(cache.get("SOL").is_none());
    }
}
