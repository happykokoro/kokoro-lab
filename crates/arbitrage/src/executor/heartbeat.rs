use std::sync::Arc;

use chrono::Utc;
use tracing::{debug, warn};

use shared::redis_streams::{RedisStreamClient, StreamNames};
use shared::types::{BotHeartbeat, ClusterBotStatus};

pub async fn run_heartbeat(
    redis: Arc<RedisStreamClient>,
    bot_id: String,
    user_id: String,
    capital_sol: f64,
) {
    let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(5));

    loop {
        interval.tick().await;

        let heartbeat = BotHeartbeat {
            bot_id: bot_id.clone(),
            user_id: user_id.clone(),
            status: ClusterBotStatus::Idle,
            capital_sol,
            active_opportunity: None,
            timestamp: Utc::now().timestamp(),
        };

        match redis
            .publish(StreamNames::CLUSTER_HEARTBEAT, &heartbeat)
            .await
        {
            Ok(_) => {
                debug!("Heartbeat sent for bot {}", bot_id);
            }
            Err(e) => {
                warn!("Failed to send heartbeat: {:#}", e);
            }
        }
    }
}
