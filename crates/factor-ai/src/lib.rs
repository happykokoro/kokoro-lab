pub mod dqn_agent;
pub mod ensemble;

use dqn_agent::MarketState;
use ensemble::{
    AgentEnsemble, MeanReversionAgent, RiskManagementAgent, TrendFollowingAgent, VotingStrategy,
};
use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use tracing::debug;

/// AI ensemble factor that combines multiple trading agents (trend following,
/// mean reversion, risk management, DQN) to produce consensus signals.
pub struct AIEnsembleFactor {
    ensemble: AgentEnsemble,
    runtime: tokio::runtime::Handle,
    tick_count: usize,
    warmup_ticks: usize,
}

impl AIEnsembleFactor {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        let mut ensemble = AgentEnsemble::new(VotingStrategy::SpecialtyBased);
        ensemble.add_agent(Box::new(TrendFollowingAgent::new()));
        ensemble.add_agent(Box::new(MeanReversionAgent::new()));
        ensemble.add_agent(Box::new(RiskManagementAgent::new(0.15)));

        Self {
            ensemble,
            runtime,
            tick_count: 0,
            warmup_ticks: 10,
        }
    }

    pub fn with_ensemble(ensemble: AgentEnsemble, runtime: tokio::runtime::Handle) -> Self {
        Self {
            ensemble,
            runtime,
            tick_count: 0,
            warmup_ticks: 10,
        }
    }

    fn parse_market_state(input: &FactorInput) -> Option<MarketState> {
        let p = &input.payload;
        Some(MarketState {
            price: p.get("price")?.as_f64()?,
            volume: p.get("volume").and_then(|v| v.as_f64()).unwrap_or(0.0),
            volatility: p.get("volatility").and_then(|v| v.as_f64()).unwrap_or(0.03),
            kalman_velocity: p
                .get("kalman_velocity")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            trend_strength: p
                .get("trend_strength")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.5),
            position: p.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0),
            cash: p.get("cash").and_then(|v| v.as_f64()).unwrap_or(1000.0),
            portfolio_value: p
                .get("portfolio_value")
                .and_then(|v| v.as_f64())
                .unwrap_or(1000.0),
            time_in_position: p
                .get("time_in_position")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            drawdown: p.get("drawdown").and_then(|v| v.as_f64()).unwrap_or(0.0),
        })
    }
}

impl AlphaFactor for AIEnsembleFactor {
    fn name(&self) -> &str {
        "ai-ensemble"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::PriceUpdate {
            return None;
        }

        let market_state = Self::parse_market_state(input)?;
        self.tick_count += 1;

        let decision = self.runtime.block_on(self.ensemble.decide(&market_state));

        let direction = match decision.action {
            dqn_agent::Action::Buy => Direction::Buy,
            dqn_agent::Action::Sell => Direction::Sell,
            dqn_agent::Action::Hold => Direction::Hold,
        };

        if direction == Direction::Hold && decision.confidence < 0.6 {
            return None;
        }

        debug!(
            "AI ensemble: {:?} conf={:.2} consensus={:.2}",
            direction, decision.confidence, decision.consensus_strength,
        );

        let votes_json: Vec<serde_json::Value> = decision
            .agent_votes
            .iter()
            .map(|v| {
                serde_json::json!({
                    "agent": v.agent_name,
                    "action": format!("{:?}", v.action),
                    "confidence": v.confidence,
                })
            })
            .collect();

        let signal = AlphaSignal::new(
            self.name(),
            &input.token_mint,
            direction,
            decision.confidence,
            120,
        )
        .with_metadata(serde_json::json!({
            "consensus_strength": decision.consensus_strength,
            "agent_votes": votes_json,
        }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.tick_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ignores_non_price_input() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut factor = AIEnsembleFactor::new(rt.handle().clone());
        let input = FactorInput {
            input_type: FactorInputType::Swap,
            token_mint: "test".to_string(),
            timestamp: 0,
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_processes_price_input() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut factor = AIEnsembleFactor::new(rt.handle().clone());

        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "TestToken".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            payload: serde_json::json!({
                "price": 100.0,
                "volume": 5000.0,
                "volatility": 0.03,
                "kalman_velocity": 0.1,
                "trend_strength": 0.8,
            }),
            chain: None,
        };

        // The ensemble will produce a decision
        let _result = factor.process(&input);
        assert!(factor.tick_count > 0);
    }
}
