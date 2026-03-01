use factor_core::{AlphaFactor, AlphaSignal, Direction, FactorInput, FactorInputType};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

// ──────────────────────────────────────────────────────────────────
//  Hawkes Process — Self-Exciting Point Process
//
//  Models swap arrival as a self-exciting process:
//  λ(t) = μ + Σ α * exp(-β * (t - tᵢ))
//
//  Physical meaning:
//    μ (baseline)   = background swap rate
//    α (excitation) = how much each swap boosts future rate
//    β (decay)      = how fast excitation decays
//
//  When intensity is elevated, a cascade is underway.
// ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HawkesConfig {
    #[serde(default = "default_baseline")]
    pub baseline_intensity: f64,
    #[serde(default = "default_excitation")]
    pub excitation_alpha: f64,
    #[serde(default = "default_decay")]
    pub decay_beta: f64,
    #[serde(default = "default_cascade_threshold")]
    pub cascade_threshold: f64,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: u64,
}

fn default_baseline() -> f64 {
    0.1
}
fn default_excitation() -> f64 {
    0.5
}
fn default_decay() -> f64 {
    0.1
}
fn default_cascade_threshold() -> f64 {
    3.0
}
fn default_ttl() -> u64 {
    120
}

impl Default for HawkesConfig {
    fn default() -> Self {
        Self {
            baseline_intensity: default_baseline(),
            excitation_alpha: default_excitation(),
            decay_beta: default_decay(),
            cascade_threshold: default_cascade_threshold(),
            ttl_seconds: default_ttl(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HawkesProcess {
    baseline_intensity: f64,
    excitation_alpha: f64,
    decay_beta: f64,
    recent_events: VecDeque<f64>,
}

impl HawkesProcess {
    pub fn new(config: &HawkesConfig) -> Self {
        Self {
            baseline_intensity: config.baseline_intensity,
            excitation_alpha: config.excitation_alpha,
            decay_beta: config.decay_beta,
            recent_events: VecDeque::new(),
        }
    }

    pub fn current_intensity(&self, now: f64) -> f64 {
        let excitation: f64 = self
            .recent_events
            .iter()
            .map(|&t| self.excitation_alpha * (-self.decay_beta * (now - t)).exp())
            .sum();
        // Cap at 100x baseline to prevent explosion from rapid event bursts
        (self.baseline_intensity + excitation).min(self.baseline_intensity * 100.0)
    }

    pub fn predict_intensity(&self, now: f64, horizon: f64) -> f64 {
        let current = self.current_intensity(now);
        let decay = (-self.decay_beta * horizon).exp();
        self.baseline_intensity + (current - self.baseline_intensity) * decay
    }

    pub fn record_event(&mut self, timestamp: f64) {
        self.recent_events.push_back(timestamp);
        // Prune old events (> 5× decay time)
        if self.decay_beta > 0.0 {
            let cutoff = timestamp - 5.0 / self.decay_beta;
            while self.recent_events.front().is_some_and(|&t| t < cutoff) {
                self.recent_events.pop_front();
            }
        }
    }

    pub fn event_count(&self) -> usize {
        self.recent_events.len()
    }

    pub fn intensity_ratio(&self, now: f64) -> f64 {
        if self.baseline_intensity > 0.0 {
            self.current_intensity(now) / self.baseline_intensity
        } else {
            1.0
        }
    }
}

// ──────────────────────────────────────────────────────────────────
//  HawkesFactor — AlphaFactor implementation
//
//  Produces a signal when swap cascade intensity exceeds threshold.
//  High intensity → Buy signal (momentum following the cascade).
// ──────────────────────────────────────────────────────────────────

pub struct HawkesFactor {
    processes: HashMap<String, HawkesProcess>,
    config: HawkesConfig,
    warmup_events: usize,
}

impl HawkesFactor {
    pub fn new(config: HawkesConfig) -> Self {
        Self {
            processes: HashMap::new(),
            config,
            warmup_events: 0,
        }
    }
}

impl AlphaFactor for HawkesFactor {
    fn name(&self) -> &str {
        "hawkes"
    }

    fn process(&mut self, input: &FactorInput) -> Option<AlphaSignal> {
        if input.input_type != FactorInputType::Swap {
            return None;
        }

        let token = &input.token_mint;
        let ts = input.timestamp as f64;

        let process = self
            .processes
            .entry(token.clone())
            .or_insert_with(|| HawkesProcess::new(&self.config));

        process.record_event(ts);
        self.warmup_events += 1;

        if self.warmup_events < 5 {
            return None;
        }

        let intensity = process.current_intensity(ts);
        let ratio = process.intensity_ratio(ts);

        if ratio < self.config.cascade_threshold {
            return None;
        }

        // Intensity exceeds threshold — cascade detected
        let confidence = ((ratio - self.config.cascade_threshold) / self.config.cascade_threshold)
            .clamp(0.0, 1.0);

        let predicted_intensity = process.predict_intensity(ts, 60.0);
        let direction = if predicted_intensity > intensity {
            Direction::Buy // cascade is accelerating
        } else {
            Direction::Hold // cascade is decaying
        };

        if direction == Direction::Hold {
            return None;
        }

        Some(
            AlphaSignal::new(
                "hawkes",
                token,
                direction,
                confidence * 0.8, // cap at 0.8 — cascade signals are supplementary
                self.config.ttl_seconds,
            )
            .with_metadata(serde_json::json!({
                "intensity": intensity,
                "intensity_ratio": ratio,
                "predicted_60s": predicted_intensity,
                "event_count": process.event_count(),
            })),
        )
    }

    fn warmup_complete(&self) -> bool {
        self.warmup_events >= 5
    }

    fn reset(&mut self) {
        self.processes.clear();
        self.warmup_events = 0;
    }
}

/// Create a HawkesFactor from JSON parameters.
/// Used by FactorRegistry for dynamic factor creation.
pub fn create_from_params(params: &serde_json::Value) -> Option<Box<dyn factor_core::AlphaFactor>> {
    let cfg: HawkesConfig = serde_json::from_value(params.clone()).unwrap_or_default();
    Some(Box::new(HawkesFactor::new(cfg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_process() -> HawkesProcess {
        HawkesProcess::new(&HawkesConfig::default())
    }

    #[test]
    fn test_baseline_intensity() {
        let p = default_process();
        assert!((p.current_intensity(0.0) - 0.1).abs() < 1e-10);
    }

    #[test]
    fn test_intensity_increases_with_events() {
        let mut p = default_process();
        let baseline = p.current_intensity(100.0);
        p.record_event(100.0);
        let after = p.current_intensity(100.0);
        assert!(after > baseline);
    }

    #[test]
    fn test_intensity_decays() {
        let mut p = default_process();
        p.record_event(0.0);
        let near = p.current_intensity(1.0);
        let far = p.current_intensity(100.0);
        assert!(near > far);
    }

    #[test]
    fn test_predict_intensity_decays_toward_baseline() {
        let mut p = default_process();
        p.record_event(0.0);
        let pred = p.predict_intensity(0.0, 1000.0);
        assert!((pred - 0.1).abs() < 0.01); // should approach baseline
    }

    #[test]
    fn test_event_pruning() {
        let mut p = default_process();
        // decay_beta = 0.1, cutoff = 5/0.1 = 50 seconds
        for i in 0..100 {
            p.record_event(i as f64);
        }
        // Events older than 99 - 50 = 49 should be pruned
        assert!(p.event_count() <= 52);
    }

    #[test]
    fn test_intensity_ratio() {
        let mut p = default_process();
        // No events: ratio = 1.0
        assert!((p.intensity_ratio(0.0) - 1.0).abs() < 1e-10);
        // With events: ratio > 1.0
        p.record_event(0.0);
        assert!(p.intensity_ratio(0.0) > 1.0);
    }

    #[test]
    fn test_cascade_detection() {
        let cfg = HawkesConfig {
            cascade_threshold: 2.0,
            ..Default::default()
        };
        let mut p = HawkesProcess::new(&cfg);
        // Rapid burst of events at same time
        for _ in 0..20 {
            p.record_event(100.0);
        }
        assert!(p.intensity_ratio(100.0) > 2.0);
    }

    #[test]
    fn test_factor_warmup() {
        let mut factor = HawkesFactor::new(HawkesConfig::default());
        assert!(!factor.warmup_complete());

        for i in 0..5 {
            let input = FactorInput {
                input_type: FactorInputType::Swap,
                token_mint: "SOL".to_string(),
                timestamp: 1000 + i,
                payload: serde_json::Value::Null,
                chain: None,
            };
            factor.process(&input);
        }
        assert!(factor.warmup_complete());
    }

    #[test]
    fn test_factor_ignores_non_swap() {
        let mut factor = HawkesFactor::new(HawkesConfig::default());
        let input = FactorInput {
            input_type: FactorInputType::PriceUpdate,
            token_mint: "SOL".to_string(),
            timestamp: 1000,
            payload: serde_json::Value::Null,
            chain: None,
        };
        assert!(factor.process(&input).is_none());
    }

    #[test]
    fn test_factor_reset() {
        let mut factor = HawkesFactor::new(HawkesConfig::default());
        for i in 0..10 {
            let input = FactorInput {
                input_type: FactorInputType::Swap,
                token_mint: "SOL".to_string(),
                timestamp: 1000 + i,
                payload: serde_json::Value::Null,
                chain: None,
            };
            factor.process(&input);
        }
        assert!(factor.warmup_complete());
        factor.reset();
        assert!(!factor.warmup_complete());
    }
}
