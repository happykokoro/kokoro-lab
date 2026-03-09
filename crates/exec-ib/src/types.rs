use serde::{Deserialize, Serialize};

/// IB order types supported
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IbOrderType {
    Market,
    Limit,
    Stop,
    StopLimit,
}

impl IbOrderType {
    pub fn as_tws_str(&self) -> &str {
        match self {
            IbOrderType::Market => "MKT",
            IbOrderType::Limit => "LMT",
            IbOrderType::Stop => "STP",
            IbOrderType::StopLimit => "STP LMT",
        }
    }
}

/// IB Time-in-Force values
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IbTif {
    Day,
    Gtc,
    Ioc,
    Fok,
}

impl IbTif {
    pub fn as_tws_str(&self) -> &str {
        match self {
            IbTif::Day => "DAY",
            IbTif::Gtc => "GTC",
            IbTif::Ioc => "IOC",
            IbTif::Fok => "FOK",
        }
    }
}

/// A single order request to be sent to IB TWS
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbOrder {
    pub client_order_id: String,
    pub symbol: String,
    pub exchange: String,
    pub currency: String,
    pub sec_type: String, // "STK", "OPT", "FUT", etc.
    pub action: String,   // "BUY" or "SELL"
    pub quantity: f64,
    pub order_type: IbOrderType,
    pub limit_price: Option<f64>,
    pub stop_price: Option<f64>,
    pub tif: IbTif,
}

/// Response from IB TWS after order placement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbOrderResponse {
    pub order_id: i64,
    pub status: IbOrderStatus,
    pub filled: f64,
    pub avg_fill_price: Option<f64>,
    pub error_code: Option<i32>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IbOrderStatus {
    Submitted,
    Filled,
    PartiallyFilled,
    Cancelled,
    Rejected,
    Unknown,
}

/// Account position from IB
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbPosition {
    pub symbol: String,
    pub sec_type: String,
    pub exchange: String,
    pub currency: String,
    pub quantity: f64,
    pub avg_cost: f64,
    pub market_price: f64,
    pub market_value: f64,
    pub unrealized_pnl: f64,
    pub realized_pnl: f64,
}

/// Account value summary from IB
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbAccountSummary {
    pub account_id: String,
    pub net_liquidation: f64,
    pub total_cash: f64,
    pub buying_power: f64,
    pub gross_position_value: f64,
    pub day_trades_remaining: Option<i32>,
}

/// Configuration for the IB backend
#[derive(Debug, Clone)]
pub struct IbConfig {
    /// Host where IB Gateway / TWS is running
    pub host: String,
    /// Port (7496 = TWS live, 7497 = TWS paper, 4001 = IB Gateway live, 4002 = IB Gateway paper)
    pub port: u16,
    /// Client ID (must be unique per connection)
    pub client_id: i32,
    /// Use paper trading mode (simulates fills without real TWS)
    pub paper_mode: bool,
    /// Slippage applied in paper mode (bps)
    pub paper_slippage_bps: f64,
    /// Fill rate in paper mode (0.0–1.0)
    pub paper_fill_rate: f64,
}

impl Default for IbConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 7497, // TWS paper port
            client_id: 1,
            paper_mode: true,
            paper_slippage_bps: 5.0,
            paper_fill_rate: 0.98,
        }
    }
}

impl IbConfig {
    pub fn from_env() -> Self {
        Self {
            host: std::env::var("IB_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
            port: std::env::var("IB_PORT")
                .ok()
                .and_then(|p| p.parse().ok())
                .unwrap_or(7497),
            client_id: std::env::var("IB_CLIENT_ID")
                .ok()
                .and_then(|c| c.parse().ok())
                .unwrap_or(1),
            paper_mode: std::env::var("IB_PAPER_MODE")
                .map(|v| v != "false" && v != "0")
                .unwrap_or(true),
            paper_slippage_bps: std::env::var("IB_PAPER_SLIPPAGE_BPS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(5.0),
            paper_fill_rate: std::env::var("IB_PAPER_FILL_RATE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.98),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_order_type_tws_str() {
        assert_eq!(IbOrderType::Market.as_tws_str(), "MKT");
        assert_eq!(IbOrderType::Limit.as_tws_str(), "LMT");
        assert_eq!(IbOrderType::Stop.as_tws_str(), "STP");
        assert_eq!(IbOrderType::StopLimit.as_tws_str(), "STP LMT");
    }

    #[test]
    fn test_tif_tws_str() {
        assert_eq!(IbTif::Day.as_tws_str(), "DAY");
        assert_eq!(IbTif::Gtc.as_tws_str(), "GTC");
        assert_eq!(IbTif::Ioc.as_tws_str(), "IOC");
        assert_eq!(IbTif::Fok.as_tws_str(), "FOK");
    }

    #[test]
    fn test_config_defaults() {
        let cfg = IbConfig::default();
        assert_eq!(cfg.host, "127.0.0.1");
        assert_eq!(cfg.port, 7497);
        assert!(cfg.paper_mode);
    }
}
