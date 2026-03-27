use serde::{Deserialize, Serialize};

/// A message in the copilot conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotMessage {
    pub role: CopilotRole,
    pub content: String,
    pub timestamp: i64,
    /// Optional structured data attached to the message
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopilotRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub kind: String,
    pub label: String,
    pub data: serde_json::Value,
}

/// Result of an analysis operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisResult {
    pub summary: String,
    pub details: Vec<String>,
    pub recommendations: Vec<Recommendation>,
    pub confidence: f64,
}

/// A concrete recommendation from the copilot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recommendation {
    pub action: String,
    pub reason: String,
    pub priority: RecommendationPriority,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendationPriority {
    Low,
    Medium,
    High,
    Critical,
}
