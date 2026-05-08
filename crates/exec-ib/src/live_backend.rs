use async_trait::async_trait;
use execution::traits::ExecutionBackend;
use execution::types::{BackendExecutionResult, ValidatedOrder};
use tracing::{info, warn};

use crate::tws_client::TwsClient;
use crate::types::{IbConfig, IbOrder, IbOrderStatus, IbOrderType, IbTif};

/// IB live execution backend. Connects to IB Gateway or TWS over TCP.
///
/// The TWS connection is stubbed — to enable real live trading, replace
/// `TwsClient::place_order` with a real TCP implementation.
pub struct IbLiveBackend {
    client: TwsClient,
}

impl IbLiveBackend {
    pub async fn new(config: IbConfig) -> Result<Self, String> {
        let mut client = TwsClient::new(config);
        client.connect().await?;
        Ok(Self { client })
    }
}

fn direction_to_action(direction: &factor_core::Direction) -> &str {
    match direction {
        factor_core::Direction::Buy | factor_core::Direction::Hold => "BUY",
        factor_core::Direction::Sell => "SELL",
    }
}

fn order_type_for(order: &ValidatedOrder) -> IbOrderType {
    // Use limit if urgency is low; market otherwise
    if order.urgency < 0.5 {
        IbOrderType::Limit
    } else {
        IbOrderType::Market
    }
}

#[async_trait]
impl ExecutionBackend for IbLiveBackend {
    async fn execute(&self, order: &ValidatedOrder) -> BackendExecutionResult {
        let start = std::time::Instant::now();

        let order_type = order_type_for(order);
        let limit_price = if order_type == IbOrderType::Limit {
            Some(order.price_at_signal)
        } else {
            None
        };

        let ib_order = IbOrder {
            client_order_id: order.order_id.clone(),
            symbol: order
                .token_symbol
                .clone()
                .unwrap_or_else(|| order.token_mint.clone()),
            exchange: "SMART".to_string(),
            currency: "USD".to_string(),
            sec_type: "STK".to_string(),
            action: direction_to_action(&order.direction).to_string(),
            quantity: order.amount.value,
            order_type,
            limit_price,
            stop_price: None,
            tif: IbTif::Day,
        };

        let response = match self.client.place_order(&ib_order).await {
            Ok(r) => r,
            Err(e) => {
                let elapsed = start.elapsed().as_millis() as u64;
                warn!(order_id = %order.order_id, error = %e, "IB live order failed");
                return BackendExecutionResult {
                    success: false,
                    tx_signature: None,
                    fill_price: None,
                    actual_slippage_bps: None,
                    execution_time_ms: elapsed,
                    error: Some(e.to_string()),
                };
            }
        };
        let elapsed = start.elapsed().as_millis() as u64;

        match response.status {
            IbOrderStatus::Submitted | IbOrderStatus::Filled | IbOrderStatus::PartiallyFilled => {
                info!(
                    order_id = %order.order_id,
                    ib_order_id = %response.order_id,
                    status = ?response.status,
                    "IB live order submitted"
                );
                BackendExecutionResult {
                    success: true,
                    tx_signature: Some(format!("ib-live-{}", response.order_id)),
                    fill_price: response.avg_fill_price,
                    actual_slippage_bps: None, // resolved on fill
                    execution_time_ms: elapsed,
                    error: None,
                }
            }
            IbOrderStatus::Rejected => {
                let err = response.error_message.unwrap_or_else(|| {
                    format!("IB rejected order (code: {:?})", response.error_code)
                });
                warn!(order_id = %order.order_id, error = %err, "IB live order rejected");
                BackendExecutionResult {
                    success: false,
                    tx_signature: None,
                    fill_price: None,
                    actual_slippage_bps: None,
                    execution_time_ms: elapsed,
                    error: Some(err),
                }
            }
            _ => BackendExecutionResult {
                success: false,
                tx_signature: None,
                fill_price: None,
                actual_slippage_bps: None,
                execution_time_ms: elapsed,
                error: Some("IB live: order in unknown state".to_string()),
            },
        }
    }

    async fn cancel(&self, order_id: &str) -> bool {
        // TWS cancel requires IB integer order_id; we store it as string prefix
        // In production: parse ib_order_id from order metadata
        let parsed_id = order_id
            .trim_start_matches("ib-live-")
            .parse::<i64>()
            .unwrap_or(0);
        self.client.cancel_order(parsed_id).await
    }

    fn name(&self) -> &str {
        "ib-live"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::IbConfig;
    use execution::types::{Amount, ValidatedOrder};

    async fn make_backend() -> IbLiveBackend {
        let config = IbConfig::default();
        IbLiveBackend::new(config)
            .await
            .expect("stub connect should succeed")
    }

    fn make_test_order() -> ValidatedOrder {
        ValidatedOrder {
            order_id: "test-ib-live-001".to_string(),
            token_mint: "AAPL".to_string(),
            token_symbol: Some("AAPL".to_string()),
            direction: factor_core::Direction::Buy,
            amount: Amount::shares(10.0),
            price_at_signal: 150.0,
            confidence: 0.85,
            estimated_slippage_bps: 5.0,
            estimated_total_cost_bps: 10.0,
            profitability_margin_bps: 50.0,
            max_slippage_bps: 50,
            urgency: 0.8,
            execution_backend: "ib-live".to_string(),
            signal_id: "sig-eq-003".to_string(),
            contributing_factors: vec!["equity-momentum".to_string()],
            chain: Some("ib".to_string()),
        }
    }

    #[tokio::test]
    async fn test_live_execute_stub_returns_error_when_not_connected() {
        let backend = make_backend().await;
        let order = make_test_order();
        let result = backend.execute(&order).await;
        // Stub TwsClient is not connected → place_order returns error → success: false
        assert!(!result.success);
        assert!(result.error.is_some());
        assert!(result.error.unwrap().contains("not connected"));
    }

    #[tokio::test]
    async fn test_cancel_stub() {
        let backend = make_backend().await;
        assert!(backend.cancel("ib-live-42").await);
    }

    #[tokio::test]
    async fn test_name() {
        let backend = make_backend().await;
        assert_eq!(backend.name(), "ib-live");
    }

    #[tokio::test]
    async fn test_low_urgency_returns_error_when_not_connected() {
        let backend = make_backend().await;
        let mut order = make_test_order();
        order.urgency = 0.3; // < 0.5 → limit
        let result = backend.execute(&order).await;
        // Not connected → error
        assert!(!result.success);
    }
}
