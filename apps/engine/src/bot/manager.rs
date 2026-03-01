use std::sync::Arc;

use anyhow::Result;
use dashmap::DashMap;
use kokoro_proto::engine::BotStatusResponse;

use super::{Bot, BotStatus};
use crate::state::EngineState;

/// Manages multiple bot lifecycles.
pub struct BotManager {
    bots: DashMap<String, Bot>,
    max_bots: usize,
}

impl BotManager {
    pub fn new(max_bots: usize) -> Self {
        Self {
            bots: DashMap::new(),
            max_bots,
        }
    }

    pub fn deploy(
        &self,
        id: String,
        name: String,
        state: Arc<EngineState>,
        artifact_version: String,
    ) -> Result<()> {
        if self.bots.len() >= self.max_bots {
            anyhow::bail!("max bots reached ({}/{})", self.bots.len(), self.max_bots);
        }
        if self.bots.contains_key(&id) {
            anyhow::bail!("bot {} already exists", id);
        }
        let bot = Bot {
            id: id.clone(),
            name,
            state,
            status: BotStatus::Running,
            started_at: chrono::Utc::now().timestamp_millis(),
            artifact_version,
            trades_executed: 0,
        };
        self.bots.insert(id, bot);
        Ok(())
    }

    pub fn stop(&self, id: &str, _force: bool) -> Result<u32> {
        let mut bot = self
            .bots
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("bot {} not found", id))?;
        bot.status = BotStatus::Stopped;
        let open = bot.state.positions.len() as u32;
        Ok(open)
    }

    pub fn status(&self, id: &str) -> Option<BotStatusResponse> {
        self.bots.get(id).map(|bot| to_status_response(&bot))
    }

    #[allow(dead_code)]
    pub fn list(&self) -> Vec<BotStatusResponse> {
        self.bots.iter().map(|e| to_status_response(&e)).collect()
    }

    pub fn active_count(&self) -> u32 {
        self.bots
            .iter()
            .filter(|e| e.status == BotStatus::Running)
            .count() as u32
    }

    pub fn total_positions(&self) -> u32 {
        self.bots
            .iter()
            .map(|e| e.state.positions.len() as u32)
            .sum()
    }

    pub fn total_aum(&self) -> f64 {
        self.bots
            .iter()
            .flat_map(|e| {
                e.state
                    .positions
                    .iter()
                    .map(|p| p.value().amount_sol)
                    .collect::<Vec<_>>()
            })
            .sum()
    }
}

fn to_status_response(bot: &Bot) -> BotStatusResponse {
    let now = chrono::Utc::now().timestamp_millis();
    BotStatusResponse {
        bot_id: bot.id.clone(),
        bot_name: bot.name.clone(),
        state: bot.status.to_proto() as i32,
        started_at_ms: bot.started_at,
        uptime_secs: ((now - bot.started_at).max(0) / 1000) as u64,
        open_positions: bot.state.positions.len() as u32,
        total_pnl: bot.state.positions.iter().map(|p| p.value().pnl_sol).sum(),
        trades_executed: bot.trades_executed,
        artifact_version: bot.artifact_version.clone(),
    }
}
