use serde::Serialize;
use std::collections::HashMap;

pub(super) struct DiagnosticsCollector {
    series: HashMap<String, Vec<f64>>,
}

impl DiagnosticsCollector {
    pub(super) fn new() -> Self {
        Self {
            series: HashMap::new(),
        }
    }

    pub(super) fn record(&mut self, name: &str, value: f64) {
        if value.is_finite() {
            self.series.entry(name.to_string()).or_default().push(value);
        }
    }

    pub(super) fn extract_from_signal_metadata(&mut self, metadata: &serde_json::Value) {
        // Confidence breakdown components
        if let Some(cb) = metadata
            .get("confidence_breakdown")
            .and_then(|v| v.as_object())
        {
            for key in &[
                "innovation_quality",
                "velocity_freshness",
                "filter_agreement",
                "uncertainty_conf",
                "regime_clarity",
                "regime_penalty",
                "reversal_penalty",
                "swap_pressure_mult",
                "volume_conf_mult",
                "filter_confidence",
                "full_confidence",
            ] {
                if let Some(v) = cb.get(*key).and_then(|v| v.as_f64()) {
                    self.record(&format!("conf_{}", key), v);
                }
            }
        }

        // Prediction diagnostics
        if let Some(pds) = metadata
            .get("prediction_diagnostics")
            .and_then(|v| v.as_array())
        {
            for pd in pds {
                let horizon = pd.get("horizon_secs").and_then(|v| v.as_u64()).unwrap_or(0);
                let prefix = format!("pred_{}s", horizon);
                for key in &[
                    "vel_per_sec",
                    "rv",
                    "rv_per_sec",
                    "drift",
                    "reversion_factor",
                    "damping",
                    "filter_predicted_price",
                    "filter_uncertainty",
                    "filter_velocity_at_horizon",
                ] {
                    if let Some(v) = pd.get(*key).and_then(|v| v.as_f64()) {
                        self.record(&format!("{}_{}", prefix, key), v);
                    }
                }
            }
        }

        // Top-level metadata values
        for key in &[
            "trend_velocity",
            "conditioned_velocity",
            "filter_confidence",
            "realized_volatility",
        ] {
            if let Some(v) = metadata.get(key).and_then(|v| v.as_f64()) {
                self.record(key, v);
            }
        }

        // Precision uncertainty
        if let Some(v) = metadata
            .get("precision_uncertainty")
            .and_then(|v| v.as_f64())
        {
            self.record("precision_uncertainty", v);
        }

        // Filter state matrix (full state per filter)
        if let Some(fsm) = metadata
            .get("filter_state_matrix")
            .and_then(|v| v.as_object())
        {
            for (filter_name, filter_data) in fsm {
                if let Some(obj) = filter_data.as_object() {
                    for key in &["innovation", "innovation_variance", "r_effective"] {
                        if let Some(v) = obj.get(*key).and_then(|v| v.as_f64()) {
                            self.record(&format!("filter_{}_{}", filter_name, key), v);
                        }
                    }
                    // Normalized innovation (derived)
                    let inn = obj
                        .get("innovation")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let var = obj
                        .get("innovation_variance")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    if var > 1e-20 {
                        self.record(
                            &format!("filter_{}_normalized_innovation", filter_name),
                            inn.abs() / var.sqrt(),
                        );
                    }
                    // P matrix diagonal elements
                    if let Some(p) = obj.get("p_matrix").and_then(|v| v.as_array()) {
                        if p.len() == 4 {
                            if let Some(p00) = p[0].as_f64() {
                                self.record(&format!("filter_{}_p00", filter_name), p00);
                            }
                            if let Some(p11) = p[3].as_f64() {
                                self.record(&format!("filter_{}_p11", filter_name), p11);
                            }
                        }
                    }
                    // Gain magnitude
                    if let Some(g) = obj.get("gain").and_then(|v| v.as_array()) {
                        if g.len() == 2 {
                            let k0 = g[0].as_f64().unwrap_or(0.0);
                            self.record(&format!("filter_{}_gain_k0", filter_name), k0);
                        }
                    }
                }
            }
        }

        // Precision filter activation
        if let Some(v) = metadata.get("precision_active").and_then(|v| v.as_bool()) {
            self.record("precision_active", if v { 1.0 } else { 0.0 });
        }

        // Empirical accuracy per horizon
        if let Some(ea) = metadata
            .get("empirical_accuracy")
            .and_then(|v| v.as_object())
        {
            for (horizon, val) in ea {
                if let Some(v) = val.as_f64() {
                    self.record(&format!("empirical_accuracy_{}", horizon), v);
                }
            }
        }
    }

    pub(super) fn extract_from_composition(&mut self, diag: &factor_core::CompositionDiagnostics) {
        self.record("comp_buy_weight", diag.buy_weight);
        self.record("comp_sell_weight", diag.sell_weight);
        self.record("comp_hold_weight", diag.hold_weight);
        self.record("comp_accuracy_multiplier", diag.accuracy_multiplier);
        self.record("comp_prediction_alignment", diag.prediction_alignment);
        self.record("comp_confirmation_boost", diag.confirmation_boost);
        if let Some(fc) = diag.filter_certainty {
            self.record("comp_filter_certainty", fc);
        }
        self.record("comp_dampening_factor", diag.dampening_factor);
        self.record("comp_pre_dampen_confidence", diag.pre_dampen_confidence);
        self.record("comp_post_dampen_confidence", diag.post_dampen_confidence);
    }

    pub(super) fn compute_summaries(&self) -> Vec<DistributionSummary> {
        let mut summaries: Vec<DistributionSummary> = self
            .series
            .iter()
            .filter(|(_, vals)| !vals.is_empty())
            .map(|(name, vals)| DistributionSummary::from_values(name.clone(), vals))
            .collect();
        summaries.sort_by(|a, b| a.name.cmp(&b.name));
        summaries
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DistributionSummary {
    pub(crate) name: String,
    pub(crate) count: usize,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) mean: f64,
    pub(crate) std_dev: f64,
    pub(crate) p25: f64,
    pub(crate) p50: f64,
    pub(crate) p75: f64,
    pub(crate) p95: f64,
}

impl DistributionSummary {
    pub(crate) fn from_values(name: String, values: &[f64]) -> Self {
        let n = values.len();
        if n == 0 {
            return Self {
                name,
                count: 0,
                min: 0.0,
                max: 0.0,
                mean: 0.0,
                std_dev: 0.0,
                p25: 0.0,
                p50: 0.0,
                p75: 0.0,
                p95: 0.0,
            };
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let min = sorted[0];
        let max = sorted[n - 1];
        let sum: f64 = sorted.iter().sum();
        let mean = sum / n as f64;
        let variance = sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
        let std_dev = variance.sqrt();

        let percentile = |p: f64| -> f64 {
            let idx = (p * (n - 1) as f64).round() as usize;
            sorted[idx.min(n - 1)]
        };

        Self {
            name,
            count: n,
            min,
            max,
            mean,
            std_dev,
            p25: percentile(0.25),
            p50: percentile(0.50),
            p75: percentile(0.75),
            p95: percentile(0.95),
        }
    }
}
