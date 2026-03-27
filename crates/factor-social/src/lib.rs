use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use social_sentiment::{aggregate_scores, build_adapters, SentimentAdapter, SentimentScore};
use std::collections::HashMap;
use tracing::debug;

/// Configuration for SocialSentimentFactor.
#[derive(Debug, Clone)]
pub struct SocialSentimentConfig {
    /// Minimum net sentiment for a bullish signal (default: 0.2).
    pub bullish_threshold: f64,
    /// Minimum |net sentiment| for a bearish signal (default: 0.2).
    pub bearish_threshold: f64,
    /// Minimum message volume to consider the signal reliable (default: 10).
    pub min_volume: u64,
    /// Baseline volume for spike detection (default: 50).
    pub volume_spike_baseline: u64,
    /// TTL in seconds for produced signals (default: 300 = 5 minutes).
    pub signal_ttl_secs: u64,
}

impl Default for SocialSentimentConfig {
    fn default() -> Self {
        Self {
            bullish_threshold: 0.2,
            bearish_threshold: 0.2,
            min_volume: 10,
            volume_spike_baseline: 50,
            signal_ttl_secs: 300,
        }
    }
}

impl SocialSentimentConfig {
    pub fn from_params(params: &serde_json::Value) -> Self {
        let mut cfg = Self::default();
        if let Some(v) = params.get("bullish_threshold").and_then(|v| v.as_f64()) {
            cfg.bullish_threshold = v;
        }
        if let Some(v) = params.get("bearish_threshold").and_then(|v| v.as_f64()) {
            cfg.bearish_threshold = v;
        }
        if let Some(v) = params.get("min_volume").and_then(|v| v.as_u64()) {
            cfg.min_volume = v;
        }
        if let Some(v) = params.get("volume_spike_baseline").and_then(|v| v.as_u64()) {
            cfg.volume_spike_baseline = v;
        }
        if let Some(v) = params.get("signal_ttl_secs").and_then(|v| v.as_u64()) {
            cfg.signal_ttl_secs = v;
        }
        cfg
    }
}

/// Factor that produces alpha signals from social media sentiment.
///
/// Signal logic:
/// - Sentiment momentum (rising positive sentiment) → bullish
/// - Sentiment momentum (rising negative sentiment) → bearish
/// - Volume spike + positive sentiment → amplified bullish (potential breakout)
/// - Volume spike + negative sentiment → amplified bearish (potential crash)
/// - Price divergence (tracked via metadata) → contrarian signal
pub struct SocialSentimentFactor {
    config: SocialSentimentConfig,
    adapters: Vec<Box<dyn SentimentAdapter>>,
    runtime: tokio::runtime::Handle,
    /// Previous sentiment per token for momentum calculation.
    prev_sentiment: HashMap<String, f64>,
    tick_count: usize,
}

impl SocialSentimentFactor {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        Self {
            config: SocialSentimentConfig::default(),
            adapters: build_adapters(),
            runtime,
            prev_sentiment: HashMap::new(),
            tick_count: 0,
        }
    }

    pub fn with_config(config: SocialSentimentConfig, runtime: tokio::runtime::Handle) -> Self {
        Self {
            config,
            adapters: build_adapters(),
            runtime,
            prev_sentiment: HashMap::new(),
            tick_count: 0,
        }
    }

    /// For testing: inject mock adapters.
    pub fn with_adapters(
        config: SocialSentimentConfig,
        adapters: Vec<Box<dyn SentimentAdapter>>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            config,
            adapters,
            runtime,
            prev_sentiment: HashMap::new(),
            tick_count: 0,
        }
    }

    fn fetch_all_scores(&self, symbol: &str) -> Vec<SentimentScore> {
        // Block on async adapters from the sync AlphaFactor::process context
        self.runtime.block_on(async {
            let mut scores = Vec::new();
            for adapter in &self.adapters {
                match adapter.fetch_sentiment(symbol).await {
                    Ok(Some(score)) => scores.push(score),
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!(
                            "Social adapter '{}' error for {}: {}",
                            adapter.name(),
                            symbol,
                            e
                        );
                    }
                }
            }
            scores
        })
    }

    fn build_signal(
        &mut self,
        input: &FactorInput,
        score: &SentimentScore,
    ) -> Option<AlphaSignal> {
        if score.message_volume < self.config.min_volume {
            debug!(
                "social-sentiment: insufficient volume {} for {}",
                score.message_volume, input.token_mint
            );
            return None;
        }

        let net = score.net_sentiment();
        let prev_net = self
            .prev_sentiment
            .get(&input.token_mint)
            .copied()
            .unwrap_or(0.0);

        // Update history
        self.prev_sentiment
            .insert(input.token_mint.clone(), net);

        let is_spike = score.is_volume_spike(self.config.volume_spike_baseline);
        let momentum = net - prev_net; // positive = improving sentiment

        let (direction, base_confidence) = if net >= self.config.bullish_threshold {
            let conf = (net.abs().min(1.0) * 0.7 + momentum.clamp(0.0, 0.3))
                .clamp(0.0, 1.0);
            (Direction::Buy, conf)
        } else if net <= -self.config.bearish_threshold {
            let conf = (net.abs().min(1.0) * 0.7 + (-momentum).clamp(0.0, 0.3))
                .clamp(0.0, 1.0);
            (Direction::Sell, conf)
        } else {
            return None;
        };

        // Volume spike amplifies confidence
        let confidence = if is_spike {
            (base_confidence * 1.25).min(1.0)
        } else {
            base_confidence
        };

        debug!(
            "social-sentiment: {} {} conf={:.2} net={:.2} vol={} spike={}",
            input.token_mint,
            format!("{:?}", direction),
            confidence,
            net,
            score.message_volume,
            is_spike
        );

        Some(
            AlphaSignal::new(
                self.name(),
                &input.token_mint,
                direction,
                confidence,
                self.config.signal_ttl_secs,
            )
            .with_metadata(serde_json::json!({
                "net_sentiment": net,
                "positive_ratio": score.positive_ratio,
                "negative_ratio": score.negative_ratio,
                "message_volume": score.message_volume,
                "velocity": score.velocity,
                "volume_spike": is_spike,
                "sentiment_momentum": momentum,
                "source": format!("{:?}", score.source),
            })),
        )
    }
}

impl AlphaFactor for SocialSentimentFactor {
    fn name(&self) -> &str {
        "social-sentiment"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::SocialSentiment {
            return None;
        }

        self.tick_count += 1;

        // No live adapters: try to parse sentiment from the payload directly
        // (allows replay / backtest injection without real API calls)
        if self.adapters.is_empty() {
            return self.process_payload_sentiment(input);
        }

        // Extract symbol from payload or token_mint
        let symbol = input
            .payload
            .get("symbol")
            .and_then(|s| s.as_str())
            .unwrap_or(&input.token_mint)
            .to_string();

        let scores = self.fetch_all_scores(&symbol);

        if let Some(aggregated) = aggregate_scores(&scores) {
            self.build_signal(input, &aggregated)
        } else {
            None
        }
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= 1
    }

    fn reset(&mut self) {
        self.tick_count = 0;
        self.prev_sentiment.clear();
    }
}

impl SocialSentimentFactor {
    /// Process a SocialSentiment input that already contains a pre-computed
    /// SentimentScore in its payload (used for replay/backtest).
    fn process_payload_sentiment(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        let score: SentimentScore =
            serde_json::from_value(input.payload.clone()).ok()?;
        self.build_signal(input, &score)
    }
}

/// Factory function for FactorRegistry integration.
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn AlphaFactor>> {
    let runtime = tokio::runtime::Handle::current();
    let config = SocialSentimentConfig::from_params(params);
    Some(Box::new(SocialSentimentFactor::with_config(config, runtime)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use social_sentiment::types::{SentimentScore, SentimentSource};

    fn make_sentiment_input(
        symbol: &str,
        positive: f64,
        negative: f64,
        volume: u64,
    ) -> FactorInput {
        let score = SentimentScore {
            symbol: symbol.to_string(),
            positive_ratio: positive,
            negative_ratio: negative,
            neutral_ratio: (1.0 - positive - negative).max(0.0),
            message_volume: volume,
            velocity: 5.0,
            source: SentimentSource::Twitter,
            timestamp: chrono::Utc::now().timestamp(),
        };
        FactorInput {
            input_type: FactorInputType::SocialSentiment,
            token_mint: symbol.to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::to_value(score).unwrap(),
            chain: None,
        }
    }

    fn make_factor() -> SocialSentimentFactor {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // No adapters: uses payload-based processing
        SocialSentimentFactor::with_adapters(
            SocialSentimentConfig {
                min_volume: 5,
                volume_spike_baseline: 50,
                ..Default::default()
            },
            Vec::new(),
            rt.handle().clone(),
        )
    }

    #[test]
    fn test_ignores_non_social_input() {
        let mut factor = make_factor();
        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "SOL".into(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_bullish_signal_on_positive_sentiment() {
        let mut factor = make_factor();
        let input = make_sentiment_input("SOL", 0.7, 0.1, 100);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn test_bearish_signal_on_negative_sentiment() {
        let mut factor = make_factor();
        let input = make_sentiment_input("SOL", 0.1, 0.7, 100);
        let signal = factor.process(&input);
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }

    #[test]
    fn test_no_signal_on_neutral_sentiment() {
        let mut factor = make_factor();
        let input = make_sentiment_input("SOL", 0.35, 0.35, 100);
        let signal = factor.process(&input);
        assert!(signal.is_none());
    }

    #[test]
    fn test_no_signal_insufficient_volume() {
        let mut factor = make_factor();
        // volume=3 < min_volume=5
        let input = make_sentiment_input("SOL", 0.8, 0.05, 3);
        let signal = factor.process(&input);
        assert!(signal.is_none());
    }

    #[test]
    fn test_volume_spike_amplifies_confidence() {
        let mut factor = make_factor();
        // First: normal volume signal
        let input_normal = make_sentiment_input("SOL", 0.7, 0.1, 20);
        let sig_normal = factor.process(&input_normal).unwrap();

        // Reset momentum
        factor.prev_sentiment.clear();

        // Second: spike (volume > baseline * 3 = 150)
        let input_spike = make_sentiment_input("SOL", 0.7, 0.1, 200);
        let sig_spike = factor.process(&input_spike).unwrap();

        assert!(sig_spike.confidence >= sig_normal.confidence);
    }

    #[test]
    fn test_warmup_complete_after_first_tick() {
        let mut factor = make_factor();
        assert!(!factor.warmup_complete());
        let input = make_sentiment_input("SOL", 0.7, 0.1, 100);
        factor.process(&input);
        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_reset_clears_state() {
        let mut factor = make_factor();
        let input = make_sentiment_input("SOL", 0.7, 0.1, 100);
        factor.process(&input);
        assert!(factor.warmup_complete());
        factor.reset();
        assert!(!factor.warmup_complete());
        assert!(factor.prev_sentiment.is_empty());
    }

    #[test]
    fn test_create_from_params() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let params = serde_json::json!({
            "bullish_threshold": 0.3,
            "min_volume": 20,
        });
        let factor = create_from_params(&params);
        assert!(factor.is_some());
        assert_eq!(factor.unwrap().name(), "social-sentiment");
    }
}
