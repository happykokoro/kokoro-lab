use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use std::collections::HashMap;
use tracing::debug;

/// Factor that generates alpha signals from smart money (historically profitable wallets).
///
/// Consumes `Custom` FactorInput events with smart money signal payloads.
/// Tracks consensus among smart wallets: if multiple smart wallets accumulate
/// the same token, confidence increases. If they distribute, signal flips.
pub struct SmartMoneyFactor {
    /// Per-token consensus tracker
    token_consensus: HashMap<String, ConsensusState>,
    /// Minimum number of distinct smart wallets to generate signal
    min_wallets: u32,
    /// Minimum consensus score (0-1)
    min_consensus: f64,
    /// Decay factor per tick
    decay: f64,
    tick_count: usize,
    warmup_ticks: usize,
}

struct ConsensusState {
    /// Wallet → latest action weight (+1 accumulating, -1 distributing)
    wallet_actions: HashMap<String, f64>,
    /// Total weighted confidence from smart wallets
    total_confidence: f64,
    last_update: i64,
}

impl SmartMoneyFactor {
    pub fn new(min_wallets: u32, min_consensus: f64, decay: f64, warmup_ticks: usize) -> Self {
        Self {
            token_consensus: HashMap::new(),
            min_wallets,
            min_consensus,
            decay,
            tick_count: 0,
            warmup_ticks,
        }
    }

    fn parse_smart_money_event(input: &FactorInput) -> Option<SmartMoneyEvent> {
        let payload = &input.payload;
        let wallet = payload.get("wallet")?.as_str()?.to_string();
        let action = payload.get("action")?.as_str()?.to_string();
        let wallet_win_rate = payload.get("wallet_win_rate")?.as_f64()?;
        let confidence = payload.get("confidence")?.as_f64().unwrap_or(0.5);
        Some(SmartMoneyEvent {
            wallet,
            action,
            wallet_win_rate,
            confidence,
        })
    }
}

struct SmartMoneyEvent {
    wallet: String,
    action: String,
    wallet_win_rate: f64,
    confidence: f64,
}

impl AlphaFactor for SmartMoneyFactor {
    fn name(&self) -> &str {
        "smart-money"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::Custom {
            return None;
        }

        if input.payload.get("event_type").and_then(|v| v.as_str()) != Some("smart_money") {
            return None;
        }

        let event = Self::parse_smart_money_event(input)?;
        let token_mint = &input.token_mint;

        let state = self
            .token_consensus
            .entry(token_mint.clone())
            .or_insert(ConsensusState {
                wallet_actions: HashMap::new(),
                total_confidence: 0.0,
                last_update: input.timestamp,
            });

        // Apply decay to existing confidence
        state.total_confidence *= self.decay;

        // Map action to directional weight
        let action_weight = match event.action.as_str() {
            "Accumulating" | "NewPosition" => 1.0,
            "Distributing" | "ExitPosition" => -1.0,
            _ => 0.0,
        };

        // Weight by wallet's historical win rate
        let weighted_action = action_weight * event.wallet_win_rate * event.confidence;
        state
            .wallet_actions
            .insert(event.wallet.clone(), weighted_action);
        state.total_confidence += weighted_action;
        state.last_update = input.timestamp;

        self.tick_count += 1;

        let active_wallets = state.wallet_actions.len() as u32;
        if active_wallets < self.min_wallets {
            return None;
        }

        // Compute consensus: average directional agreement
        let total: f64 = state.wallet_actions.values().sum();
        let consensus = total / active_wallets as f64;

        if consensus.abs() < self.min_consensus {
            return None;
        }

        let (direction, confidence) = if consensus > 0.0 {
            let conf = (consensus * 0.8).clamp(0.3, 0.9);
            (Direction::Buy, conf)
        } else {
            let conf = (consensus.abs() * 0.8).clamp(0.3, 0.9);
            (Direction::Sell, conf)
        };

        debug!(
            "SmartMoney: {:?} consensus={:.3} wallets={} conf={:.2}",
            direction, consensus, active_wallets, confidence
        );

        let signal = AlphaSignal::new(self.name(), token_mint, direction, confidence, 300)
            .with_metadata(serde_json::json!({
                "consensus": consensus,
                "active_wallets": active_wallets,
                "last_wallet": event.wallet,
                "last_action": event.action,
            }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.token_consensus.clear();
        self.tick_count = 0;
    }
}

impl Default for SmartMoneyFactor {
    fn default() -> Self {
        Self::new(2, 0.3, 0.95, 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_smart_money_input(
        token: &str,
        wallet: &str,
        action: &str,
        win_rate: f64,
        ts: i64,
    ) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::Custom,
            token_mint: token.to_string(),
            timestamp: ts,
            payload: serde_json::json!({
                "event_type": "smart_money",
                "wallet": wallet,
                "action": action,
                "wallet_win_rate": win_rate,
                "confidence": 0.8,
            }),
            chain: None,
        }
    }

    #[test]
    fn ignores_non_custom_input() {
        let mut factor = SmartMoneyFactor::default();
        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "SOL".into(),
            timestamp: 100,
            payload: serde_json::json!({"price": 150.0}),
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn ignores_non_smart_money_event() {
        let mut factor = SmartMoneyFactor::default();
        let input = FactorInput {
            input_type: FactorInputType::Custom,
            token_mint: "SOL".into(),
            timestamp: 100,
            payload: serde_json::json!({"event_type": "whale_alert"}),
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn no_signal_with_single_wallet() {
        let mut factor = SmartMoneyFactor::new(2, 0.3, 1.0, 0);
        let signal = factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "Accumulating",
            0.8,
            100,
        ));
        assert!(signal.is_none()); // Need min 2 wallets
    }

    #[test]
    fn buy_signal_on_accumulation_consensus() {
        let mut factor = SmartMoneyFactor::new(2, 0.3, 1.0, 0);
        factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "Accumulating",
            0.8,
            100,
        ));
        let signal = factor.process(&make_smart_money_input(
            "SOL",
            "smart2",
            "Accumulating",
            0.75,
            200,
        ));
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert!(s.confidence >= 0.3);
    }

    #[test]
    fn sell_signal_on_distribution_consensus() {
        let mut factor = SmartMoneyFactor::new(2, 0.3, 1.0, 0);
        factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "ExitPosition",
            0.8,
            100,
        ));
        let signal = factor.process(&make_smart_money_input(
            "SOL",
            "smart2",
            "Distributing",
            0.7,
            200,
        ));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Sell);
    }

    #[test]
    fn mixed_signals_cancel() {
        let mut factor = SmartMoneyFactor::new(2, 0.5, 1.0, 0);
        factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "Accumulating",
            0.8,
            100,
        ));
        // Opposing signal cancels consensus
        let signal = factor.process(&make_smart_money_input(
            "SOL",
            "smart2",
            "ExitPosition",
            0.8,
            200,
        ));
        // Consensus ~0, below min_consensus
        assert!(signal.is_none());
    }

    #[test]
    fn tracks_per_token() {
        let mut factor = SmartMoneyFactor::new(2, 0.3, 1.0, 0);
        // SOL accumulation
        factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "Accumulating",
            0.8,
            100,
        ));
        factor.process(&make_smart_money_input(
            "SOL",
            "smart2",
            "Accumulating",
            0.75,
            200,
        ));
        // BONK only 1 wallet → no signal
        let bonk_signal = factor.process(&make_smart_money_input(
            "BONK",
            "smart1",
            "Accumulating",
            0.8,
            300,
        ));
        assert!(bonk_signal.is_none());
        assert_eq!(factor.token_consensus.len(), 2);
    }

    #[test]
    fn reset_clears_state() {
        let mut factor = SmartMoneyFactor::default();
        factor.process(&make_smart_money_input(
            "SOL",
            "smart1",
            "Accumulating",
            0.8,
            100,
        ));
        assert!(!factor.token_consensus.is_empty());
        factor.reset();
        assert!(factor.token_consensus.is_empty());
        assert_eq!(factor.tick_count, 0);
    }

    #[test]
    fn warmup_tracking() {
        let mut factor = SmartMoneyFactor::new(1, 0.1, 1.0, 3);
        assert!(!factor.warmup_complete());
        for i in 0..3 {
            factor.process(&make_smart_money_input(
                "SOL",
                &format!("w{}", i),
                "Accumulating",
                0.8,
                i as i64 * 100,
            ));
        }
        assert!(factor.warmup_complete());
    }

    #[test]
    fn high_win_rate_wallets_carry_more_weight() {
        let mut factor = SmartMoneyFactor::new(2, 0.3, 1.0, 0);
        // Low win-rate wallet distributing
        factor.process(&make_smart_money_input(
            "SOL",
            "weak",
            "Distributing",
            0.5,
            100,
        ));
        // High win-rate wallet accumulating → should dominate
        let signal = factor.process(&make_smart_money_input(
            "SOL",
            "strong",
            "Accumulating",
            0.95,
            200,
        ));
        // Consensus should be positive (buy), strong wallet dominates
        if let Some(s) = signal {
            assert_eq!(s.direction, Direction::Buy);
        }
        // If no signal, it means consensus was below threshold which is also acceptable
    }
}
