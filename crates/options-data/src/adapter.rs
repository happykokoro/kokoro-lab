use std::sync::Arc;

use async_trait::async_trait;
use data_source::{AdapterError, AssetClass, DataFormat, DataSourceAdapter, EventBus, MarketEvent};
use tracing::{debug, info, warn};

use crate::paper::generate_synthetic_chain;
use crate::types::{OptionsChain, OptionsDataConfig};

pub struct OptionsDataAdapter {
    config: OptionsDataConfig,
    /// Base implied volatility per symbol (simulated). In live mode this would come from market data.
    base_iv: f64,
}

impl OptionsDataAdapter {
    pub fn new(config: OptionsDataConfig) -> Self {
        Self {
            config,
            base_iv: 0.20,
        }
    }

    fn chain_to_event(chain: &OptionsChain) -> MarketEvent {
        MarketEvent {
            source: "options-paper".to_string(),
            asset: chain.underlying.clone(),
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
            asset_class: "options".to_string(),
            event_type: "options_chain".to_string(),
            payload: serde_json::to_value(chain).unwrap_or_default(),
        }
    }

    async fn run_paper_mode(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        info!(
            "Options data adapter starting paper mode (interval: {}s, symbols: {:?})",
            self.config.poll_interval_secs, self.config.symbols
        );

        loop {
            for symbol in &self.config.symbols {
                // Simulate small price drift for realism
                let mock_price = self.mock_underlying_price(symbol);
                let chain =
                    generate_synthetic_chain(symbol, mock_price, self.base_iv, &self.config);

                debug!(
                    symbol = %symbol,
                    expirations = chain.expirations.len(),
                    "Publishing synthetic options chain"
                );

                let event = Self::chain_to_event(&chain);
                if let Err(e) = bus.publish(&event).await {
                    warn!("Failed to publish options chain for {}: {:?}", symbol, e);
                }
            }

            tokio::time::sleep(std::time::Duration::from_secs(
                self.config.poll_interval_secs,
            ))
            .await;
        }
    }

    /// Mock underlying price — in live mode this would come from equity-data or pricing service.
    fn mock_underlying_price(&self, symbol: &str) -> f64 {
        match symbol {
            "SPY" => 500.0,
            "QQQ" => 430.0,
            "AAPL" => 195.0,
            "MSFT" => 415.0,
            _ => 100.0,
        }
    }
}

#[async_trait]
impl DataSourceAdapter for OptionsDataAdapter {
    fn name(&self) -> &str {
        "options-data"
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::Options
    }

    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent> {
        let chain: OptionsChain = serde_json::from_slice(raw).ok()?;
        Some(Self::chain_to_event(&chain))
    }

    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        // Paper mode only — live IB TWS integration is handled in exec-ib crate
        self.run_paper_mode(bus).await
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        let text = match std::str::from_utf8(data) {
            Ok(t) => t,
            Err(_) => return Vec::new(),
        };

        text.lines()
            .filter_map(|line| {
                let chain: OptionsChain = serde_json::from_str(line).ok()?;
                Some(Self::chain_to_event(&chain))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> OptionsDataConfig {
        OptionsDataConfig {
            symbols: vec!["SPY".to_string()],
            risk_free_rate: 0.05,
            dte_targets: vec![30],
            poll_interval_secs: 60,
        }
    }

    #[test]
    fn test_adapter_name() {
        let adapter = OptionsDataAdapter::new(test_config());
        assert_eq!(adapter.name(), "options-data");
    }

    #[test]
    fn test_asset_class() {
        let adapter = OptionsDataAdapter::new(test_config());
        assert_eq!(adapter.asset_class(), AssetClass::Options);
    }

    #[test]
    fn test_normalize_valid_chain() {
        let adapter = OptionsDataAdapter::new(test_config());
        let chain = OptionsChain {
            underlying: "SPY".to_string(),
            underlying_price: 500.0,
            timestamp: "2026-03-06T10:00:00Z".to_string(),
            expirations: vec![],
        };
        let json = serde_json::to_vec(&chain).unwrap();
        let event = adapter.normalize(&json);
        assert!(event.is_some());
        let event = event.unwrap();
        assert_eq!(event.source, "options-paper");
        assert_eq!(event.asset, "SPY");
        assert_eq!(event.asset_class, "options");
        assert_eq!(event.event_type, "options_chain");
    }

    #[test]
    fn test_normalize_invalid_data() {
        let adapter = OptionsDataAdapter::new(test_config());
        let event = adapter.normalize(b"not valid json");
        assert!(event.is_none());
    }

    #[test]
    fn test_parse_batch_jsonl() {
        let adapter = OptionsDataAdapter::new(test_config());
        let chain = OptionsChain {
            underlying: "SPY".to_string(),
            underlying_price: 500.0,
            timestamp: "2026-03-06T10:00:00Z".to_string(),
            expirations: vec![],
        };
        let line = serde_json::to_string(&chain).unwrap();
        let data = format!("{}\n{}", line, line);
        let events = adapter.parse_batch(data.as_bytes(), DataFormat::Jsonl);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_parse_batch_empty() {
        let adapter = OptionsDataAdapter::new(test_config());
        let events = adapter.parse_batch(b"", DataFormat::Jsonl);
        assert!(events.is_empty());
    }

    #[test]
    fn test_mock_price_known_symbol() {
        let adapter = OptionsDataAdapter::new(test_config());
        assert!((adapter.mock_underlying_price("SPY") - 500.0).abs() < f64::EPSILON);
        assert!((adapter.mock_underlying_price("QQQ") - 430.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_mock_price_unknown_symbol() {
        let adapter = OptionsDataAdapter::new(test_config());
        assert!((adapter.mock_underlying_price("XYZ") - 100.0).abs() < f64::EPSILON);
    }
}
