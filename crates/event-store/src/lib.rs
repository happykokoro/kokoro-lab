// TODO(CIL): This crate uses std::fs directly, violating the CIL rule that crates/
// should contain pure business logic with no I/O. The fix: extract Event/EventType as
// pure types, define an EventStorage trait, and move FileEventStore to apps/ or services/.
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ══════════════════════════════════════════════════════════════════
//  Event types
// ══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub timestamp: i64,
    pub event_type: EventType,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    Signal,
    CompositionDecision,
    RiskDecision,
    TradeExecution,
    ParameterChange,
    FactorEnabled,
    FactorDisabled,
    StrategyReload,
    PositionOpened,
    PositionClosed,
}

// ══════════════════════════════════════════════════════════════════
//  EventStore — append-only log backed by JSON lines file
// ══════════════════════════════════════════════════════════════════

pub struct EventStore {
    path: PathBuf,
    writer: Mutex<File>,
    next_id: Mutex<u64>,
}

impl EventStore {
    /// Open or create an event store at the given path.
    /// Scans existing file to determine next ID.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();

        // Count existing events to determine next ID
        let next_id = if path.exists() {
            let file = File::open(&path)?;
            let reader = BufReader::new(file);
            let mut count = 0u64;
            for line in reader.lines() {
                let line = line?;
                if !line.trim().is_empty() {
                    if let Ok(event) = serde_json::from_str::<Event>(&line) {
                        count = count.max(event.id + 1);
                    }
                }
            }
            count
        } else {
            0
        };

        let writer = OpenOptions::new().create(true).append(true).open(&path)?;

        Ok(Self {
            path,
            writer: Mutex::new(writer),
            next_id: Mutex::new(next_id),
        })
    }

    /// Append an event. Returns the assigned event ID.
    pub fn append(&self, event_type: EventType, payload: serde_json::Value) -> Result<u64> {
        let mut next_id = self
            .next_id
            .lock()
            .map_err(|e| anyhow::anyhow!("next_id mutex poisoned: {}", e))?;
        let id = *next_id;
        *next_id += 1;

        let event = Event {
            id,
            timestamp: chrono::Utc::now().timestamp(),
            event_type,
            payload,
        };

        let mut writer = self
            .writer
            .lock()
            .map_err(|e| anyhow::anyhow!("writer mutex poisoned: {}", e))?;
        let line = serde_json::to_string(&event)?;
        writeln!(writer, "{}", line)?;

        Ok(id)
    }

    /// Query events by type, optionally filtered by time range.
    pub fn query(
        &self,
        event_type: Option<&EventType>,
        since: Option<i64>,
        until: Option<i64>,
        limit: Option<usize>,
    ) -> Result<Vec<Event>> {
        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);
        let mut results = Vec::new();

        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let event: Event = serde_json::from_str(&line)?;

            if let Some(et) = event_type {
                if &event.event_type != et {
                    continue;
                }
            }
            if let Some(s) = since {
                if event.timestamp < s {
                    continue;
                }
            }
            if let Some(u) = until {
                if event.timestamp > u {
                    continue;
                }
            }

            results.push(event);
            if let Some(lim) = limit {
                if results.len() >= lim {
                    break;
                }
            }
        }

        Ok(results)
    }

    /// Get total event count.
    pub fn count(&self) -> u64 {
        *self.next_id.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Count events of a specific type.
    pub fn count_by_type(&self, event_type: EventType) -> u64 {
        self.query(Some(&event_type), None, None, None)
            .map(|events| events.len() as u64)
            .unwrap_or(0)
    }

    /// Path to the backing file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_path() -> PathBuf {
        let dir = std::env::temp_dir().join("event-store-test");
        fs::create_dir_all(&dir).ok();
        dir.join(format!("test-{}.jsonl", uuid::Uuid::new_v4()))
    }

    #[test]
    fn test_append_and_query() {
        let path = temp_path();
        let store = EventStore::open(&path).unwrap();

        let id1 = store
            .append(
                EventType::Signal,
                serde_json::json!({"factor": "swap-momentum"}),
            )
            .unwrap();
        let id2 = store
            .append(
                EventType::RiskDecision,
                serde_json::json!({"approved": true}),
            )
            .unwrap();

        assert_eq!(id1, 0);
        assert_eq!(id2, 1);
        assert_eq!(store.count(), 2);

        let all = store.query(None, None, None, None).unwrap();
        assert_eq!(all.len(), 2);

        let signals = store
            .query(Some(&EventType::Signal), None, None, None)
            .unwrap();
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].event_type, EventType::Signal);

        fs::remove_file(&path).ok();
    }

    #[test]
    fn test_persistence_across_opens() {
        let path = temp_path();

        {
            let store = EventStore::open(&path).unwrap();
            store
                .append(EventType::Signal, serde_json::json!({}))
                .unwrap();
            store
                .append(EventType::Signal, serde_json::json!({}))
                .unwrap();
        }

        {
            let store = EventStore::open(&path).unwrap();
            assert_eq!(store.count(), 2);
            let id = store
                .append(EventType::RiskDecision, serde_json::json!({}))
                .unwrap();
            assert_eq!(id, 2);
        }

        fs::remove_file(&path).ok();
    }

    #[test]
    fn test_query_with_limit() {
        let path = temp_path();
        let store = EventStore::open(&path).unwrap();

        for _ in 0..10 {
            store
                .append(EventType::Signal, serde_json::json!({}))
                .unwrap();
        }

        let limited = store.query(None, None, None, Some(3)).unwrap();
        assert_eq!(limited.len(), 3);

        fs::remove_file(&path).ok();
    }
}
