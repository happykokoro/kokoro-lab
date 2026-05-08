use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlpacaBar {
    pub symbol: String,
    #[serde(alias = "o")]
    pub open: f64,
    #[serde(alias = "h")]
    pub high: f64,
    #[serde(alias = "l")]
    pub low: f64,
    #[serde(alias = "c")]
    pub close: f64,
    #[serde(alias = "v")]
    pub volume: u64,
    #[serde(default)]
    pub vwap: f64,
    #[serde(alias = "t")]
    pub timestamp: String,
}

#[derive(Debug, Clone)]
pub struct AlpacaConfig {
    pub api_key_id: String,
    pub api_secret_key: String,
    pub base_url: String,
    pub ws_url: String,
    pub symbols: Vec<String>,
}

impl AlpacaConfig {
    /// Load from environment variables. NEVER hardcode keys.
    pub fn from_env() -> Option<Self> {
        let api_key_id = std::env::var("APCA_API_KEY_ID").ok()?;
        let api_secret_key = std::env::var("APCA_API_SECRET_KEY").ok()?;
        let base_url = std::env::var("APCA_BASE_URL")
            .unwrap_or_else(|_| "https://paper-api.alpaca.markets".to_string());
        let ws_url = std::env::var("APCA_WS_URL")
            .unwrap_or_else(|_| "wss://stream.data.alpaca.markets/v2/iex".to_string());
        let symbols = std::env::var("APCA_SYMBOLS")
            .unwrap_or_else(|_| "AAPL,MSFT,GOOGL,AMZN,SPY".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        Some(Self {
            api_key_id,
            api_secret_key,
            base_url,
            ws_url,
            symbols,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_alpaca_bar_alias_fields() {
        let json = r#"{"symbol":"MSFT","o":300.0,"h":305.0,"l":299.0,"c":303.0,"v":500000,"t":"2024-01-15T10:00:00Z"}"#;
        let bar: AlpacaBar = serde_json::from_str(json).unwrap();
        assert_eq!(bar.symbol, "MSFT");
        assert!((bar.open - 300.0).abs() < f64::EPSILON);
        assert!((bar.high - 305.0).abs() < f64::EPSILON);
        assert!((bar.low - 299.0).abs() < f64::EPSILON);
        assert!((bar.close - 303.0).abs() < f64::EPSILON);
        assert_eq!(bar.volume, 500000);
        assert_eq!(bar.timestamp, "2024-01-15T10:00:00Z");
    }

    #[test]
    fn test_config_from_env() {
        // Temporarily remove env vars to test None path
        let saved_key = std::env::var("APCA_API_KEY_ID").ok();
        let saved_secret = std::env::var("APCA_API_SECRET_KEY").ok();
        std::env::remove_var("APCA_API_KEY_ID");
        std::env::remove_var("APCA_API_SECRET_KEY");
        let config = AlpacaConfig::from_env();
        assert!(config.is_none());
        // Restore
        if let Some(k) = saved_key {
            std::env::set_var("APCA_API_KEY_ID", k);
        }
        if let Some(s) = saved_secret {
            std::env::set_var("APCA_API_SECRET_KEY", s);
        }
    }

    #[test]
    fn test_config_from_env_with_vars() {
        std::env::set_var("APCA_API_KEY_ID", "test-key");
        std::env::set_var("APCA_API_SECRET_KEY", "test-secret");
        let config = AlpacaConfig::from_env();
        assert!(config.is_some());
        let config = config.unwrap();
        assert_eq!(config.api_key_id, "test-key");
        assert_eq!(config.api_secret_key, "test-secret");
        assert_eq!(config.base_url, "https://paper-api.alpaca.markets");
        assert_eq!(config.ws_url, "wss://stream.data.alpaca.markets/v2/iex");
        assert_eq!(config.symbols, vec!["AAPL", "MSFT", "GOOGL", "AMZN", "SPY"]);
        std::env::remove_var("APCA_API_KEY_ID");
        std::env::remove_var("APCA_API_SECRET_KEY");
    }
}
