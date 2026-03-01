use crate::sse::{MetricsSnapshot, SSEEvent};
use crate::AppState;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::stream::Stream;
use std::convert::Infallible;
use std::sync::Arc;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

/// SSE endpoint: `/api/stream`
///
/// Clients connect once and receive a continuous stream of typed events
/// (signal, position, trace, metrics, heartbeat).  The connection stays
/// open; the server pushes events as they happen.
pub(crate) async fn sse_handler(
    State(state): State<Arc<AppState>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.sse_bus().subscribe();

    // Wrap broadcast::Receiver in a tokio-stream BroadcastStream.
    // Lagged events are silently skipped.
    let stream = BroadcastStream::new(rx).filter_map(|result| match result {
        Ok(event) => Some(Ok(sse_event(event))),
        Err(_lagged) => None,
    });

    // Merge the broadcast stream with a periodic metrics heartbeat (every 2s).
    let heartbeat = tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(
        std::time::Duration::from_secs(2),
    ))
    .map(move |_| {
        Ok(sse_event(SSEEvent::Heartbeat {
            ts: chrono::Utc::now().timestamp(),
        }))
    });

    // Also publish a periodic metrics snapshot (every 2s) so the dashboard
    // gets live aggregated stats without polling.
    let metrics_state = state.clone();
    let metrics_tick = tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(
        std::time::Duration::from_secs(2),
    ))
    .map(move |_| {
        let s = &metrics_state;
        let total_pnl: f64 = s.positions.iter().map(|p| p.pnl_sol).sum();

        Ok(sse_event(SSEEvent::Metrics(MetricsSnapshot {
            signals_count: s.signals.len(),
            positions_count: s.positions.len(),
            pending_count: s.pending_signals.len(),
            traces_count: s.trace_store().count(),
            total_pnl,
        })))
    });

    // Combine all sources into a single stream.
    let merged = stream.merge(heartbeat).merge(metrics_tick);

    Sse::new(merged).keep_alive(KeepAlive::default())
}

/// Convert an SSEEvent into an axum SSE Event.
fn sse_event(event: SSEEvent) -> Event {
    let event_name = match &event {
        SSEEvent::Signal(_) => "signal",
        SSEEvent::Position(_) => "position",
        SSEEvent::Trace(_) => "trace",
        SSEEvent::Metrics(_) => "metrics",
        SSEEvent::Heartbeat { .. } => "heartbeat",
    };
    Event::default()
        .event(event_name)
        .json_data(&event)
        .unwrap_or_else(|_| Event::default().event("error").data("serialization error"))
}
