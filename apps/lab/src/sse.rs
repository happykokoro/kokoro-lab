use serde::Serialize;
use tokio::sync::broadcast;

/// Capacity of the SSE broadcast channel.  If a slow client falls behind
/// by more than this many events it will be disconnected (lagged).
const CHANNEL_CAPACITY: usize = 256;

// ══════════════════════════════════════════════════════════════════
//  SSE Event Types
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SSEEvent {
    Signal(SignalEvent),
    Position(PositionEvent),
    Trace(TraceEvent),
    Metrics(MetricsSnapshot),
    Heartbeat { ts: i64 },
}

#[derive(Debug, Clone, Serialize)]
pub struct SignalEvent {
    pub factor_name: String,
    pub token_mint: String,
    pub direction: String,
    pub confidence: f64,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PositionEvent {
    pub id: String,
    pub token_mint: String,
    pub direction: String,
    pub amount_sol: f64,
    pub entry_price: f64,
    pub unrealized_pnl: f64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceEvent {
    pub trace_id: String,
    pub token_mint: String,
    pub final_action: String,
    pub factor_count: usize,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricsSnapshot {
    pub signals_count: usize,
    pub positions_count: usize,
    pub pending_count: usize,
    pub traces_count: usize,
    pub total_pnl: f64,
}

// ══════════════════════════════════════════════════════════════════
//  Broadcast Bus
// ══════════════════════════════════════════════════════════════════

/// Wrapper around a `broadcast::Sender` with fire-and-forget semantics.
#[derive(Clone)]
pub struct SSEBus {
    tx: broadcast::Sender<SSEEvent>,
}

impl Default for SSEBus {
    fn default() -> Self {
        Self::new()
    }
}

impl SSEBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
        Self { tx }
    }

    /// Publish an event.  Returns silently if there are no active receivers.
    pub fn publish(&self, event: SSEEvent) {
        let _ = self.tx.send(event);
    }

    /// Subscribe to the event stream.
    pub fn subscribe(&self) -> broadcast::Receiver<SSEEvent> {
        self.tx.subscribe()
    }
}
