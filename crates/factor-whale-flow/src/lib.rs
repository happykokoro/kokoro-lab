use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use std::collections::HashMap;
use tracing::debug;

/// Factor that generates alpha signals from whale transaction flow.
///
/// Consumes `Custom` FactorInput events with whale alert payloads.
/// Large exchange inflows (selling pressure) → Sell signal.
/// Large exchange outflows (accumulation) → Buy signal.
pub struct WhaleFlowFactor {
    /// Recent whale flows per token: (net_flow_usd, event_count)
    token_flows: HashMap<String, FlowAccumulator>,
    /// Minimum net flow (USD) to generate a signal
    min_flow_usd: f64,
    /// Decay factor per tick (0-1)
    decay: f64,
    tick_count: usize,
    warmup_ticks: usize,
}

struct FlowAccumulator {
    /// Positive = net outflow (accumulation), negative = net inflow (selling)
    net_flow_usd: f64,
    event_count: u32,
    last_update: i64,
}

impl WhaleFlowFactor {
    pub fn new(min_flow_usd: f64, decay: f64, warmup_ticks: usize) -> Self {
        Self {
            token_flows: HashMap::new(),
            min_flow_usd,
            decay,
            tick_count: 0,
            warmup_ticks,
        }
    }

    fn parse_whale_event(input: &FactorInput) -> Option<WhaleEvent> {
        let payload = &input.payload;
        let direction = payload.get("direction")?.as_str()?;
        let value_usd = payload.get("value_usd")?.as_f64()?;
        Some(WhaleEvent {
            direction: direction.to_string(),
            value_usd,
        })
    }
}

struct WhaleEvent {
    direction: String,
    value_usd: f64,
}

impl AlphaFactor for WhaleFlowFactor {
    fn name(&self) -> &str {
        "whale-flow"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        // Only process Custom events with whale data
        if input.input_type != FactorInputType::Custom {
            return None;
        }

        // Verify this is a whale event
        if input.payload.get("event_type").and_then(|v| v.as_str()) != Some("whale_alert") {
            return None;
        }

        let event = Self::parse_whale_event(input)?;
        let token_mint = &input.token_mint;

        // Apply decay to existing flows
        let acc = self
            .token_flows
            .entry(token_mint.clone())
            .or_insert(FlowAccumulator {
                net_flow_usd: 0.0,
                event_count: 0,
                last_update: input.timestamp,
            });

        acc.net_flow_usd *= self.decay;

        // Inflow to exchange = selling pressure (negative)
        // Outflow from exchange = accumulation (positive)
        match event.direction.as_str() {
            "Inflow" => acc.net_flow_usd -= event.value_usd,
            "Outflow" => acc.net_flow_usd += event.value_usd,
            _ => return None,
        }

        acc.event_count += 1;
        acc.last_update = input.timestamp;

        self.tick_count += 1;

        let net = acc.net_flow_usd;
        let count = acc.event_count;

        if net.abs() < self.min_flow_usd {
            return None;
        }

        let (direction, confidence) = if net > 0.0 {
            // Net accumulation → bullish
            let conf = (net / self.min_flow_usd * 0.3).clamp(0.3, 0.85);
            (Direction::Buy, conf)
        } else {
            // Net selling → bearish
            let conf = (net.abs() / self.min_flow_usd * 0.3).clamp(0.3, 0.85);
            (Direction::Sell, conf)
        };

        debug!(
            "WhaleFlow: {:?} net_flow={:.0} events={} conf={:.2}",
            direction, net, count, confidence
        );

        let signal = AlphaSignal::new(self.name(), token_mint, direction, confidence, 300)
            .with_metadata(serde_json::json!({
                "net_flow_usd": net,
                "event_count": count,
                "last_event_direction": event.direction,
                "last_event_value_usd": event.value_usd,
            }));

        Some(signal)
    }

    fn warmup_complete(&self) -> bool {
        self.tick_count >= self.warmup_ticks
    }

    fn reset(&mut self) {
        self.token_flows.clear();
        self.tick_count = 0;
    }
}

impl Default for WhaleFlowFactor {
    fn default() -> Self {
        Self::new(100_000.0, 0.95, 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_whale_input(token: &str, direction: &str, value_usd: f64, ts: i64) -> FactorInput {
        FactorInput {
            input_type: FactorInputType::Custom,
            token_mint: token.to_string(),
            timestamp: ts,
            payload: serde_json::json!({
                "event_type": "whale_alert",
                "direction": direction,
                "value_usd": value_usd,
            }),
            chain: None,
        }
    }

    #[test]
    fn ignores_non_custom_input() {
        let mut factor = WhaleFlowFactor::default();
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
    fn ignores_non_whale_custom_event() {
        let mut factor = WhaleFlowFactor::default();
        let input = FactorInput {
            input_type: FactorInputType::Custom,
            token_mint: "SOL".into(),
            timestamp: 100,
            payload: serde_json::json!({"event_type": "governance", "proposal": "123"}),
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn buy_signal_on_large_outflow() {
        let mut factor = WhaleFlowFactor::new(50_000.0, 0.95, 0);
        // Large outflow from exchange = accumulation → Buy
        let signal = factor.process(&make_whale_input("SOL", "Outflow", 200_000.0, 100));
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Buy);
        assert!(s.confidence >= 0.3);
    }

    #[test]
    fn sell_signal_on_large_inflow() {
        let mut factor = WhaleFlowFactor::new(50_000.0, 0.95, 0);
        // Large inflow to exchange = selling pressure → Sell
        let signal = factor.process(&make_whale_input("SOL", "Inflow", 200_000.0, 100));
        assert!(signal.is_some());
        let s = signal.unwrap();
        assert_eq!(s.direction, Direction::Sell);
    }

    #[test]
    fn no_signal_below_threshold() {
        let mut factor = WhaleFlowFactor::new(100_000.0, 0.95, 0);
        let signal = factor.process(&make_whale_input("SOL", "Outflow", 10_000.0, 100));
        assert!(signal.is_none());
    }

    #[test]
    fn accumulates_multiple_events() {
        let mut factor = WhaleFlowFactor::new(100_000.0, 1.0, 0); // no decay
                                                                  // First event: not enough
        assert!(factor
            .process(&make_whale_input("SOL", "Outflow", 60_000.0, 100))
            .is_none());
        // Second event: cumulative crosses threshold
        let signal = factor.process(&make_whale_input("SOL", "Outflow", 60_000.0, 200));
        assert!(signal.is_some());
        assert_eq!(signal.unwrap().direction, Direction::Buy);
    }

    #[test]
    fn decay_reduces_accumulated_flow() {
        let mut factor = WhaleFlowFactor::new(100_000.0, 0.5, 0); // heavy decay
                                                                  // First event
        assert!(factor
            .process(&make_whale_input("SOL", "Outflow", 80_000.0, 100))
            .is_none());
        // After decay: 80000 * 0.5 = 40000, + 60000 = 100000 → just at threshold
        let signal = factor.process(&make_whale_input("SOL", "Outflow", 60_000.0, 200));
        assert!(signal.is_some());
    }

    #[test]
    fn opposing_flows_cancel() {
        let mut factor = WhaleFlowFactor::new(50_000.0, 1.0, 0); // no decay
                                                                 // Outflow then equal inflow
        factor.process(&make_whale_input("SOL", "Outflow", 100_000.0, 100));
        let signal = factor.process(&make_whale_input("SOL", "Inflow", 100_000.0, 200));
        // Net = 0, below threshold
        assert!(signal.is_none());
    }

    #[test]
    fn reset_clears_state() {
        let mut factor = WhaleFlowFactor::default();
        factor.process(&make_whale_input("SOL", "Outflow", 200_000.0, 100));
        assert!(!factor.token_flows.is_empty());
        factor.reset();
        assert!(factor.token_flows.is_empty());
        assert_eq!(factor.tick_count, 0);
    }

    #[test]
    fn warmup_tracking() {
        let mut factor = WhaleFlowFactor::new(50_000.0, 0.95, 3);
        assert!(!factor.warmup_complete());
        factor.process(&make_whale_input("SOL", "Outflow", 100_000.0, 100));
        factor.process(&make_whale_input("SOL", "Outflow", 100_000.0, 200));
        assert!(!factor.warmup_complete());
        factor.process(&make_whale_input("SOL", "Outflow", 100_000.0, 300));
        assert!(factor.warmup_complete());
    }
}
