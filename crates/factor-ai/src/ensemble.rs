use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

use super::dqn_agent::{Action, DQNAgent, MarketState};

#[async_trait]
pub trait TradingAgent: Send + Sync {
    async fn analyze(&self, state: &MarketState) -> AgentDecision;
    fn get_name(&self) -> &str;
    fn get_specialty(&self) -> AgentSpecialty;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDecision {
    pub action: Action,
    pub confidence: f64,
    pub reasoning: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AgentSpecialty {
    TrendFollowing,
    MeanReversion,
    Momentum,
    PatternRecognition,
    SentimentAnalysis,
    RiskManagement,
    MachineLearning,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum MarketRegime {
    Trending,
    Ranging,
    Volatile,
    Unknown,
}

fn detect_regime(state: &MarketState) -> MarketRegime {
    if state.trend_strength > 0.5 {
        MarketRegime::Trending
    } else if state.volatility > 0.05 {
        MarketRegime::Volatile
    } else {
        MarketRegime::Ranging
    }
}

pub enum VotingStrategy {
    MajorityVote,
    WeightedConfidence,
    SpecialtyBased,
}

pub struct AgentEnsemble {
    agents: Vec<Box<dyn TradingAgent>>,
    voting_strategy: VotingStrategy,
}

impl AgentEnsemble {
    pub fn new(voting_strategy: VotingStrategy) -> Self {
        Self {
            agents: Vec::new(),
            voting_strategy,
        }
    }

    pub fn add_agent(&mut self, agent: Box<dyn TradingAgent>) {
        self.agents.push(agent);
    }

    pub fn agent_count(&self) -> usize {
        self.agents.len()
    }

    pub async fn decide(&self, state: &MarketState) -> EnsembleDecision {
        let mut decisions = Vec::new();

        for agent in &self.agents {
            let decision = agent.analyze(state).await;
            decisions.push(decision);
        }

        match self.voting_strategy {
            VotingStrategy::WeightedConfidence => self.weighted_vote(&decisions),
            VotingStrategy::SpecialtyBased => self.specialty_vote(&decisions, state),
            VotingStrategy::MajorityVote => self.majority_vote(&decisions),
        }
    }

    fn weighted_vote(&self, decisions: &[AgentDecision]) -> EnsembleDecision {
        let (buy_score, sell_score, hold_score) = tally_scores(decisions);
        let total = buy_score + sell_score + hold_score;
        let (final_action, max_score) = pick_action(buy_score, sell_score, hold_score);

        EnsembleDecision {
            action: final_action,
            confidence: safe_div(max_score, total),
            agent_votes: self.build_votes(decisions),
            consensus_strength: safe_div(max_score, total),
        }
    }

    fn majority_vote(&self, decisions: &[AgentDecision]) -> EnsembleDecision {
        let mut buy_count = 0usize;
        let mut sell_count = 0usize;
        let mut hold_count = 0usize;

        for d in decisions {
            match d.action {
                Action::Buy => buy_count += 1,
                Action::Sell => sell_count += 1,
                Action::Hold => hold_count += 1,
            }
        }

        let max_count = buy_count.max(sell_count).max(hold_count);
        let total = decisions.len();

        let final_action = if max_count == buy_count {
            Action::Buy
        } else if max_count == sell_count {
            Action::Sell
        } else {
            Action::Hold
        };

        EnsembleDecision {
            action: final_action,
            confidence: max_count as f64 / total as f64,
            agent_votes: self.build_votes(decisions),
            consensus_strength: max_count as f64 / total as f64,
        }
    }

    fn specialty_vote(&self, decisions: &[AgentDecision], state: &MarketState) -> EnsembleDecision {
        let regime = detect_regime(state);

        let mut buy_score = 0.0;
        let mut sell_score = 0.0;
        let mut hold_score = 0.0;

        for (decision, agent) in decisions.iter().zip(self.agents.iter()) {
            let weight = match (regime, agent.get_specialty()) {
                (MarketRegime::Trending, AgentSpecialty::TrendFollowing) => 2.0,
                (MarketRegime::Ranging, AgentSpecialty::MeanReversion) => 2.0,
                (MarketRegime::Volatile, AgentSpecialty::RiskManagement) => 1.5,
                (_, AgentSpecialty::MachineLearning) => 1.5,
                _ => 1.0,
            };

            match decision.action {
                Action::Buy => buy_score += decision.confidence * weight,
                Action::Sell => sell_score += decision.confidence * weight,
                Action::Hold => hold_score += decision.confidence * weight,
            }
        }

        let total = buy_score + sell_score + hold_score;
        let (final_action, max_score) = pick_action(buy_score, sell_score, hold_score);

        EnsembleDecision {
            action: final_action,
            confidence: safe_div(max_score, total),
            agent_votes: self.build_votes(decisions),
            consensus_strength: safe_div(max_score, total),
        }
    }

    fn build_votes(&self, decisions: &[AgentDecision]) -> Vec<AgentVote> {
        decisions
            .iter()
            .enumerate()
            .map(|(i, d)| AgentVote {
                agent_name: self.agents[i].get_name().to_string(),
                action: d.action,
                confidence: d.confidence,
                reasoning: d.reasoning.clone(),
            })
            .collect()
    }
}

fn tally_scores(decisions: &[AgentDecision]) -> (f64, f64, f64) {
    let mut buy = 0.0;
    let mut sell = 0.0;
    let mut hold = 0.0;
    for d in decisions {
        match d.action {
            Action::Buy => buy += d.confidence,
            Action::Sell => sell += d.confidence,
            Action::Hold => hold += d.confidence,
        }
    }
    (buy, sell, hold)
}

fn pick_action(buy: f64, sell: f64, hold: f64) -> (Action, f64) {
    let max = buy.max(sell).max(hold);
    if (max - buy).abs() < f64::EPSILON {
        (Action::Buy, max)
    } else if (max - sell).abs() < f64::EPSILON {
        (Action::Sell, max)
    } else {
        (Action::Hold, max)
    }
}

fn safe_div(num: f64, den: f64) -> f64 {
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnsembleDecision {
    pub action: Action,
    pub confidence: f64,
    pub agent_votes: Vec<AgentVote>,
    pub consensus_strength: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentVote {
    pub agent_name: String,
    pub action: Action,
    pub confidence: f64,
    pub reasoning: String,
}

// Concrete agents
pub struct TrendFollowingAgent {
    name: String,
}

impl Default for TrendFollowingAgent {
    fn default() -> Self {
        Self::new()
    }
}

impl TrendFollowingAgent {
    pub fn new() -> Self {
        Self {
            name: "TrendFollower".to_string(),
        }
    }
}

#[async_trait]
impl TradingAgent for TrendFollowingAgent {
    async fn analyze(&self, state: &MarketState) -> AgentDecision {
        let signal = state.kalman_velocity * state.trend_strength;
        let (action, confidence) = if signal > 0.02 {
            (Action::Buy, signal.min(1.0))
        } else if signal < -0.02 {
            (Action::Sell, (-signal).min(1.0))
        } else {
            (Action::Hold, 0.5)
        };

        AgentDecision {
            action,
            confidence,
            reasoning: format!("Trend signal: {:.4}", signal),
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn get_specialty(&self) -> AgentSpecialty {
        AgentSpecialty::TrendFollowing
    }
}

pub struct MeanReversionAgent {
    name: String,
}

impl Default for MeanReversionAgent {
    fn default() -> Self {
        Self::new()
    }
}

impl MeanReversionAgent {
    pub fn new() -> Self {
        Self {
            name: "MeanReverter".to_string(),
        }
    }
}

#[async_trait]
impl TradingAgent for MeanReversionAgent {
    async fn analyze(&self, state: &MarketState) -> AgentDecision {
        let deviation = state.price - state.portfolio_value;
        let z_score = deviation / state.volatility.max(0.001);

        let (action, confidence) = if z_score < -2.0 {
            (Action::Buy, (-z_score / 3.0).min(1.0))
        } else if z_score > 2.0 {
            (Action::Sell, (z_score / 3.0).min(1.0))
        } else {
            (Action::Hold, 0.5)
        };

        AgentDecision {
            action,
            confidence,
            reasoning: format!("Z-score: {:.2}", z_score),
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn get_specialty(&self) -> AgentSpecialty {
        AgentSpecialty::MeanReversion
    }
}

pub struct RiskManagementAgent {
    name: String,
    max_drawdown: f64,
}

impl RiskManagementAgent {
    pub fn new(max_drawdown: f64) -> Self {
        Self {
            name: "RiskManager".to_string(),
            max_drawdown,
        }
    }
}

#[async_trait]
impl TradingAgent for RiskManagementAgent {
    async fn analyze(&self, state: &MarketState) -> AgentDecision {
        if state.drawdown.abs() > self.max_drawdown {
            AgentDecision {
                action: Action::Sell,
                confidence: 0.9,
                reasoning: format!("Max drawdown exceeded: {:.2}%", state.drawdown * 100.0),
            }
        } else if state.volatility > 0.1 {
            AgentDecision {
                action: Action::Hold,
                confidence: 0.7,
                reasoning: format!("High volatility: {:.2}%", state.volatility * 100.0),
            }
        } else {
            AgentDecision {
                action: Action::Hold,
                confidence: 0.5,
                reasoning: "No risk concerns".to_string(),
            }
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn get_specialty(&self) -> AgentSpecialty {
        AgentSpecialty::RiskManagement
    }
}

pub struct DQNTradingAgent {
    name: String,
    agent: Arc<RwLock<DQNAgent>>,
}

impl DQNTradingAgent {
    pub fn new() -> Self {
        Self {
            name: "DQN-RL".to_string(),
            agent: Arc::new(RwLock::new(DQNAgent::new(MarketState::state_dim(), 3))),
        }
    }

    pub fn inner(&self) -> Arc<RwLock<DQNAgent>> {
        self.agent.clone()
    }
}

impl Default for DQNTradingAgent {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TradingAgent for DQNTradingAgent {
    async fn analyze(&self, state: &MarketState) -> AgentDecision {
        let agent = self.agent.read().await;
        let action = agent.select_action(state);
        let q_values = agent.get_q_values(state);

        // Derive confidence from Q-values via softmax
        let max_q = q_values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let exp_q: Vec<f64> = q_values.iter().map(|&q| (q - max_q).exp()).collect();
        let sum_exp: f64 = exp_q.iter().sum();
        let confidence = if sum_exp > f64::EPSILON {
            exp_q[action.to_index()] / sum_exp
        } else {
            1.0 / q_values.len() as f64
        };

        // Blend softmax confidence with uniform exploration probability
        let n_actions = q_values.len() as f64;
        let confidence = confidence * (1.0 - agent.epsilon()) + (1.0 / n_actions) * agent.epsilon();

        let q_str: Vec<String> = q_values.iter().map(|q| format!("{:.3}", q)).collect();
        AgentDecision {
            action,
            confidence,
            reasoning: format!(
                "DQN policy (epsilon={:.3}, Q=[{}])",
                agent.epsilon(),
                q_str.join(","),
            ),
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn get_specialty(&self) -> AgentSpecialty {
        AgentSpecialty::MachineLearning
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_state(
        trend_strength: f64,
        velocity: f64,
        volatility: f64,
        drawdown: f64,
    ) -> MarketState {
        MarketState {
            price: 50.0,
            volume: 5000.0,
            volatility,
            kalman_velocity: velocity,
            trend_strength,
            position: 1.0,
            cash: 1000.0,
            portfolio_value: 1050.0,
            time_in_position: 10,
            drawdown,
        }
    }

    #[tokio::test]
    async fn test_trend_following_buy() {
        let agent = TrendFollowingAgent::new();
        let state = make_state(0.8, 0.1, 0.03, -0.01);
        let decision = agent.analyze(&state).await;
        assert_eq!(decision.action, Action::Buy);
    }

    #[tokio::test]
    async fn test_ensemble_majority_vote() {
        let mut ensemble = AgentEnsemble::new(VotingStrategy::MajorityVote);
        ensemble.add_agent(Box::new(TrendFollowingAgent::new()));
        ensemble.add_agent(Box::new(MeanReversionAgent::new()));
        ensemble.add_agent(Box::new(RiskManagementAgent::new(0.15)));

        let state = make_state(0.5, 0.01, 0.03, -0.01);
        let decision = ensemble.decide(&state).await;
        assert_eq!(decision.agent_votes.len(), 3);
    }

    #[test]
    fn test_pick_action() {
        assert_eq!(pick_action(3.0, 1.0, 1.0), (Action::Buy, 3.0));
        assert_eq!(pick_action(1.0, 3.0, 1.0), (Action::Sell, 3.0));
        assert_eq!(pick_action(1.0, 1.0, 3.0), (Action::Hold, 3.0));
    }

    #[test]
    fn test_detect_regime() {
        let state = make_state(0.6, 0.1, 0.03, -0.01);
        assert_eq!(detect_regime(&state), MarketRegime::Trending);
    }
}
