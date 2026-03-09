use crate::types::{AlpacaBar, AlpacaConfig};
use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

pub struct AlpacaWsClient {
    config: AlpacaConfig,
}

impl AlpacaWsClient {
    pub fn new(config: AlpacaConfig) -> Self {
        Self { config }
    }

    pub async fn connect_and_stream<F>(
        &self,
        mut on_bar: F,
    ) -> Result<(), String>
    where
        F: FnMut(AlpacaBar) + Send,
    {
        let mut backoff_ms: u64 = 1000;
        let max_backoff_ms: u64 = 60_000;

        loop {
            match self.run_stream(&mut on_bar).await {
                Ok(()) => {
                    info!("Alpaca WS stream ended cleanly");
                    return Ok(());
                }
                Err(e) => {
                    warn!(
                        "Alpaca WS connection failed: {}. Reconnecting in {}ms",
                        e, backoff_ms
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                    backoff_ms = (backoff_ms * 2).min(max_backoff_ms);
                }
            }
        }
    }

    async fn run_stream<F>(&self, on_bar: &mut F) -> Result<(), String>
    where
        F: FnMut(AlpacaBar) + Send,
    {
        let (ws_stream, _) = tokio_tungstenite::connect_async(&self.config.ws_url)
            .await
            .map_err(|e| format!("WS connect failed: {}", e))?;

        let (mut write, mut read) = ws_stream.split();
        info!("Alpaca WS connected to {}", self.config.ws_url);

        // Authenticate
        let auth_msg = serde_json::json!({
            "action": "auth",
            "key": self.config.api_key_id,
            "secret": self.config.api_secret_key,
        });
        write
            .send(Message::Text(auth_msg.to_string().into()))
            .await
            .map_err(|e| format!("WS auth send failed: {}", e))?;

        // Subscribe to bars
        let sub_msg = serde_json::json!({
            "action": "subscribe",
            "bars": self.config.symbols,
        });
        write
            .send(Message::Text(sub_msg.to_string().into()))
            .await
            .map_err(|e| format!("WS subscribe send failed: {}", e))?;

        // Read messages
        while let Some(msg) = read.next().await {
            match msg {
                Ok(Message::Text(text)) => {
                    if let Some(bars) = Self::parse_ws_message(&text) {
                        for bar in bars {
                            on_bar(bar);
                        }
                    }
                }
                Ok(Message::Close(_)) => {
                    info!("Alpaca WS received close frame");
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    return Err(format!("WS read error: {}", e));
                }
            }
        }

        Ok(())
    }

    pub fn parse_ws_message(text: &str) -> Option<Vec<AlpacaBar>> {
        // Alpaca sends arrays of messages: [{"T":"b","S":"AAPL",...}]
        let messages: Vec<serde_json::Value> = serde_json::from_str(text).ok()?;
        let mut bars = Vec::new();
        for msg in messages {
            let msg_type = msg.get("T")?.as_str()?;
            if msg_type == "b" {
                // Bar message
                let bar = AlpacaBar {
                    symbol: msg.get("S")?.as_str()?.to_string(),
                    open: msg.get("o")?.as_f64()?,
                    high: msg.get("h")?.as_f64()?,
                    low: msg.get("l")?.as_f64()?,
                    close: msg.get("c")?.as_f64()?,
                    volume: msg.get("v")?.as_u64()?,
                    vwap: msg.get("vw").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    timestamp: msg.get("t")?.as_str()?.to_string(),
                };
                bars.push(bar);
            } else {
                debug!("Alpaca WS non-bar message type: {}", msg_type);
            }
        }
        if bars.is_empty() {
            None
        } else {
            Some(bars)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ws_bar_message() {
        let msg = r#"[{"T":"b","S":"AAPL","o":150.0,"h":152.0,"l":149.0,"c":151.0,"v":100000,"vw":150.5,"t":"2024-01-15T10:00:00Z"}]"#;
        let bars = AlpacaWsClient::parse_ws_message(msg).unwrap();
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].symbol, "AAPL");
        assert!((bars[0].open - 150.0).abs() < f64::EPSILON);
        assert!((bars[0].vwap - 150.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_parse_ws_multi_bar_message() {
        let msg = r#"[{"T":"b","S":"AAPL","o":150.0,"h":152.0,"l":149.0,"c":151.0,"v":100000,"t":"2024-01-15T10:00:00Z"},{"T":"b","S":"MSFT","o":300.0,"h":305.0,"l":299.0,"c":303.0,"v":50000,"t":"2024-01-15T10:00:00Z"}]"#;
        let bars = AlpacaWsClient::parse_ws_message(msg).unwrap();
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].symbol, "AAPL");
        assert_eq!(bars[1].symbol, "MSFT");
    }

    #[test]
    fn test_parse_ws_non_bar_message() {
        let msg = r#"[{"T":"success","msg":"connected"}]"#;
        let bars = AlpacaWsClient::parse_ws_message(msg);
        assert!(bars.is_none());
    }

    #[test]
    fn test_parse_ws_invalid_json() {
        let msg = "not valid json";
        let bars = AlpacaWsClient::parse_ws_message(msg);
        assert!(bars.is_none());
    }
}
