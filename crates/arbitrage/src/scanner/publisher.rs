use std::sync::Arc;

use chrono::Utc;
use tracing::{info, warn};
use uuid::Uuid;

use shared::types::{BotType, Opportunity, OpportunitySource, OpportunityStatus, SignalAction};
use shared::{RedisStreamClient, StreamNames};

use super::core::ArbitrageCandidate;

pub struct OpportunityPublisher {
    redis: Arc<RedisStreamClient>,
    opportunity_ttl_secs: i64,
}

impl OpportunityPublisher {
    pub fn new(redis: Arc<RedisStreamClient>, opportunity_ttl_secs: i64) -> Self {
        Self {
            redis,
            opportunity_ttl_secs,
        }
    }

    pub async fn publish(&self, candidates: &[ArbitrageCandidate]) -> usize {
        let mut published = 0;

        for candidate in candidates {
            let now = Utc::now().timestamp();
            let opportunity = Opportunity {
                id: Uuid::new_v4().to_string(),
                opportunity_type: BotType::Arbitrage,
                token_mint: candidate.token_mint.clone(),
                action: SignalAction::Buy,
                estimated_profit_sol: candidate.estimated_profit_sol,
                estimated_impact_bps: candidate.spread_bps,
                confidence: candidate.confidence,
                urgency: (candidate.spread_bps as f64 / 200.0).min(1.0),
                source: OpportunitySource::Arbitrage {
                    buy_dex: candidate.buy_dex.clone(),
                    sell_dex: candidate.sell_dex.clone(),
                    spread_bps: candidate.spread_bps,
                    optimal_trade_size_sol: Some(candidate.optimal_trade_size_sol),
                },
                created_at: now,
                expires_at: now + self.opportunity_ttl_secs,
                status: OpportunityStatus::Detected,
                assigned_bot_id: None,
                user_id: "system".to_string(),
            };

            match self
                .redis
                .publish(StreamNames::CLUSTER_OPPORTUNITIES, &opportunity)
                .await
            {
                Ok(id) => {
                    info!(
                        "Published opportunity {} for {} ({} -> {}) stream_id={}",
                        opportunity.id,
                        candidate.token_symbol,
                        candidate.buy_dex,
                        candidate.sell_dex,
                        id
                    );
                    published += 1;
                }
                Err(e) => {
                    warn!(
                        "Failed to publish opportunity for {}: {:#}",
                        candidate.token_symbol, e
                    );
                }
            }
        }

        if published > 0 {
            info!(
                "Published {}/{} opportunities to Redis",
                published,
                candidates.len()
            );
        }

        published
    }
}
