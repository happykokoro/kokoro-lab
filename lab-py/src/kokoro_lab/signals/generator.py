"""Hierarchical signal generator ported from Rust signal-generator crate.

Manages multiple H-infinity filter instances (fast/medium/slow),
feeds market data through filters -> detectors -> confidence estimation,
and produces HierarchicalSignal output.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field
from enum import Enum

from .detectors import CUSUMDetector, ReversalMonitor, SpectralEventDetector
from .filters import EMA, HInfConfig, HInfinityFilter


class MarketRegime(Enum):
    TRENDING = "trending"
    RANGING = "ranging"
    VOLATILE = "volatile"
    UNKNOWN = "unknown"


@dataclass
class HierarchicalSignal:
    """Output of the HierarchicalSignalGenerator."""

    price: float = 0.0
    filtered_price: float = 0.0
    direction: float = 0.0
    trend_velocity: float = 0.0
    confidence: float = 0.0
    regime: MarketRegime = MarketRegime.UNKNOWN
    regime_change: bool = False
    reversal_flag: bool = False
    should_trade: bool = False
    reversal_probability: float = 0.0
    filter_diagnostics: dict = field(default_factory=dict)


class HierarchicalSignalGenerator:
    """Three-filter hierarchical signal generator.

    Maintains fast, medium, and slow H-infinity filters with different
    noise parameters. Feeds price data through the filter bank, then
    through model stress detection and spectral analysis to produce
    a fused signal with direction, confidence, and regime classification.
    """

    def __init__(
        self,
        initial_price: float = 0.0,
        fast_config: HInfConfig | None = None,
        medium_config: HInfConfig | None = None,
        slow_config: HInfConfig | None = None,
        enable_detectors: bool = True,
    ) -> None:
        fast_cfg = fast_config or HInfConfig(gamma=1.2)
        medium_cfg = medium_config or HInfConfig(gamma=1.5)
        slow_cfg = slow_config or HInfConfig(
            gamma=2.0,
            process_noise=(1e-9, 0.0, 0.0, 1e-11),
        )

        self._fast = HInfinityFilter(config=fast_cfg)
        self._medium = HInfinityFilter(config=medium_cfg)
        self._slow = HInfinityFilter(config=slow_cfg)

        # Velocity EMAs for each filter
        self._vel_fast_ema = EMA(5)
        self._vel_medium_ema = EMA(15)
        self._vel_slow_ema = EMA(50)

        # Detectors
        self._enable_detectors = enable_detectors
        self._cusum: CUSUMDetector | None = None
        self._spectral: SpectralEventDetector | None = None
        self._reversal_monitor: ReversalMonitor | None = None
        if enable_detectors:
            self._cusum = CUSUMDetector()
            self._spectral = SpectralEventDetector()
            self._reversal_monitor = ReversalMonitor()

        # State tracking
        self._price_history: deque[float] = deque(maxlen=500)
        self._ticks = 0
        self._avg_tick_secs = 1.0
        self._last_timestamp: float | None = None
        self._prev_regime = MarketRegime.UNKNOWN
        self._velocity_sign_age = 0
        self._prev_velocity_sign = True
        self._innovation_history: deque[float] = deque(maxlen=200)

        # Reversal recovery
        self._reversal_recovery_ticks = 0

        if initial_price > 0:
            self._price_history.append(initial_price)

    def update_tick_timing(self, timestamp_secs: float) -> None:
        if self._last_timestamp is not None:
            dt = max(timestamp_secs - self._last_timestamp, 0.001)
            alpha = 0.05
            self._avg_tick_secs = alpha * dt + (1.0 - alpha) * self._avg_tick_secs
        self._last_timestamp = timestamp_secs

    def process_price(self, price: float, dt: float = 1.0) -> HierarchicalSignal:
        self._price_history.append(price)
        tick_dt = self._avg_tick_secs

        # Three-filter update
        fast_result = self._fast.update_gated(price, tick_dt)
        medium_result = self._medium.update_gated(price, tick_dt)
        slow_result = self._slow.update_gated(price, tick_dt)

        # Track innovations
        self._innovation_history.append(medium_result.innovation)

        # EMA-smoothed velocities
        self._vel_fast_ema.update(fast_result.state.velocity)
        self._vel_medium_ema.update(medium_result.state.velocity)
        self._vel_slow_ema.update(slow_result.state.velocity)

        # Velocity sign tracking
        current_sign = self._vel_fast_ema.value >= 0.0
        if current_sign != self._prev_velocity_sign and self._ticks > 0:
            self._velocity_sign_age = 0
        else:
            self._velocity_sign_age += 1
        self._prev_velocity_sign = current_sign

        # Direction from velocity consensus
        direction = self._compute_direction()

        # Regime detection
        rv = self._realized_volatility(20)
        regime = self._detect_regime(rv)
        regime_change = self._ticks > 0 and regime != self._prev_regime
        self._prev_regime = regime

        # Model stress + spectral + reversal detection
        reversal_flag = False
        reversal_probability = 0.0
        cusum_score = 0.0
        cp_prob = 0.0
        phase_decelerating = False
        phase_coherence = 0.0

        if self._enable_detectors and self._cusum is not None:
            norm_inn = 0.0
            if medium_result.innovation_variance > 1e-20:
                norm_inn = medium_result.innovation / medium_result.innovation_variance**0.5
            stress = self._cusum.update(norm_inn)
            cusum_score = stress.score
            cp_prob = stress.changepoint_probability

        if (
            self._enable_detectors
            and self._spectral is not None
            and len(self._price_history) >= 16
        ):
            prices_list = list(self._price_history)
            spec_state = self._spectral.update(prices_list)
            phase_decelerating = spec_state.phase_decelerating
            phase_coherence = spec_state.phase_coherence

        if self._enable_detectors and self._reversal_monitor is not None:
            rev_state = self._reversal_monitor.update(
                cusum_score, cp_prob, phase_decelerating, phase_coherence
            )
            reversal_probability = rev_state.reversal_probability
            if rev_state.reversal_detected and self._reversal_recovery_ticks == 0:
                reversal_flag = True
                # Apply filter interventions
                self._fast.scale_velocity(0.3)
                self._medium.scale_velocity(0.3)
                self._slow.scale_velocity(0.3)
                self._fast.inflate_velocity_covariance(4.0)
                self._medium.inflate_velocity_covariance(4.0)
                self._slow.inflate_velocity_covariance(4.0)
                self._fast.scale_measurement_noise(0.5)
                self._medium.scale_measurement_noise(0.5)
                self._slow.scale_measurement_noise(0.5)
                self._reversal_recovery_ticks = 10
            elif self._reversal_recovery_ticks > 0:
                self._reversal_recovery_ticks -= 1
                if self._reversal_recovery_ticks == 0:
                    self._fast.restore_measurement_noise()
                    self._medium.restore_measurement_noise()
                    self._slow.restore_measurement_noise()
                    self._fast.restore_velocity_covariance()
                    self._medium.restore_velocity_covariance()
                    self._slow.restore_velocity_covariance()

        # Confidence
        confidence = self._compute_confidence(regime_change, reversal_flag, fast_result.state)

        # Trade gate
        should_trade = confidence > 0.3 and abs(direction) > 0.0

        self._ticks += 1

        return HierarchicalSignal(
            price=price,
            filtered_price=fast_result.state.price,
            direction=direction,
            trend_velocity=self._vel_medium_ema.value,
            confidence=confidence,
            regime=regime,
            regime_change=regime_change,
            reversal_flag=reversal_flag,
            should_trade=should_trade,
            reversal_probability=reversal_probability,
            filter_diagnostics={
                "fast": {
                    "price": fast_result.state.price,
                    "velocity": fast_result.state.velocity,
                    "uncertainty": fast_result.state.uncertainty,
                    "ticks": fast_result.state.ticks,
                },
                "medium": {
                    "price": medium_result.state.price,
                    "velocity": medium_result.state.velocity,
                    "uncertainty": medium_result.state.uncertainty,
                    "ticks": medium_result.state.ticks,
                },
                "slow": {
                    "price": slow_result.state.price,
                    "velocity": slow_result.state.velocity,
                    "uncertainty": slow_result.state.uncertainty,
                    "ticks": slow_result.state.ticks,
                },
            },
        )

    def _compute_direction(self) -> float:
        """Compute direction from multi-filter velocity consensus."""
        near_zero = 1e-10
        fast_dir = 1.0 if self._vel_fast_ema.value >= 0 else -1.0
        med_dir = 1.0 if self._vel_medium_ema.value >= 0 else -1.0

        if abs(self._vel_medium_ema.value) >= near_zero:
            # If fast and medium agree, strong signal
            if fast_dir == med_dir:
                return med_dir
            return med_dir * 0.5
        return 0.0

    def _detect_regime(self, rv: float) -> MarketRegime:
        if rv > 0.03:
            return MarketRegime.VOLATILE
        if self._velocity_sign_age >= 10:
            return MarketRegime.TRENDING
        return MarketRegime.RANGING

    def _realized_volatility(self, window: int) -> float:
        prices = list(self._price_history)
        if len(prices) < 3:
            return 0.01
        effective = min(window, len(prices))
        start = len(prices) - effective
        slc = prices[start:]
        returns = []
        for i in range(1, len(slc)):
            if slc[i - 1] > 1e-12:
                returns.append((slc[i] / slc[i - 1]) - 1.0)
        if not returns:
            return 0.01
        n = len(returns)
        mean = sum(returns) / n
        var = sum((r - mean) ** 2 for r in returns) / n
        return max(var**0.5, 1e-8)

    def _compute_confidence(self, regime_change: bool, reversal_flag: bool, fast_state) -> float:
        """Simplified confidence from filter agreement and innovation quality."""
        fast_dir = 1.0 if self._vel_fast_ema.value >= 0 else -1.0
        med_dir = 1.0 if self._vel_medium_ema.value >= 0 else -1.0
        slow_dir = 1.0 if self._vel_slow_ema.value >= 0 else -1.0

        agree_count = sum([
            fast_dir == med_dir,
            med_dir == slow_dir,
            fast_dir == slow_dir,
        ])
        filter_agreement = agree_count / 3.0

        # Uncertainty-based confidence
        uncertainty_conf = 1.0 / (1.0 + fast_state.uncertainty)

        # Innovation consistency
        inn_consistency = self._innovation_consistency()

        confidence = (
            0.3 * filter_agreement + 0.3 * uncertainty_conf + 0.2 * inn_consistency + 0.2 * 0.5
        )

        if regime_change:
            confidence *= 0.7
        if reversal_flag:
            confidence *= 0.5

        return max(0.0, min(1.0, confidence))

    def _innovation_consistency(self) -> float:
        inn = list(self._innovation_history)
        if len(inn) < 10:
            return 0.5
        n = len(inn)
        mean = sum(inn) / n
        var = sum((x - mean) ** 2 for x in inn)
        cov = sum((inn[i] - mean) * (inn[i - 1] - mean) for i in range(1, n))
        if var < 1e-20:
            return 1.0
        autocorr = cov / var
        return max(0.0, min(1.0, 1.0 - abs(autocorr)))

    @property
    def ticks(self) -> int:
        return self._ticks

    def is_warmed_up(self) -> bool:
        return self._ticks >= 20
