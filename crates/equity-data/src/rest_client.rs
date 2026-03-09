use crate::types::{AlpacaBar, AlpacaConfig};

pub struct AlpacaRestClient {
    config: AlpacaConfig,
    http: reqwest::Client,
}

impl AlpacaRestClient {
    pub fn new(config: AlpacaConfig) -> Self {
        Self {
            config,
            http: reqwest::Client::new(),
        }
    }

    pub async fn fetch_bars(
        &self,
        symbol: &str,
        timeframe: &str,
        limit: usize,
    ) -> Result<Vec<AlpacaBar>, String> {
        let url = format!(
            "{}/v2/stocks/{}/bars?timeframe={}&limit={}",
            self.config.base_url, symbol, timeframe, limit
        );
        let resp = self
            .http
            .get(&url)
            .header("APCA-API-KEY-ID", &self.config.api_key_id)
            .header("APCA-API-SECRET-KEY", &self.config.api_secret_key)
            .send()
            .await
            .map_err(|e| format!("fetch_bars request failed: {}", e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("fetch_bars HTTP {}: {}", status, body));
        }

        #[derive(serde::Deserialize)]
        struct BarsResponse {
            bars: Option<Vec<AlpacaBar>>,
        }
        let data: BarsResponse = resp
            .json()
            .await
            .map_err(|e| format!("parse error: {}", e))?;
        Ok(data.bars.unwrap_or_default())
    }

    pub async fn fetch_latest_quote(
        &self,
        symbol: &str,
    ) -> Result<serde_json::Value, String> {
        let url = format!(
            "{}/v2/stocks/{}/quotes/latest",
            self.config.base_url, symbol
        );
        let resp = self
            .http
            .get(&url)
            .header("APCA-API-KEY-ID", &self.config.api_key_id)
            .header("APCA-API-SECRET-KEY", &self.config.api_secret_key)
            .send()
            .await
            .map_err(|e| format!("fetch_latest_quote failed: {}", e))?;
        resp.json()
            .await
            .map_err(|e| format!("parse error: {}", e))
    }

    pub async fn fetch_account(&self) -> Result<serde_json::Value, String> {
        let url = format!("{}/v2/account", self.config.base_url);
        let resp = self
            .http
            .get(&url)
            .header("APCA-API-KEY-ID", &self.config.api_key_id)
            .header("APCA-API-SECRET-KEY", &self.config.api_secret_key)
            .send()
            .await
            .map_err(|e| format!("fetch_account failed: {}", e))?;
        resp.json()
            .await
            .map_err(|e| format!("parse error: {}", e))
    }

    pub fn symbols(&self) -> &[String] {
        &self.config.symbols
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_bars_response_parsing() {
        let json = r#"{"bars":[{"symbol":"AAPL","open":150.0,"high":152.0,"low":149.0,"close":151.0,"volume":100000,"vwap":150.5,"timestamp":"2024-01-15T10:00:00Z"}]}"#;

        #[derive(serde::Deserialize)]
        struct BarsResponse {
            bars: Option<Vec<AlpacaBar>>,
        }

        let resp: BarsResponse = serde_json::from_str(json).unwrap();
        let bars = resp.bars.unwrap();
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].symbol, "AAPL");
        assert!((bars[0].close - 151.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_mock_empty_bars_response() {
        let json = r#"{"bars":null}"#;

        #[derive(serde::Deserialize)]
        struct BarsResponse {
            bars: Option<Vec<AlpacaBar>>,
        }

        let resp: BarsResponse = serde_json::from_str(json).unwrap();
        assert!(resp.bars.is_none());
    }
}
