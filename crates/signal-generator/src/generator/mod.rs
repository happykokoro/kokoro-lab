mod confidence;
mod diagnostics;
mod direction;
mod filter_state;
pub mod momentum;
mod predictions;
mod trade_gate;

pub use confidence::EmpiricalAccuracyTracker;
use filter_state::{ConvergenceState, FilterBank, PrecisionState, VelocityState};

use crate::config::HierarchicalConfig;
use crate::types::{FilterStateDiagnostics, FilterTickState, HierarchicalSignal};
use dsp_filters::conformal::ConformalWrapper;
use dsp_filters::filters::hilbert::HilbertTransform;
use dsp_filters::filters::hinf_filter::{HInfUpdateResult, HInfinityFilter};
use dsp_filters::filters::mellin::MellinTransform;
use dsp_filters::filters::precision_filter::PrecisionOutput;
use dsp_filters::filters::statistical::StatisticalMetrics;
use dsp_filters::filters::trend_filter::TrendOutput;
use dsp_filters::filters::wavelet::MarketRegime;
use dsp_filters::Ema;
use market_detectors::detectors::cluster_detector::ClusterDetector;
use market_detectors::detectors::model_stress::{ModelStressDetector, ModelStressState};
use market_detectors::detectors::order_flow::OrderFlowIndicator;
use market_detectors::detectors::reversal_monitor::{ReversalMonitor, ReversalMonitorState};
use market_detectors::detectors::spectral_event::{SpectralEventDetector, SpectralEventState};
use market_detectors::detectors::swap_tracker::{SwapMetrics, SwapPressureTracker};
use market_detectors::detectors::volume_tracker::{OhlcvTick, VolumeState, VolumeTracker};
use market_detectors::detectors::whale_detector::WhaleDetector;
use std::collections::VecDeque;

pub struct HierarchicalSignalGenerator {
    pub(crate) filters: FilterBank,
    pub(crate) velocity: VelocityState,
    pub(crate) precision: PrecisionState,
    pub(crate) convergence: ConvergenceState,
    pub(crate) prev_regime: MarketRegime,
    pub(crate) ticks: usize,
    pub(crate) last_innovation_quality: f64,
    pub(crate) reversal_threshold: f64,
    vol_high_threshold: f64,
    trending_sign_age: usize,
    pub(crate) price_history: VecDeque<f64>,
    pub(crate) max_history: usize,
    pub(crate) conformal_300s: ConformalWrapper,
    pub(crate) conformal_1800s: ConformalWrapper,
    pub(crate) conformal_3600s: ConformalWrapper,
    pub(crate) swap_tracker: Option<SwapPressureTracker>,
    pub(crate) volume_tracker: Option<VolumeTracker>,
    pub(crate) hilbert: HilbertTransform,
    pub(crate) mellin: MellinTransform,
    pub(crate) cached_hurst: f64,
    pub(crate) cached_fractal_dim: f64,
    pub(crate) cached_sample_entropy: f64,
    stats_update_interval: usize,
    /// Estimated seconds per tick, for converting velocity to per-second units.
    pub(crate) avg_tick_secs: f64,
    last_timestamp: Option<f64>,
    pub(crate) long_horizon_reversion_scale: f64,
    pub(crate) config: HierarchicalConfig,
    /// Empirical accuracy tracker for rolling prediction outcomes.
    pub(crate) empirical_accuracy: EmpiricalAccuracyTracker,
    /// Rolling innovation values for autocorrelation computation.
    pub(crate) innovation_history: VecDeque<f64>,
    /// Last filter state diagnostics.
    pub(crate) last_filter_diagnostics: Option<FilterStateDiagnostics>,
    /// Tick-based order flow indicator.
    pub(crate) order_flow: OrderFlowIndicator,
    /// Large trade (whale) detector.
    pub(crate) whale_detector: WhaleDetector,
    /// Directional trade cluster detector.
    pub(crate) cluster_detector: ClusterDetector,
}

impl HierarchicalSignalGenerator {
    pub fn new(initial_price: f64) -> Self {
        Self::with_config(initial_price, HierarchicalConfig::default())
    }

    pub fn with_config(initial_price: f64, config: HierarchicalConfig) -> Self {
        let swap_tracker = if config.enable_swap_pressure {
            Some(SwapPressureTracker::new(
                config.swap_window_secs,
                &config.swap,
            ))
        } else {
            None
        };
        let volume_tracker = if config.enable_volume_tracking {
            Some(VolumeTracker::new(config.volume_ema_window, &config.volume))
        } else {
            None
        };
        let model_stress_detector = if config.enable_model_stress {
            Some(ModelStressDetector::new(config.model_stress.clone()))
        } else {
            None
        };
        let spectral_event_detector = if config.enable_spectral_events {
            // Auto-scale EMA windows for tick rate: at 5s ticks, 1/5 the window.
            // NOTE: Currently only spectral detector windows are auto-scaled.
            // Other time-dependent parameters (e.g. model_stress, swap_window_secs)
            // still assume 1s ticks and may need manual tuning for slower tick rates.
            let mut spectral_cfg = config.spectral_event.clone();
            if config.tick_interval_secs > 1.0 {
                let scale = (1.0 / config.tick_interval_secs).max(0.1);
                spectral_cfg.fast_ema_window = (spectral_cfg.fast_ema_window as f64 * scale)
                    .round()
                    .max(5.0) as usize;
                spectral_cfg.slow_ema_window = (spectral_cfg.slow_ema_window as f64 * scale)
                    .round()
                    .max(50.0) as usize;
                spectral_cfg.phase_velocity_ema_window =
                    (spectral_cfg.phase_velocity_ema_window as f64 * scale)
                        .round()
                        .max(5.0) as usize;
            }
            Some(SpectralEventDetector::new(spectral_cfg))
        } else {
            None
        };
        let max_history = config.internal.max_history;
        let stats_update_interval = config.internal.stats_update_interval;
        Self {
            filters: FilterBank {
                fast: HInfinityFilter::with_config(config.hinf.clone()),
                medium: HInfinityFilter::with_config(config.hinf_medium.clone()),
                slow: HInfinityFilter::with_config(config.hinf_slow.clone()),
                last_fast_result: None,
                last_medium_result: None,
                last_slow_result: None,
            },
            velocity: VelocityState {
                ema_fast: Ema::new(config.velocity_ema_window),
                ema_medium: Ema::new(config.ema.medium_window),
                ema_slow: Ema::new(config.ema.slow_window),
                prev_sign: false,
                sign_age: 0,
                prev_velocity: 0.0,
            },
            precision: PrecisionState {
                active: false,
                ticks_remaining: 0,
                trigger: String::new(),
            },
            convergence: ConvergenceState {
                model_stress_detector,
                spectral_event_detector,
                last_model_stress: ModelStressState::default(),
                last_spectral_event: SpectralEventState::default(),
                last_convergence_block: false,
                reversal_monitor: ReversalMonitor::with_config(config.reversal_monitor.clone()),
                last_reversal_state: ReversalMonitorState::default(),
                reversal_recovery_ticks: 0,
            },
            prev_regime: MarketRegime::Unknown,
            ticks: 0,
            last_innovation_quality: 0.5,
            reversal_threshold: config.reversal_threshold,
            vol_high_threshold: config.vol_high_threshold,
            trending_sign_age: config.trending_sign_age,
            price_history: VecDeque::from(vec![initial_price]),
            max_history,
            conformal_300s: ConformalWrapper::default(),
            conformal_1800s: ConformalWrapper::default(),
            conformal_3600s: ConformalWrapper::default(),
            swap_tracker,
            volume_tracker,
            hilbert: HilbertTransform::new(),
            mellin: MellinTransform::new(),
            cached_hurst: 0.5,
            cached_fractal_dim: 1.5,
            cached_sample_entropy: 1.0,
            stats_update_interval,
            avg_tick_secs: 1.0,
            last_timestamp: None,
            long_horizon_reversion_scale: config.long_horizon_reversion_scale,
            empirical_accuracy: EmpiricalAccuracyTracker::new(config.empirical_accuracy_window),
            innovation_history: VecDeque::new(),
            last_filter_diagnostics: None,
            order_flow: OrderFlowIndicator::new(&config.order_flow),
            whale_detector: WhaleDetector::new(&config.whale),
            cluster_detector: ClusterDetector::new(&config.cluster),
            config,
        }
    }

    /// Track tick timing for velocity unit conversion (velocity is per-tick, predictions need per-second).
    pub fn update_tick_timing(&mut self, timestamp_secs: f64) {
        if let Some(prev) = self.last_timestamp {
            let dt = (timestamp_secs - prev).max(self.config.internal.min_dt);
            // EMA of tick duration
            let alpha = self.config.internal.tick_ema_alpha;
            self.avg_tick_secs = alpha * dt + (1.0 - alpha) * self.avg_tick_secs;
        }
        self.last_timestamp = Some(timestamp_secs);
    }

    pub fn process_swap(&mut self, action: &str, amount_in: f64, amount_out: f64, timestamp: f64) {
        let is_buy = action.eq_ignore_ascii_case("buy");
        let volume = if is_buy { amount_in } else { amount_out };

        // Existing: swap pressure tracker
        if let Some(tracker) = &mut self.swap_tracker {
            tracker.process_swap(timestamp, is_buy, amount_in, amount_out);
        }

        // Order flow indicator (tick-based)
        self.order_flow.process_trade(timestamp, is_buy, volume);

        // Whale detector
        self.whale_detector.process_trade(timestamp, is_buy, volume);

        // Cluster detector (needs current price for phase classification)
        let current_price = self.price_history.back().copied().unwrap_or(0.0);
        self.cluster_detector
            .process_trade(timestamp, is_buy, volume, current_price);
    }

    pub fn swap_metrics(&self) -> Option<&SwapMetrics> {
        self.swap_tracker
            .as_ref()
            .filter(|t| t.is_active())
            .map(|t| t.metrics())
    }

    pub fn process_ohlcv_tick(&mut self, tick: &OhlcvTick) {
        if let Some(tracker) = &mut self.volume_tracker {
            tracker.process_tick(tick);
        }
    }

    pub fn volume_state(&self) -> Option<VolumeState> {
        self.volume_tracker
            .as_ref()
            .filter(|t| t.state().active)
            .map(|t| t.state())
    }

    pub fn order_flow(&self) -> &OrderFlowIndicator {
        &self.order_flow
    }

    pub fn whale_detector(&self) -> &WhaleDetector {
        &self.whale_detector
    }

    pub fn cluster_detector(&self) -> &ClusterDetector {
        &self.cluster_detector
    }

    pub fn last_hinf_result(&self) -> Option<&HInfUpdateResult> {
        self.filters.last_fast_result.as_ref()
    }

    pub fn realized_volatility_20(&self) -> f64 {
        self.realized_volatility_window(20)
    }

    /// Recompute expensive statistical metrics every N ticks.
    fn update_statistical_metrics(&mut self) {
        if !self.ticks.is_multiple_of(self.stats_update_interval) {
            return;
        }
        if let Some(m) = StatisticalMetrics::compute(self.price_history.as_slices().0) {
            self.cached_hurst = m.hurst_exponent;
            self.cached_fractal_dim = m.fractal_dimension;
            self.cached_sample_entropy = m.sample_entropy;
        }
    }

    /// Dynamic reversion factor based on Hurst exponent.
    /// H > 0.5 (trending) -> low reversion, H < 0.5 (mean-reverting) -> high reversion.
    pub(crate) fn dynamic_reversion_factor(&self) -> f64 {
        (1.0 - self.cached_hurst).clamp(0.1, 0.9)
    }

    pub fn process_price(&mut self, price: f64, _dt: f64) -> HierarchicalSignal {
        self.price_history.push_back(price);
        if self.price_history.len() > self.max_history {
            self.price_history.pop_front();
        }
        self.price_history.make_contiguous();

        // ── Three-filter update with conditional activation ──
        // Check base filter reset BEFORE updating (so the update sees clean state)
        if self.config.base_filter_reset_interval > 0
            && self.filters.slow.tick_count() > 0
            && self
                .filters
                .slow
                .tick_count()
                .is_multiple_of(self.config.base_filter_reset_interval)
        {
            self.filters.slow.reset();
        }

        // Medium and slow always run
        let medium_result = self.filters.medium.update_gated(price, self.avg_tick_secs);
        let slow_result = self.filters.slow.update_gated(price, self.avg_tick_secs);

        // Fast (precision) filter: conditional on activation
        let fast_result = if self.config.enable_conditional_activation {
            if self.precision.active {
                // Update fast filter normally
                let result = self.filters.fast.update_gated(price, self.avg_tick_secs);
                // Decrement activation window
                if self.precision.ticks_remaining > 0 {
                    self.precision.ticks_remaining -= 1;
                }
                if self.precision.ticks_remaining == 0 {
                    self.precision.active = false;
                    self.precision.trigger = String::new();
                }
                result
            } else {
                // Precision filter inactive — produce a synthetic result from medium filter
                // so downstream code has consistent data
                HInfUpdateResult {
                    state: medium_result.state.clone(),
                    innovation: medium_result.innovation,
                    innovation_variance: medium_result.innovation_variance,
                    gated: medium_result.gated,
                    inflated: medium_result.inflated,
                    p_matrix: medium_result.p_matrix,
                    r_effective: medium_result.r_effective,
                    predicted_state: medium_result.predicted_state,
                    measurement_normalized: medium_result.measurement_normalized,
                    gain: medium_result.gain,
                    reference_price: medium_result.reference_price,
                }
            }
        } else {
            // Conditional activation disabled: always update fast filter
            self.filters.fast.update_gated(price, self.avg_tick_secs)
        };

        self.filters.last_fast_result = Some(fast_result.clone());
        self.filters.last_medium_result = Some(medium_result.clone());
        self.filters.last_slow_result = Some(slow_result.clone());

        // Track innovation history for autocorrelation
        self.innovation_history.push_back(medium_result.innovation);
        while self.innovation_history.len() > 200 {
            self.innovation_history.pop_front();
        }

        // ── Model stress detector update ──
        if let Some(ref mut detector) = self.convergence.model_stress_detector {
            let norm_inn = if medium_result.innovation_variance > 1e-20 {
                medium_result.innovation / medium_result.innovation_variance.sqrt()
            } else {
                0.0
            };
            self.convergence.last_model_stress = detector.update(norm_inn);
        }

        // ── Spectral event detector update (every N ticks) ──
        if let Some(ref mut detector) = self.convergence.spectral_event_detector {
            let interval = self.config.spectral_event.update_interval.max(1);
            if self.ticks.is_multiple_of(interval) {
                let prices = self.price_history.as_slices().0;
                if prices.len() >= 16 {
                    self.convergence.last_spectral_event = detector.update(prices);
                }
            }
        }

        // ── Reversal monitor update (only meaningful with at least one detector) ──
        let has_detectors = self.convergence.model_stress_detector.is_some()
            || self.convergence.spectral_event_detector.is_some();
        if has_detectors {
            let stress = &self.convergence.last_model_stress;
            let spectral = &self.convergence.last_spectral_event;
            self.convergence.last_reversal_state = self.convergence.reversal_monitor.update(
                stress.cusum_score,
                stress.changepoint_probability,
                spectral.phase_decelerating,
                spectral.phase_coherence,
            );

            if self.convergence.last_reversal_state.reversal_detected
                && self.convergence.reversal_recovery_ticks == 0
            {
                // Velocity decay toward zero
                self.filters.fast.scale_velocity(0.3);
                self.filters.medium.scale_velocity(0.3);
                self.filters.slow.scale_velocity(0.3);
                // Inflate velocity covariance (widen uncertainty)
                self.filters.fast.inflate_velocity_covariance(4.0);
                self.filters.medium.inflate_velocity_covariance(4.0);
                self.filters.slow.inflate_velocity_covariance(4.0);
                // Increase data trust temporarily
                self.filters.fast.scale_measurement_noise(0.5);
                self.filters.medium.scale_measurement_noise(0.5);
                self.filters.slow.scale_measurement_noise(0.5);
                self.convergence.reversal_recovery_ticks =
                    self.convergence.reversal_monitor.config().recovery_ticks;
            } else if self.convergence.reversal_recovery_ticks > 0 {
                self.convergence.reversal_recovery_ticks -= 1;
                if self.convergence.reversal_recovery_ticks == 0 {
                    // Restore measurement noise to configured defaults
                    self.filters.fast.restore_measurement_noise();
                    self.filters.medium.restore_measurement_noise();
                    self.filters.slow.restore_measurement_noise();
                    // Restore velocity covariance to sane post-converge value
                    self.filters.fast.restore_velocity_covariance();
                    self.filters.medium.restore_velocity_covariance();
                    self.filters.slow.restore_velocity_covariance();
                }
            }
        }

        // Build filter state diagnostics with full state matrix
        let fast_norm_inn = if fast_result.innovation_variance > 1e-20 {
            fast_result.innovation.abs() / fast_result.innovation_variance.sqrt()
        } else {
            0.0
        };
        let make_tick_state = |r: &HInfUpdateResult| -> FilterTickState {
            let ref_p = r.reference_price.max(1e-12);
            FilterTickState {
                state: [r.state.price / ref_p, r.state.velocity / ref_p],
                p_matrix: r.p_matrix,
                predicted_state: r.predicted_state,
                measurement: r.measurement_normalized,
                innovation: r.innovation,
                innovation_variance: r.innovation_variance,
                gain: r.gain,
                r_effective: r.r_effective,
                reference_price: r.reference_price,
                gated: r.gated,
                inflated: r.inflated,
            }
        };
        self.last_filter_diagnostics = Some(FilterStateDiagnostics {
            fast: make_tick_state(&fast_result),
            medium: make_tick_state(&medium_result),
            slow: make_tick_state(&slow_result),
            precision_active: self.precision.active,
            precision_ticks_remaining: self.precision.ticks_remaining,
            precision_trigger: self.precision.trigger.clone(),
        });

        // EMA-smoothed velocity per filter with matched windows
        // When precision filter is inactive, fast velocity tracks medium
        let effective_fast_velocity = if self.precision.active {
            fast_result.state.velocity
        } else {
            medium_result.state.velocity
        };
        self.velocity.ema_fast.update(effective_fast_velocity);
        self.velocity
            .ema_medium
            .update(medium_result.state.velocity);
        self.velocity.ema_slow.update(slow_result.state.velocity);

        // Track velocity sign age (based on fast filter)
        let current_sign = self.velocity.ema_fast.value >= 0.0;
        if current_sign != self.velocity.prev_sign && self.ticks > 0 {
            self.velocity.sign_age = 0;
        } else {
            self.velocity.sign_age += 1;
        }
        self.velocity.prev_sign = current_sign;

        let direction = self.compute_direction();

        // Regime detection
        let rv = self.realized_volatility_window(20);
        let swap_intensity = self
            .swap_tracker
            .as_ref()
            .filter(|t| t.is_active())
            .map(|t| t.metrics().swap_intensity)
            .unwrap_or(0.0);
        let regime = self.detect_regime(rv, swap_intensity);
        let regime_change = self.ticks > 0 && regime != self.prev_regime;
        self.prev_regime = regime.clone();

        // Reversal flag
        let acceleration = fast_result.state.velocity - self.velocity.prev_velocity;
        let mut reversal_flag = if self.velocity.ema_fast.value.abs() > 1e-12 {
            acceleration / self.velocity.ema_fast.value < self.reversal_threshold
        } else {
            false
        };
        self.velocity.prev_velocity = fast_result.state.velocity;

        // Swap-based reversal
        if let Some(tracker) = &self.swap_tracker {
            if tracker.is_active() {
                let m = tracker.metrics();
                let price_down = direction < 0.0;
                let price_up = direction > 0.0;
                if (m.buy_ratio > 0.8 && price_down) || (m.buy_ratio < 0.2 && price_up) {
                    reversal_flag = true;
                }
            }
        }

        // Reversal monitor fusion-based reversal
        if self.convergence.last_reversal_state.reversal_detected {
            reversal_flag = true;
        }

        self.check_precision_activation(
            fast_norm_inn,
            reversal_flag,
            regime_change,
            &medium_result,
        );

        // Innovation quality
        self.last_innovation_quality = if fast_result.innovation_variance > 1e-20 {
            let normalized = fast_result.innovation.abs() / fast_result.innovation_variance.sqrt();
            (-normalized * 0.5).exp()
        } else {
            0.5
        };
        if fast_result.gated {
            self.last_innovation_quality *= 0.3;
        }

        let (confidence, filter_confidence, confidence_breakdown) = self.compute_confidence(
            regime_change,
            reversal_flag,
            direction,
            &fast_result,
            &regime,
        );

        let (should_trade, convergence_block) = self.compute_should_trade(price, confidence);
        self.convergence.last_convergence_block = convergence_block;

        let conditioned_velocity = self.velocity.ema_medium.value;

        self.ticks += 1;

        // Periodically recompute expensive statistical metrics
        self.update_statistical_metrics();

        let regime_cfg = &self.config.regime;
        let trend_output = TrendOutput {
            direction,
            trend_velocity: self.velocity.ema_medium.value,
            trend_acceleration: acceleration,
            trend_confidence: confidence,
            trending_probability: match &regime {
                MarketRegime::Trending => regime_cfg.trending_probability,
                MarketRegime::Ranging => regime_cfg.ranging_probability,
                MarketRegime::Volatile => regime_cfg.volatile_probability,
                MarketRegime::Unknown => 0.5,
            },
            regime: regime.clone(),
            regime_change,
            reversal_flag,
            velocity_sign_age: self.velocity.sign_age,
            converged: true,
            convergence_score: self.last_innovation_quality,
        };

        let precision_output = PrecisionOutput {
            filtered_price: fast_result.state.price,
            velocity: fast_result.state.velocity,
            conditioned_velocity,
            uncertainty: fast_result.state.uncertainty,
        };

        HierarchicalSignal {
            price,
            filtered_price: fast_result.state.price,
            direction,
            trend_velocity: self.velocity.ema_medium.value,
            conditioned_velocity,
            confidence,
            filter_confidence,
            regime,
            regime_change,
            reversal_flag,
            should_trade,
            trend_output,
            precision_output,
            confidence_breakdown: Some(confidence_breakdown),
            prediction_diagnostics: Vec::new(),
            model_stress_state: if self.convergence.model_stress_detector.is_some() {
                Some(self.convergence.last_model_stress.clone())
            } else {
                None
            },
            spectral_event_state: if self.convergence.spectral_event_detector.is_some() {
                Some(self.convergence.last_spectral_event.clone())
            } else {
                None
            },
            reversal_probability: self.convergence.last_reversal_state.reversal_probability,
            reversal_state: if self.convergence.model_stress_detector.is_some()
                || self.convergence.spectral_event_detector.is_some()
            {
                Some(self.convergence.last_reversal_state.clone())
            } else {
                None
            },
        }
    }

    pub fn last_filter_diagnostics(&self) -> Option<&FilterStateDiagnostics> {
        self.last_filter_diagnostics.as_ref()
    }

    pub fn empirical_accuracy(&self) -> &EmpiricalAccuracyTracker {
        &self.empirical_accuracy
    }

    pub fn precision_active(&self) -> bool {
        self.precision.active
    }

    pub fn precision_ticks_remaining(&self) -> usize {
        self.precision.ticks_remaining
    }

    pub fn precision_trigger(&self) -> &str {
        &self.precision.trigger
    }

    pub fn is_warmed_up(&self) -> bool {
        self.filters.fast.is_warmed_up()
    }
}

/// Alias for new code. Prefer `SignalGenerator` in new code.
pub type SignalGenerator = HierarchicalSignalGenerator;

#[cfg(test)]
mod tests;
