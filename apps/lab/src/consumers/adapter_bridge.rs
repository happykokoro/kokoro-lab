use crate::AppState;
use data_source::{DataSourceAdapter, EventBus, MarketEvent};
use factor_core::{FactorInput, FactorInputType};
use std::sync::Arc;
use tracing::{debug, info, warn};

use super::pipeline::run_pipeline;

/// Convert a MarketEvent from the data-source crate into a FactorInput.
pub fn market_event_to_factor_input(event: &MarketEvent) -> Option<FactorInput> {
    let input_type = match event.event_type.as_str() {
        "swap" => FactorInputType::Swap,
        "price" | "price_update" => FactorInputType::PriceUpdate,
        "ofi" | "ofi_update" => FactorInputType::OfiUpdate,
        "cluster" | "cluster_event" => FactorInputType::ClusterEvent,
        "pool_state" | "depth_update" => FactorInputType::DepthUpdate,
        "equity_bar" => FactorInputType::EquityBar,
        "options_chain" => FactorInputType::OptionsChain,
        "forex_tick" => FactorInputType::ForexTick,
        "market_update" | "prediction_market" => FactorInputType::PredictionMarket,
        other => {
            debug!("unknown MarketEvent type '{}', skipping", other);
            return None;
        }
    };

    let token_mint = if !event.asset.is_empty() {
        event.asset.clone()
    } else {
        event
            .payload
            .get("token_mint")
            .and_then(|v| v.as_str())
            .map(String::from)?
    };

    let timestamp = event.timestamp_ms;

    Some(FactorInput {
        input_type,
        token_mint,
        timestamp,
        payload: event.payload.clone(),
        chain: None,
    })
}

/// Run a DataSourceAdapter, feeding its MarketEvents through the factor pipeline.
///
/// This is the bridge between the generic adapter pattern and the lab's pipeline.
/// It creates a simple in-memory event bus that converts MarketEvents to FactorInputs
/// and runs them through the pipeline.
pub async fn run_adapter(state: Arc<AppState>, adapter: Arc<dyn DataSourceAdapter>) {
    info!("Starting adapter: {}", adapter.name());

    let bus = Arc::new(PipelineBridge {
        state: state.clone(),
    });

    if let Err(e) = adapter.run(bus).await {
        warn!("Adapter '{}' failed: {}", adapter.name(), e);
    }
}

/// An EventBus implementation that feeds MarketEvents directly into the factor pipeline.
struct PipelineBridge {
    state: Arc<AppState>,
}

#[async_trait::async_trait]
impl EventBus for PipelineBridge {
    async fn publish(&self, event: &MarketEvent) -> Result<(), data_source::BusError> {
        if let Some(factor_input) = market_event_to_factor_input(event) {
            // Update blackboard price if this is a price event
            if factor_input.input_type == FactorInputType::PriceUpdate {
                if let Some(price) = event.payload.get("price").and_then(|p| p.as_f64()) {
                    self.state
                        .blackboard
                        .set(&format!("price:{}", factor_input.token_mint), price);
                }
            }

            // Accumulate polymarket markets in blackboard for API access
            if factor_input.input_type == FactorInputType::PredictionMarket {
                self.state
                    .blackboard
                    .set(&format!("last_event:stream:polymarket:{}", factor_input.token_mint), event.payload.clone());
                // Maintain market list (append-only, capped)
                let mut markets: Vec<serde_json::Value> = self.state
                    .blackboard
                    .get::<Vec<serde_json::Value>>("polymarket:markets")
                    .unwrap_or_default();
                // Replace existing entry or append
                if let Some(pos) = markets.iter().position(|m| {
                    m.get("condition_id").and_then(serde_json::Value::as_str) == Some(factor_input.token_mint.as_str())
                }) {
                    markets[pos] = event.payload.clone();
                } else {
                    markets.push(event.payload.clone());
                }
                // Cap at 200 markets
                if markets.len() > 200 {
                    markets = markets.split_off(markets.len() - 200);
                }
                self.state.blackboard.set("polymarket:markets", markets);
            }

            run_pipeline(&self.state, factor_input).await;
        }
        Ok(())
    }

    async fn subscribe(
        &self,
        _filter: data_source::EventFilter,
    ) -> Result<
        std::pin::Pin<Box<dyn futures::Stream<Item = MarketEvent> + Send>>,
        data_source::BusError,
    > {
        // Pipeline bridge is publish-only; subscribing is not supported.
        Err(data_source::BusError::Subscribe(
            "PipelineBridge is publish-only".to_string(),
        ))
    }
}
