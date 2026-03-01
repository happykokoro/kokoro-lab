use super::HierarchicalSignalGenerator;
use dsp_filters::filters::hinf_filter::HInfUpdateResult;

impl HierarchicalSignalGenerator {
    /// Determine if the signal is strong enough to trade.
    ///
    /// Returns `(should_trade, convergence_block)`.
    pub(crate) fn compute_should_trade(&self, price: f64, confidence: f64) -> (bool, bool) {
        let flow_active = self.order_flow.is_active();
        let relative_velocity = self.velocity.ema_medium.value.abs() / price.max(0.01);
        let vel_threshold =
            self.config.trade_gate.min_relative_velocity / self.avg_tick_secs.max(0.1);
        let flow_signal = flow_active
            && self.order_flow.state().flow_momentum_ema.abs()
                > self.config.trade_gate.flow_momentum_threshold;
        let whale_signal = self.whale_detector.has_active_signals();
        let cluster_signal = !self.cluster_detector.active_clusters().is_empty();
        let micro_active = flow_signal || whale_signal || cluster_signal;

        // Momentum confidence can further relax the velocity threshold
        let momentum = self.compute_momentum_signal();
        let momentum_boost = momentum.confidence
            > self.config.trade_gate.momentum_confidence_threshold
            && momentum.direction.abs() > 0.3;
        let adjusted_threshold = if momentum_boost {
            vel_threshold * self.config.trade_gate.momentum_boost_multiplier
        } else if micro_active {
            vel_threshold * self.config.trade_gate.micro_active_multiplier
        } else {
            vel_threshold
        };
        // Convergence gate: both model stress AND spectral event must fire for hard stop.
        let convergence_block = self.convergence.last_model_stress.stress_score
            > self.config.model_stress.stress_threshold
            && self.convergence.last_spectral_event.event_detected;
        let should_trade = (relative_velocity > adjusted_threshold)
            && confidence > self.config.trade_gate.min_confidence
            && !convergence_block;
        (should_trade, convergence_block)
    }

    /// Check if precision filter should activate based on current market conditions.
    pub(crate) fn check_precision_activation(
        &mut self,
        fast_norm_inn: f64,
        reversal_flag: bool,
        regime_change: bool,
        medium_result: &HInfUpdateResult,
    ) {
        if !self.config.enable_conditional_activation || self.precision.active {
            return;
        }
        let innovation_spike = fast_norm_inn > self.config.hinf.innovation_gate_inflate;
        let stress_alarm = self.convergence.last_model_stress.cusum_alarm;
        if reversal_flag || regime_change || innovation_spike || stress_alarm {
            self.precision.active = true;
            self.precision.ticks_remaining = self.config.precision_activation_window;
            self.precision.trigger = if stress_alarm {
                "model_stress_alarm".to_string()
            } else if reversal_flag {
                "reversal_flag".to_string()
            } else if regime_change {
                "regime_change".to_string()
            } else {
                "innovation_spike".to_string()
            };
            self.filters.fast.warm_start_from(&self.filters.medium);
            self.filters.last_fast_result = Some(medium_result.clone());
        }
    }
}
