/// IB TWS TCP protocol client stub.
///
/// The IB TWS API uses a proprietary binary protocol over TCP.
/// A full implementation requires:
///   1. TCP handshake with version negotiation (send "API\0" + length-prefixed field pairs)
///   2. Client ID + optional start API message
///   3. Asynchronous message loop (server pushes responses)
///   4. Order placement via PLACE_ORDER (msg_id=3) encoded field arrays
///
/// This stub provides the connection structure and encoding helpers.
/// Real TWS integration should use the `ibapi` crate or implement
/// the EClient/EReader pattern from the official Python/Java API.
use crate::types::{IbConfig, IbOrder, IbOrderResponse, IbOrderStatus};
use tracing::warn;

/// Stub TWS client — holds connection config but does not actually connect.
/// Replace with a real TCP client (e.g., `ibapi` crate) for live trading.
pub struct TwsClient {
    config: IbConfig,
    connected: bool,
    next_order_id: std::sync::atomic::AtomicI64,
}

impl TwsClient {
    pub fn new(config: IbConfig) -> Self {
        Self {
            config,
            connected: false,
            next_order_id: std::sync::atomic::AtomicI64::new(1),
        }
    }

    /// Attempt to establish a TCP connection to IB Gateway/TWS.
    /// Stub mode: marks client as not connected and logs a warning.
    pub async fn connect(&mut self) -> Result<(), String> {
        self.connected = false;
        warn!(
            host = %self.config.host,
            port = %self.config.port,
            client_id = %self.config.client_id,
            "IB TWS connection is stub — not connected to real TWS gateway. \
             To enable live trading, implement TwsClient using the ibapi crate \
             or the IB EClient/EReader TCP protocol."
        );
        // In a real implementation:
        //   let stream = TcpStream::connect((host, port)).await?;
        //   send_handshake(&mut stream, client_id).await?;
        //   self.connected = true;
        Ok(())
    }

    /// Submit an order. Returns an error if not connected to TWS.
    pub async fn place_order(&self, order: &IbOrder) -> anyhow::Result<IbOrderResponse> {
        if !self.connected {
            return Err(anyhow::anyhow!(
                "IB TWS not connected — stub client cannot place real orders"
            ));
        }

        let order_id = self
            .next_order_id
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        warn!(
            client_order_id = %order.client_order_id,
            symbol = %order.symbol,
            action = %order.action,
            quantity = %order.quantity,
            order_type = ?order.order_type,
            "IB TWS stub: place_order — no real TWS connection. order_id={order_id}"
        );

        Ok(IbOrderResponse {
            order_id,
            status: IbOrderStatus::Submitted,
            filled: 0.0,
            avg_fill_price: None,
            error_code: None,
            error_message: None,
        })
    }

    /// Cancel an order by IB order ID. Stub always returns true.
    pub async fn cancel_order(&self, order_id: i64) -> bool {
        warn!(
            order_id = %order_id,
            "IB TWS stub: cancel_order — no real TWS connection"
        );
        true
    }
}

/// Encode a TWS field (null-terminated string).
/// Used in the real TWS binary protocol.
#[allow(dead_code)]
fn encode_field(field: &str) -> Vec<u8> {
    let mut bytes = field.as_bytes().to_vec();
    bytes.push(0); // null terminator
    bytes
}

/// Build a TWS PLACE_ORDER message body (simplified field list).
/// In production, use the full field list from the EClient.placeOrder implementation.
#[allow(dead_code)]
fn build_place_order_message(order_id: i64, order: &IbOrder) -> Vec<u8> {
    let mut msg = Vec::new();
    // Message type: PLACE_ORDER = 3
    msg.extend(encode_field("3"));
    msg.extend(encode_field(&order_id.to_string()));
    // Contract fields
    msg.extend(encode_field(&order.symbol));
    msg.extend(encode_field(&order.sec_type));
    msg.extend(encode_field("")); // lastTradeDateOrContractMonth
    msg.extend(encode_field("0")); // strike
    msg.extend(encode_field("")); // right (P/C)
    msg.extend(encode_field("")); // multiplier
    msg.extend(encode_field(&order.exchange));
    msg.extend(encode_field("")); // primaryExch
    msg.extend(encode_field(&order.currency));
    msg.extend(encode_field("")); // localSymbol
    msg.extend(encode_field("")); // tradingClass
    msg.extend(encode_field("0")); // secIdType
    msg.extend(encode_field("")); // secId
                                  // Order fields
    msg.extend(encode_field(&order.action));
    msg.extend(encode_field(&order.quantity.to_string()));
    msg.extend(encode_field(order.order_type.as_tws_str()));
    msg.extend(encode_field(
        &order
            .limit_price
            .map(|p| p.to_string())
            .unwrap_or_else(|| "1.7976931348623157E308".to_string()),
    ));
    msg.extend(encode_field(
        &order
            .stop_price
            .map(|p| p.to_string())
            .unwrap_or_else(|| "1.7976931348623157E308".to_string()),
    ));
    msg.extend(encode_field(order.tif.as_tws_str()));
    msg
}
