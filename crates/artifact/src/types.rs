use kokoro_proto::artifact;
use prost::Message;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// Builder for constructing a StrategyArtifact with computed checksum.
pub struct ArtifactBuilder {
    name: String,
    version: String,
    description: String,
    pipeline: Option<artifact::PipelineConfig>,
    risk: Option<kokoro_proto::common::RiskConfig>,
    composition: Option<kokoro_proto::common::CompositionConfig>,
    execution: Option<artifact::ExecutionConfig>,
    metadata: HashMap<String, String>,
}

impl ArtifactBuilder {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            description: String::new(),
            pipeline: None,
            risk: None,
            composition: None,
            execution: None,
            metadata: HashMap::new(),
        }
    }

    pub fn description(mut self, desc: impl Into<String>) -> Self {
        self.description = desc.into();
        self
    }

    pub fn pipeline(mut self, config: artifact::PipelineConfig) -> Self {
        self.pipeline = Some(config);
        self
    }

    pub fn risk(mut self, config: kokoro_proto::common::RiskConfig) -> Self {
        self.risk = Some(config);
        self
    }

    pub fn composition(mut self, config: kokoro_proto::common::CompositionConfig) -> Self {
        self.composition = Some(config);
        self
    }

    pub fn execution(mut self, config: artifact::ExecutionConfig) -> Self {
        self.execution = Some(config);
        self
    }

    pub fn meta(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }

    /// Build the artifact, computing SHA-256 checksum over the serialized config.
    pub fn build(self) -> artifact::StrategyArtifact {
        let now_ms = chrono::Utc::now().timestamp_millis();

        // Build artifact without checksum first
        let mut artifact = artifact::StrategyArtifact {
            version: self.version,
            name: self.name,
            description: self.description,
            created_at_ms: now_ms,
            checksum: Vec::new(),
            pipeline: self.pipeline,
            risk: self.risk,
            composition: self.composition,
            execution: self.execution,
            metadata: self.metadata,
        };

        // Compute checksum over the encoded proto (with empty checksum field)
        let encoded = artifact.encode_to_vec();
        let hash = Sha256::digest(&encoded);
        artifact.checksum = hash.to_vec();

        artifact
    }
}
