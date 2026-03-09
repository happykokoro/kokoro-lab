use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlpacaOrder {
    pub symbol: String,
    pub qty: f64,
    pub side: String,
    pub order_type: String,
    pub time_in_force: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlpacaOrderResponse {
    pub id: String,
    pub status: String,
    pub filled_qty: Option<f64>,
    pub filled_avg_price: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct AlpacaExecConfig {
    pub api_key_id: String,
    pub api_secret_key: String,
    pub base_url: String,
}

impl AlpacaExecConfig {
    pub fn from_env() -> Option<Self> {
        Some(Self {
            api_key_id: std::env::var("APCA_API_KEY_ID").ok()?,
            api_secret_key: std::env::var("APCA_API_SECRET_KEY").ok()?,
            base_url: std::env::var("APCA_BASE_URL")
                .unwrap_or_else(|_| "https://paper-api.alpaca.markets".to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_from_env_missing() {
        // Without env vars set, returns None
        if std::env::var("APCA_API_KEY_ID").is_err() {
            assert!(AlpacaExecConfig::from_env().is_none());
        }
    }
}
