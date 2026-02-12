// TODO(CIL): File I/O adapter lives in crates/ but should be in services/.
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncBufReadExt;

use crate::adapter::DataSourceAdapter;
use crate::bus::EventBus;
use crate::types::*;

/// Reads JSONL files line-by-line, parsing each line as a MarketEvent.
/// Used for replay mode.
pub struct JsonlFileSource {
    path: PathBuf,
    source_name: String,
}

impl JsonlFileSource {
    pub fn new(path: PathBuf) -> Self {
        let source_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("jsonl")
            .to_string();
        Self { path, source_name }
    }
}

#[async_trait]
impl DataSourceAdapter for JsonlFileSource {
    fn name(&self) -> &str {
        &self.source_name
    }

    fn asset_class(&self) -> AssetClass {
        AssetClass::CryptoDex
    }

    fn normalize(&self, raw: &[u8]) -> Option<MarketEvent> {
        serde_json::from_slice(raw).ok()
    }

    async fn run(&self, bus: Arc<dyn EventBus>) -> Result<(), AdapterError> {
        let file = tokio::fs::File::open(&self.path).await?;
        let reader = tokio::io::BufReader::new(file);
        let mut lines = reader.lines();

        while let Some(line) = lines.next_line().await? {
            if line.trim().is_empty() {
                continue;
            }
            if let Some(event) = self.normalize(line.as_bytes()) {
                bus.publish(&event)
                    .await
                    .map_err(|e| AdapterError::Parse(e.to_string()))?;
            } else {
                tracing::warn!(
                    "failed to parse JSONL line: {}",
                    &line[..line.len().min(100)]
                );
            }
        }

        Ok(())
    }

    fn parse_batch(&self, data: &[u8], _format: DataFormat) -> Vec<MarketEvent> {
        let text = match std::str::from_utf8(data) {
            Ok(t) => t,
            Err(_) => return Vec::new(),
        };
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}
