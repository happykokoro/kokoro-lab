pub mod manager;

pub use manager::BotManager;

use std::sync::Arc;

use crate::state::EngineState;

/// A Bot wraps a frozen pipeline + state for one strategy deployment.
pub struct Bot {
    pub id: String,
    pub name: String,
    pub state: Arc<EngineState>,
    pub status: BotStatus,
    pub started_at: i64,
    pub artifact_version: String,
    pub trades_executed: u32,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotStatus {
    Starting,
    Running,
    Paused,
    Stopping,
    Stopped,
    Error,
}

impl BotStatus {
    pub fn to_proto(self) -> kokoro_proto::engine::BotState {
        match self {
            BotStatus::Starting => kokoro_proto::engine::BotState::Starting,
            BotStatus::Running => kokoro_proto::engine::BotState::Running,
            BotStatus::Paused => kokoro_proto::engine::BotState::Paused,
            BotStatus::Stopping => kokoro_proto::engine::BotState::Stopping,
            BotStatus::Stopped => kokoro_proto::engine::BotState::Stopped,
            BotStatus::Error => kokoro_proto::engine::BotState::Error,
        }
    }
}
