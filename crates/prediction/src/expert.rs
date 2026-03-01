use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpertConfig {
    #[serde(default = "default_learning_rate")]
    pub learning_rate: f64,
}

fn default_learning_rate() -> f64 {
    0.1
}

impl Default for ExpertConfig {
    fn default() -> Self {
        Self {
            learning_rate: default_learning_rate(),
        }
    }
}

pub struct ExpertAggregator {
    experts: Vec<String>,
    weights: Vec<f64>,
    cumulative_loss: Vec<f64>,
    learning_rate: f64,
}

impl ExpertAggregator {
    pub fn new(expert_names: Vec<String>, learning_rate: f64) -> Self {
        let n = expert_names.len();
        let uniform = if n > 0 { 1.0 / n as f64 } else { 0.0 };
        Self {
            experts: expert_names,
            weights: vec![uniform; n],
            cumulative_loss: vec![0.0; n],
            learning_rate,
        }
    }

    pub fn from_config(expert_names: Vec<String>, config: &ExpertConfig) -> Self {
        Self::new(expert_names, config.learning_rate)
    }

    pub fn combined_prediction(&self, predictions: &[(String, f64)]) -> f64 {
        predictions
            .iter()
            .filter_map(|(name, pred)| self.expert_index(name).map(|idx| self.weights[idx] * pred))
            .sum()
    }

    pub fn update_weights(&mut self, predictions: &[(String, f64)], actual: f64) {
        for (name, pred) in predictions {
            if let Some(idx) = self.expert_index(name) {
                let loss = (pred - actual).powi(2);
                self.cumulative_loss[idx] += loss;
                self.weights[idx] =
                    (self.weights[idx] * (-self.learning_rate * loss).exp()).max(1e-300);
            }
        }
        self.normalize();
    }

    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    pub fn expert_names(&self) -> &[String] {
        &self.experts
    }

    pub fn expert_weight(&self, name: &str) -> Option<f64> {
        self.expert_index(name).map(|idx| self.weights[idx])
    }

    fn expert_index(&self, name: &str) -> Option<usize> {
        self.experts.iter().position(|n| n == name)
    }

    fn normalize(&mut self) {
        let sum: f64 = self.weights.iter().sum();
        if sum > 0.0 {
            for w in &mut self.weights {
                *w /= sum;
            }
        } else {
            // Reset to uniform if all weights collapsed
            let n = self.weights.len();
            if n > 0 {
                self.weights.fill(1.0 / n as f64);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_aggregator() -> ExpertAggregator {
        ExpertAggregator::new(
            vec![
                "imm".to_string(),
                "rbpf".to_string(),
                "stochvol".to_string(),
            ],
            0.1,
        )
    }

    #[test]
    fn test_initial_uniform_weights() {
        let agg = make_aggregator();
        for w in agg.weights() {
            assert!((w - 1.0 / 3.0).abs() < 1e-10);
        }
    }

    #[test]
    fn test_combined_prediction_uniform() {
        let agg = make_aggregator();
        let preds = vec![
            ("imm".to_string(), 100.0),
            ("rbpf".to_string(), 110.0),
            ("stochvol".to_string(), 105.0),
        ];
        let combined = agg.combined_prediction(&preds);
        assert!((combined - 105.0).abs() < 1e-10);
    }

    #[test]
    fn test_weight_update_penalizes_bad_predictor() {
        let mut agg = make_aggregator();
        let preds = vec![
            ("imm".to_string(), 100.0),
            ("rbpf".to_string(), 110.0),
            ("stochvol".to_string(), 105.0),
        ];
        // Actual is 101 — imm was closest
        agg.update_weights(&preds, 101.0);

        let imm_w = agg.expert_weight("imm").unwrap();
        let rbpf_w = agg.expert_weight("rbpf").unwrap();
        assert!(imm_w > rbpf_w, "imm={} should > rbpf={}", imm_w, rbpf_w);
    }

    #[test]
    fn test_weights_sum_to_one_after_update() {
        let mut agg = make_aggregator();
        let preds = vec![("imm".to_string(), 100.0), ("rbpf".to_string(), 110.0)];
        agg.update_weights(&preds, 105.0);
        let sum: f64 = agg.weights().iter().sum();
        assert!((sum - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_unknown_expert_ignored() {
        let agg = make_aggregator();
        let preds = vec![("unknown".to_string(), 100.0)];
        let combined = agg.combined_prediction(&preds);
        assert_eq!(combined, 0.0);
    }

    #[test]
    fn test_repeated_updates_converge() {
        let mut agg = ExpertAggregator::new(vec!["good".to_string(), "bad".to_string()], 0.5);
        for _ in 0..50 {
            let preds = vec![("good".to_string(), 100.0), ("bad".to_string(), 200.0)];
            agg.update_weights(&preds, 100.0);
        }
        let good_w = agg.expert_weight("good").unwrap();
        assert!(good_w > 0.99, "good={}", good_w);
    }
}
