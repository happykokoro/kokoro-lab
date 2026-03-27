use anyhow::Result;
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};

use factor_core::AlphaFactor;

use crate::runtime::{WasmFactor, WasmLimits};

/// Metadata for an uploaded WASM factor module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmFactorMeta {
    pub id: String,
    pub name: String,
    pub uploaded_at: DateTime<Utc>,
    pub size_bytes: usize,
    pub status: WasmFactorStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WasmFactorStatus {
    /// Uploaded but not yet validated.
    Pending,
    /// Validated and ready to use.
    Active,
    /// Failed validation or compilation.
    Failed,
    /// Disabled by user.
    Disabled,
}

/// In-memory store for uploaded WASM factor modules.
/// Stores both the raw bytes (for re-instantiation) and metadata.
pub struct WasmFactorStore {
    modules: DashMap<String, StoredModule>,
    limits: WasmLimits,
}

struct StoredModule {
    meta: WasmFactorMeta,
    wasm_bytes: Vec<u8>,
}

impl WasmFactorStore {
    pub fn new(limits: WasmLimits) -> Self {
        Self {
            modules: DashMap::new(),
            limits,
        }
    }

    /// Upload a WASM module. Validates it by attempting to load.
    pub fn upload(&self, id: String, wasm_bytes: Vec<u8>) -> Result<WasmFactorMeta> {
        let size_bytes = wasm_bytes.len();

        // Validate: try to instantiate
        match WasmFactor::from_bytes(&wasm_bytes, self.limits.clone()) {
            Ok(factor) => {
                let meta = WasmFactorMeta {
                    id: id.clone(),
                    name: factor.name().to_string(),
                    uploaded_at: Utc::now(),
                    size_bytes,
                    status: WasmFactorStatus::Active,
                    error: None,
                };
                self.modules.insert(
                    id,
                    StoredModule {
                        meta: meta.clone(),
                        wasm_bytes,
                    },
                );
                Ok(meta)
            }
            Err(e) => {
                let meta = WasmFactorMeta {
                    id: id.clone(),
                    name: "unknown".into(),
                    uploaded_at: Utc::now(),
                    size_bytes,
                    status: WasmFactorStatus::Failed,
                    error: Some(e.to_string()),
                };
                self.modules.insert(
                    id,
                    StoredModule {
                        meta: meta.clone(),
                        wasm_bytes,
                    },
                );
                Ok(meta)
            }
        }
    }

    /// Create a fresh WasmFactor instance from stored bytes.
    pub fn instantiate(&self, id: &str) -> Result<WasmFactor> {
        let entry = self
            .modules
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("factor module not found: {id}"))?;

        if entry.meta.status != WasmFactorStatus::Active {
            anyhow::bail!("factor module is not active: {:?}", entry.meta.status);
        }

        WasmFactor::from_bytes(&entry.wasm_bytes, self.limits.clone())
    }

    /// List all uploaded factor modules.
    pub fn list(&self) -> Vec<WasmFactorMeta> {
        self.modules
            .iter()
            .map(|entry| entry.value().meta.clone())
            .collect()
    }

    /// Get metadata for a specific module.
    pub fn get_meta(&self, id: &str) -> Option<WasmFactorMeta> {
        self.modules.get(id).map(|e| e.value().meta.clone())
    }

    /// Delete a module.
    pub fn delete(&self, id: &str) -> bool {
        self.modules.remove(id).is_some()
    }

    /// Get all active factor IDs.
    pub fn active_ids(&self) -> Vec<String> {
        self.modules
            .iter()
            .filter(|e| e.value().meta.status == WasmFactorStatus::Active)
            .map(|e| e.key().clone())
            .collect()
    }
}
