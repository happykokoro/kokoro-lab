// TODO(CIL): File I/O adapter lives in crates/ but should be in services/.
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::Arc;

use crate::adapter::DataSourceAdapter;
use crate::bus::EventBus;
use crate::types::*;

/// Column mapping for OHLCV CSV files.
#[derive(Debug, Clone)]
pub struct CsvColumnMap {
    pub timestamp: String,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: Option<String>,
}

impl Default for CsvColumnMap {
    fn default() -> Self {
        Self {
            timestamp: "timestamp".into(),
            open: "open".into(),
            high: "high".into(),
            low: "low".into(),
            close: "close".into(),
            volume: Some("volume".into()),
        }
    }
}

/// Reads OHLCV CSV files with configurable column mapping.
pub struct CsvFileSource {
    path: PathBuf,
    column_map: CsvColumnMap,
    source_name: String,
}

impl CsvFileSource {
    pub fn new(path: PathBuf, column_map: Option<CsvColumnMap>) -> Self {
        let source_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("csv")
            .to_string();
        Self {
            path,
            column_map: column_map.unwrap_or_default(),
            source_name,
        }
    }

    fn parse_records(&self, data: &[u8]) -> Vec<MarketEvent> {
        let mut reader = ::csv::ReaderBuilder::new()
            .has_headers(true)
            .from_reader(data);

        let headers = match reader.headers() {
            Ok(h) => h.clone(),
            Err(_) => return Vec::new(),
        };

        let ts_idx = headers.iter().position(|h| h == self.column_map.timestamp);
        let open_idx = headers.iter().position(|h| h == self.column_map.open);
        let high_idx = headers.iter().position(|h| h == self.column_map.high);
        let low_idx = headers.iter().position(|h| h == self.column_map.low);
        let close_idx = headers.iter().position(|h| h == self.column_map.close);
        let vol_idx = self
            .column_map
            .volume
            .as_ref()
            .and_then(|v| headers.iter().position(|h| h == v.as_str()));

        let (ts_idx, open_idx, high_idx, low_idx, close_idx) =
            match (ts_idx, open_idx, high_idx, low_idx, close_idx) {
                (Some(a), Some(b), Some(c), Some(d), Some(e)) => (a, b, c, d, e),
                _ => return Vec::new(),
            };

        let mut events = Vec::new();
        for record in reader.records().flatten() {
            let timestamp_ms: i64 = match record.get(ts_idx).and_then(|v| v.parse().ok()) {
                Some(ts) => ts,
                None => continue,
            };
            let open: f64 = record
                .get(open_idx)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);
            let high: f64 = record
                .get(high_idx)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);
            let low: f64 = record
                .get(low_idx)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);
            let close: f64 = record
                .get(close_idx)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);
            let volume: f64 = vol_idx
                .and_then(|i| record.get(i))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);

            let payload = serde_json::json!({
                "open": open,
                "high": high,
                "low": low,
                "close": close,
                "volume": volume,
            });

            events.push(MarketEvent {
                source: self.source_name.clone(),
                asset: String::new(),
                timestamp_ms,
                asset_class: "crypto_dex".to_string(),
                event_type: "price_update".to_string(),
                payload,
            });
        }
        events
    }
}

#[async_trait]
impl DataSourceAdapter for CsvFileSource {
    fn name(&self) -> &str {
        &self.source_name
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::CryptoDex
    }

    fn normalize(&self, _raw: &[u8]) -> Option<MarketEvent> {
        // CSV normalization requires header context; use parse_batch instead
        None
    }

    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        let data = tokio::fs::read(&self.path).await?;
        let events = self.parse_records(&data);
        for event in &events {
            bus.publish(event)
                .await
                .map_err(|e| AdapterError::Parse(e.to_string()))?;
        }
        Ok(())
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        self.parse_records(data)
    }
}
