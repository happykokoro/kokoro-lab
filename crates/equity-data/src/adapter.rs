use std::sync::Arc;

use async_trait::async_trait;
use data_source::{AdapterError, AssetClass, DataFormat, DataSourceAdapter, EventBus, MarketEvent};
use tracing::{debug, info, warn};

use crate::rest_client::AlpacaRestClient;
use crate::types::{AlpacaBar, AlpacaConfig};
use crate::ws_client::AlpacaWsClient;

pub struct AlpacaEquityAdapter {
    config: AlpacaConfig,
    poll_interval_secs: u64,
}

impl AlpacaEquityAdapter {
    pub fn new(config: AlpacaConfig, poll_interval_secs: u64) -> Self {
        Self {
            config,
            poll_interval_secs,
        }
    }

    fn bar_to_event(bar: &AlpacaBar) -> MarketEvent {
        MarketEvent {
            source: "alpaca".to_string(),
            asset: bar.symbol.clone(),
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
            asset_class: "equity".to_string(),
            event_type: "equity_bar".to_string(),
            payload: serde_json::to_value(bar).unwrap_or_default(),
        }
    }

    async fn run_ws_mode(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        let ws_client = AlpacaWsClient::new(self.config.clone());
        let bus_clone = bus.clone();

        ws_client
            .connect_and_stream(move |bar| {
                let event = Self::bar_to_event(&bar);
                let bus = bus_clone.clone();
                tokio::spawn(async move {
                    if let Err(e) = bus.publish(&event).await {
                        warn!("Failed to publish equity bar event: {:?}", e);
                    }
                });
            })
            .await
            .map_err(AdapterError::Connection)
    }

    async fn run_rest_mode(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        let client = AlpacaRestClient::new(self.config.clone());
        info!(
            "Alpaca equity adapter starting REST polling (interval: {}s)",
            self.poll_interval_secs
        );

        loop {
            for symbol in &self.config.symbols {
                match client.fetch_bars(symbol, "1Min", 1).await {
                    Ok(bars) => {
                        debug!("Alpaca REST: {} bars for {}", bars.len(), symbol);
                        for bar in &bars {
                            let event = Self::bar_to_event(bar);
                            if let Err(e) = bus.publish(&event).await {
                                warn!("Failed to publish equity bar: {:?}", e);
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Alpaca REST fetch error for {}: {}", symbol, e);
                    }
                }
            }

            tokio::time::sleep(std::time::Duration::from_secs(self.poll_interval_secs)).await;
        }
    }
}

#[async_trait]
impl DataSourceAdapter for AlpacaEquityAdapter {
    fn name(&self) -> &str {
        "alpaca-equity"
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::Equity
    }

    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent> {
        let bar: AlpacaBar = serde_json::from_slice(raw).ok()?;
        Some(Self::bar_to_event(&bar))
    }

    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        info!("Alpaca equity adapter starting — trying WS first, REST fallback");

        // Try WebSocket first, fall back to REST polling
        match self.run_ws_mode(bus.clone()).await {
            Ok(()) => Ok(()),
            Err(e) => {
                warn!(
                    "Alpaca WS mode failed: {:?}. Falling back to REST polling.",
                    e
                );
                self.run_rest_mode(bus).await
            }
        }
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        let text = match std::str::from_utf8(data) {
            Ok(t) => t,
            Err(_) => return Vec::new(),
        };

        text.lines()
            .filter_map(|line| {
                let bar: AlpacaBar = serde_json::from_str(line).ok()?;
                Some(Self::bar_to_event(&bar))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> AlpacaConfig {
        AlpacaConfig {
            api_key_id: "test-key".to_string(),
            api_secret_key: "test-secret".to_string(),
            base_url: "https://paper-api.alpaca.markets".to_string(),
            ws_url: "wss://stream.data.alpaca.markets/v2/iex".to_string(),
            symbols: vec!["AAPL".to_string()],
        }
    }

    #[test]
    fn test_normalize_valid_bar() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let bar_json = r#"{"symbol":"AAPL","open":150.0,"high":152.0,"low":149.0,"close":151.0,"volume":100000,"vwap":150.5,"timestamp":"2024-01-15T10:00:00Z"}"#;
        let event = adapter.normalize(bar_json.as_bytes());
        assert!(event.is_some());
        let event = event.unwrap();
        assert_eq!(event.source, "alpaca");
        assert_eq!(event.asset, "AAPL");
        assert_eq!(event.asset_class, "equity");
        assert_eq!(event.event_type, "equity_bar");
    }

    #[test]
    fn test_normalize_invalid_data() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let event = adapter.normalize(b"invalid json");
        assert!(event.is_none());
    }

    #[test]
    fn test_normalize_roundtrip() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let bar = AlpacaBar {
            symbol: "GOOGL".to_string(),
            open: 140.0,
            high: 142.0,
            low: 139.0,
            close: 141.5,
            volume: 200000,
            vwap: 140.8,
            timestamp: "2024-01-15T11:00:00Z".to_string(),
        };
        let json = serde_json::to_vec(&bar).unwrap();
        let event = adapter.normalize(&json).unwrap();
        assert_eq!(event.asset, "GOOGL");

        // Verify payload roundtrips
        let parsed: AlpacaBar = serde_json::from_value(event.payload).unwrap();
        assert!((parsed.close - 141.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_parse_batch_jsonl() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let data = r#"{"symbol":"AAPL","open":150.0,"high":152.0,"low":149.0,"close":151.0,"volume":100000,"vwap":150.5,"timestamp":"2024-01-15T10:00:00Z"}
{"symbol":"MSFT","open":300.0,"high":305.0,"low":299.0,"close":303.0,"volume":50000,"vwap":301.0,"timestamp":"2024-01-15T10:00:00Z"}"#;
        let events = adapter.parse_batch(data.as_bytes(), DataFormat::Jsonl);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].asset, "AAPL");
        assert_eq!(events[1].asset, "MSFT");
    }

    #[test]
    fn test_parse_batch_empty() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let events = adapter.parse_batch(b"", DataFormat::Jsonl);
        assert!(events.is_empty());
    }

    #[test]
    fn test_parse_batch_invalid_utf8() {
        let adapter = AlpacaEquityAdapter::new(test_config(), 60);
        let events = adapter.parse_batch(&[0xFF, 0xFE], DataFormat::Jsonl);
        assert!(events.is_empty());
    }
}
