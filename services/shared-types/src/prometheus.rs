/// Lightweight Prometheus text-format buffer.
///
/// Follows the existing `to_prometheus()` pattern used in `crates/arbitrage/`.
/// No external dependency — just builds `# HELP`, `# TYPE`, and metric lines.
pub struct PrometheusBuffer(String);

impl PrometheusBuffer {
    pub fn new() -> Self {
        Self(String::with_capacity(2048))
    }

    /// Append a counter metric (integer value).
    pub fn counter(&mut self, name: &str, help: &str, value: u64) {
        use std::fmt::Write;
        let _ = write!(
            self.0,
            "# HELP {name} {help}\n# TYPE {name} counter\n{name} {value}\n",
        );
    }

    /// Append a counter metric with labels.
    pub fn counter_labeled(&mut self, name: &str, help: &str, labels: &str, value: u64) {
        use std::fmt::Write;
        let _ = write!(
            self.0,
            "# HELP {name} {help}\n# TYPE {name} counter\n{name}{{{labels}}} {value}\n",
        );
    }

    /// Append a gauge metric (f64 value).
    pub fn gauge_f64(&mut self, name: &str, help: &str, value: f64) {
        use std::fmt::Write;
        let _ = write!(
            self.0,
            "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value:.6}\n",
        );
    }

    /// Append a gauge metric with labels (f64 value).
    pub fn gauge_f64_labeled(&mut self, name: &str, help: &str, labels: &str, value: f64) {
        use std::fmt::Write;
        let _ = write!(
            self.0,
            "# HELP {name} {help}\n# TYPE {name} gauge\n{name}{{{labels}}} {value:.6}\n",
        );
    }

    /// Append a gauge metric (integer value).
    pub fn gauge_u64(&mut self, name: &str, help: &str, value: u64) {
        use std::fmt::Write;
        let _ = write!(
            self.0,
            "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}\n",
        );
    }

    /// Append raw pre-formatted Prometheus text (e.g. from another `to_prometheus()` call).
    pub fn raw(&mut self, text: &str) {
        self.0.push_str(text);
    }

    /// Consume the buffer and return the final Prometheus exposition string.
    pub fn finish(self) -> String {
        self.0
    }
}

impl Default for PrometheusBuffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_format() {
        let mut buf = PrometheusBuffer::new();
        buf.counter("app_events_total", "Total events", 42);
        let out = buf.finish();
        assert!(out.contains("# HELP app_events_total Total events"));
        assert!(out.contains("# TYPE app_events_total counter"));
        assert!(out.contains("app_events_total 42"));
    }

    #[test]
    fn gauge_f64_format() {
        let mut buf = PrometheusBuffer::new();
        buf.gauge_f64("app_pnl_sol", "PnL in SOL", 1.5);
        let out = buf.finish();
        assert!(out.contains("# TYPE app_pnl_sol gauge"));
        assert!(out.contains("app_pnl_sol 1.5"));
    }

    #[test]
    fn labeled_metrics() {
        let mut buf = PrometheusBuffer::new();
        buf.gauge_f64_labeled(
            "app_factor_win_rate",
            "Win rate per factor",
            "factor=\"swap-momentum\"",
            0.65,
        );
        let out = buf.finish();
        assert!(out.contains("app_factor_win_rate{factor=\"swap-momentum\"}"));
    }

    #[test]
    fn raw_append() {
        let mut buf = PrometheusBuffer::new();
        buf.raw("# custom line\ncustom_metric 99\n");
        buf.counter("app_x", "X", 1);
        let out = buf.finish();
        assert!(out.starts_with("# custom line"));
        assert!(out.contains("app_x 1"));
    }
}
