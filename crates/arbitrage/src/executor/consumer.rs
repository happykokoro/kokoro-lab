use std::sync::Arc;

use tokio::sync::Semaphore;
use tracing::{debug, info, warn};

use shared::redis_streams::{RedisStreamClient, StreamNames};
use shared::types::{BotType, Opportunity};

use super::core::ArbitrageExecutor;
use super::metrics::Metrics;

pub async fn run_consumer(
    redis: Arc<RedisStreamClient>,
    executor: Arc<ArbitrageExecutor>,
    bot_id: String,
    metrics: Arc<Metrics>,
    semaphore: Arc<Semaphore>,
    cooldown_ms: u64,
) {
    info!("Arbitrage consumer started (bot_id={})", bot_id);

    loop {
        match redis
            .consume::<Opportunity>(StreamNames::CLUSTER_OPPORTUNITIES, 5, 5000)
            .await
        {
            Ok(messages) => {
                let mut ids = Vec::new();

                for (id, opportunity) in &messages {
                    let now = chrono::Utc::now().timestamp();
                    if opportunity.expires_at < now {
                        debug!("Skipping expired opportunity: {}", opportunity.id);
                        ids.push(id.clone());
                        continue;
                    }

                    if opportunity.opportunity_type != BotType::Arbitrage {
                        debug!("Skipping non-arbitrage opportunity: {}", opportunity.id);
                        ids.push(id.clone());
                        continue;
                    }

                    if let Some(ref assigned) = opportunity.assigned_bot_id {
                        if assigned != &bot_id {
                            debug!(
                                "Skipping opportunity {} assigned to {}",
                                opportunity.id, assigned
                            );
                            ids.push(id.clone());
                            continue;
                        }
                    } else {
                        debug!("Skipping unassigned opportunity: {}", opportunity.id);
                        ids.push(id.clone());
                        continue;
                    }

                    info!(
                        "Executing arbitrage opportunity: {} (token={})",
                        opportunity.id, opportunity.token_mint
                    );

                    metrics.record_opportunity_received();

                    let _permit = semaphore.acquire().await.expect("Semaphore closed");

                    let result = executor.execute(opportunity).await;

                    drop(_permit);

                    match redis.publish(StreamNames::CLUSTER_RESULTS, &result).await {
                        Ok(stream_id) => {
                            info!(
                                "Published execution result: opp={} success={} stream_id={}",
                                result.opportunity_id, result.success, stream_id
                            );
                        }
                        Err(e) => {
                            warn!(
                                "Failed to publish execution result for {}: {:#}",
                                result.opportunity_id, e
                            );
                        }
                    }

                    ids.push(id.clone());

                    if cooldown_ms > 0 {
                        tokio::time::sleep(tokio::time::Duration::from_millis(cooldown_ms)).await;
                    }
                }

                if !ids.is_empty() {
                    if let Err(e) = redis
                        .ack_batch(StreamNames::CLUSTER_OPPORTUNITIES, &ids)
                        .await
                    {
                        warn!("Failed to ACK messages: {:#}", e);
                    }
                }
            }
            Err(e) => {
                warn!("Error consuming opportunities: {:#}", e);
                tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            }
        }
    }
}
