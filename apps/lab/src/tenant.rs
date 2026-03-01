use attribution::AttributionTracker;
use correlation::CorrelationMonitor;
use dashmap::DashMap;
use decision_trace::TraceStore;
use std::sync::Arc;

/// Per-tenant isolated state.
/// Each tenant gets independent signal, position, and analytics stores,
/// while sharing read-only market data and the pipeline configuration.
pub struct TenantContext {
    pub tenant_id: String,
    /// Per-tenant signals (key: "factor_name:token_mint")
    pub signals: DashMap<String, factor_core::AlphaSignal>,
    /// Per-tenant pending composed signals
    pub pending_signals: DashMap<String, factor_core::ComposedSignal>,
    /// Per-tenant positions (key: position.id)
    pub positions: DashMap<String, shared::types::Position>,
    /// Per-tenant tracked wallets
    pub tracked_wallets: DashMap<String, shared::types::TrackedWallet>,
    /// Per-tenant factor attribution
    pub attribution: Arc<AttributionTracker>,
    /// Per-tenant correlation monitor
    pub correlation: Arc<CorrelationMonitor>,
    /// Per-tenant decision trace store
    pub trace_store: Arc<TraceStore>,
}

impl TenantContext {
    pub fn new(tenant_id: String, correlation_threshold: f64) -> Self {
        Self {
            tenant_id,
            signals: DashMap::new(),
            pending_signals: DashMap::new(),
            positions: DashMap::new(),
            tracked_wallets: DashMap::new(),
            attribution: Arc::new(AttributionTracker::new()),
            correlation: Arc::new(CorrelationMonitor::new(correlation_threshold)),
            trace_store: Arc::new(TraceStore::new(1000)),
        }
    }
}

/// Manages per-tenant contexts with lazy creation.
/// Thread-safe via DashMap — tenants are created on first access.
pub struct TenantManager {
    tenants: DashMap<String, Arc<TenantContext>>,
    correlation_threshold: f64,
}

/// Default tenant ID for single-user/backward-compatible mode.
pub const DEFAULT_TENANT: &str = "default";

impl TenantManager {
    pub fn new(correlation_threshold: f64) -> Self {
        Self {
            tenants: DashMap::new(),
            correlation_threshold,
        }
    }

    /// Get or create a tenant context.
    pub fn get_or_create(&self, tenant_id: &str) -> Arc<TenantContext> {
        self.tenants
            .entry(tenant_id.to_string())
            .or_insert_with(|| {
                Arc::new(TenantContext::new(
                    tenant_id.to_string(),
                    self.correlation_threshold,
                ))
            })
            .clone()
    }

    /// Get the default tenant (backward compatibility for single-user mode).
    pub fn default_tenant(&self) -> Arc<TenantContext> {
        self.get_or_create(DEFAULT_TENANT)
    }

    /// List all active tenant IDs.
    pub fn tenant_ids(&self) -> Vec<String> {
        self.tenants.iter().map(|e| e.key().clone()).collect()
    }

    /// Get total resource usage across all tenants.
    pub fn resource_usage(&self) -> TenantResourceUsage {
        let mut total_positions = 0usize;
        let mut total_signals = 0usize;
        let mut tenant_count = 0usize;

        for entry in self.tenants.iter() {
            tenant_count += 1;
            total_positions += entry.value().positions.len();
            total_signals += entry.value().signals.len();
        }

        TenantResourceUsage {
            tenant_count,
            total_positions,
            total_signals,
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct TenantResourceUsage {
    pub tenant_count: usize,
    pub total_positions: usize,
    pub total_signals: usize,
}

/// Axum extractor for tenant ID from request headers.
/// Falls back to "default" if no X-Tenant-Id header is present.
pub struct TenantId(pub String);

impl<S> axum::extract::FromRequestParts<S> for TenantId
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        let tenant_id = parts
            .headers
            .get("x-tenant-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(DEFAULT_TENANT)
            .to_string();
        Ok(TenantId(tenant_id))
    }
}
