use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use tracing::{debug, warn};

use super::channels;
use super::config::{AlertConfigStore, AlertHistoryEntry};
use crate::sse::{SSEBus, SSEEvent};

/// Background task that subscribes to the SSE bus and dispatches alerts
/// to all enabled channels, respecting preferences and rate limits.
pub async fn run_alert_dispatcher(bus: SSEBus, config_store: Arc<AlertConfigStore>) {
    let mut rx = bus.subscribe();
    let rate_limiter = Arc::new(Mutex::new(RateLimiter::new()));

    loop {
        let event = match rx.recv().await {
            Ok(e) => e,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                debug!("Alert dispatcher lagged by {} events", n);
                continue;
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                warn!("SSE bus closed, alert dispatcher shutting down");
                return;
            }
        };

        // Determine if this event should trigger an alert
        let prefs = config_store.get_preferences().await;
        let alert = match &event {
            SSEEvent::Signal(sig) => {
                if sig.confidence >= prefs.signal_threshold {
                    Some((
                        "signal",
                        format!("Signal: {} {}", sig.direction, sig.token_mint),
                        format!(
                            "Factor: {}\nConfidence: {:.0}%\nToken: {}",
                            sig.factor_name,
                            sig.confidence * 100.0,
                            sig.token_mint,
                        ),
                    ))
                } else {
                    None
                }
            }
            SSEEvent::Position(pos) if prefs.position_alerts => Some((
                "position",
                format!("Position: {} {}", pos.direction, pos.token_mint),
                format!(
                    "Amount: {:.4} SOL\nEntry: {:.6}\nStatus: {}",
                    pos.amount_sol, pos.entry_price, pos.status,
                ),
            )),
            SSEEvent::Trace(trace) if prefs.risk_alerts && trace.final_action != "executed" => {
                Some((
                    "risk",
                    format!("Risk: {} — {}", trace.final_action, trace.token_mint),
                    format!(
                        "Decision: {}\nFactors: {}\nToken: {}",
                        trace.final_action, trace.factor_count, trace.token_mint,
                    ),
                ))
            }
            _ => None,
        };

        let (alert_type, title, body) = match alert {
            Some(a) => a,
            None => continue,
        };

        // Rate limit check
        {
            let mut limiter = rate_limiter.lock().await;
            if !limiter.allow(prefs.max_per_minute) {
                debug!("Alert rate limited ({}/min)", prefs.max_per_minute);
                continue;
            }
        }

        // Dispatch to all enabled channels
        let enabled_channels = config_store.get_channels().await;
        for channel in enabled_channels.iter().filter(|c| c.enabled) {
            let channel = channel.clone();
            let title = title.clone();
            let body = body.clone();
            let store = config_store.clone();
            let alert_type = alert_type.to_string();

            tokio::spawn(async move {
                let result = channels::send(&channel, &title, &body).await;
                let entry = AlertHistoryEntry {
                    timestamp: chrono::Utc::now().timestamp(),
                    channel_id: channel.id.clone(),
                    alert_type,
                    message: title,
                    success: result.is_ok(),
                    error: result.err().map(|e| e.to_string()),
                };
                store.push_history(entry).await;
            });
        }
    }
}

// ─── Rate Limiter ──────────────────────────────────────────

struct RateLimiter {
    timestamps: Vec<Instant>,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            timestamps: Vec::new(),
        }
    }

    fn allow(&mut self, max_per_minute: u32) -> bool {
        let now = Instant::now();
        let cutoff = now - std::time::Duration::from_secs(60);
        self.timestamps.retain(|t| *t > cutoff);
        if self.timestamps.len() >= max_per_minute as usize {
            return false;
        }
        self.timestamps.push(now);
        true
    }
}
