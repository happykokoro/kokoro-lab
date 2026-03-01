use crate::AppState;
use data_source::DataSourceAdapter;
use shared::redis_streams::StreamNames;
use std::sync::Arc;
use tracing::info;

use super::adapter_bridge::run_adapter;

/// Registry of DataSourceAdapters that the lab can run concurrently.
pub struct AdapterRegistry {
    adapters: Vec<Arc<dyn DataSourceAdapter>>,
}

impl AdapterRegistry {
    pub fn new() -> Self {
        Self {
            adapters: Vec::new(),
        }
    }

    pub fn register(&mut self, adapter: Arc<dyn DataSourceAdapter>) {
        info!("Registered adapter: {}", adapter.name());
        self.adapters.push(adapter);
    }

    /// Spawn all registered adapters as background tasks feeding into the pipeline.
    pub fn spawn_all(self, state: Arc<AppState>) {
        for adapter in self.adapters {
            let s = state.clone();
            tokio::spawn(async move {
                run_adapter(s, adapter).await;
            });
        }
    }
}

/// Build the default set of Redis stream adapters for live mode.
pub fn build_redis_adapters(redis_url: &str) -> AdapterRegistry {
    use data_source::adapters::redis::RedisStreamAdapter;

    let group = "lab-adapter-group";
    let streams = [
        StreamNames::SWAPS,
        StreamNames::PRICE_UPDATES,
        StreamNames::OFI_UPDATES,
        StreamNames::CLUSTER_EVENTS,
        StreamNames::POOL_STATE,
    ];

    let mut registry = AdapterRegistry::new();
    for stream in streams {
        let adapter = RedisStreamAdapter::new(redis_url, stream, group);
        registry.register(Arc::new(adapter));
    }

    // Polymarket adapter (polls Gamma API directly, no Redis stream needed)
    #[cfg(feature = "polymarket")]
    {
        let min_liquidity: f64 = std::env::var("POLYMARKET_MIN_LIQUIDITY")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1000.0);
        let scan_interval: u64 = std::env::var("POLYMARKET_SCAN_INTERVAL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(120);
        let poly_adapter = polymarket_data::PolymarketAdapter::new(min_liquidity, scan_interval);
        registry.register(Arc::new(poly_adapter));
    }

    info!("Built {} Redis stream adapters", streams.len());
    registry
}

/// Build equity data adapters (Alpaca) if configured via env vars.
pub fn build_equity_adapters() -> AdapterRegistry {
    let mut registry = AdapterRegistry::new();

    if let Some(config) = equity_data::types::AlpacaConfig::from_env() {
        let adapter = equity_data::AlpacaEquityAdapter::new(config, 60);
        registry.register(Arc::new(adapter));
        info!("Registered Alpaca equity adapter");
    } else {
        info!("Alpaca equity adapter not configured (APCA_API_KEY_ID not set)");
    }

    registry
}

/// Build options data adapters if configured via env vars.
pub fn build_options_adapters() -> AdapterRegistry {
    let mut registry = AdapterRegistry::new();

    let config = options_data::OptionsDataConfig::from_env();
    if !config.symbols.is_empty() {
        let adapter = options_data::OptionsDataAdapter::new(config);
        registry.register(Arc::new(adapter));
        info!("Registered options data adapter");
    } else {
        info!("Options data adapter not configured (OPTIONS_SYMBOLS empty)");
    }

    registry
}
