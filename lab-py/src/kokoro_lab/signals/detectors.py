"""Market detectors ported from Rust market-detectors crate.

Includes CUSUMDetector, SpectralEventDetector, and ReversalMonitor.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

import numpy as np
from scipy.signal import hilbert

from .filters import EMA


# ---------------------------------------------------------------------------
# CUSUMDetector — Bilateral cumulative sum change detection
# ---------------------------------------------------------------------------


@dataclass
class CUSUMState:
    """Output of the CUSUM detector."""

    alarm: bool = False
    score: float = 0.0
    s_high: float = 0.0
    s_low: float = 0.0
    changepoint_probability: float = 0.0
    stress_score: float = 0.0


class CUSUMDetector:
    """Bilateral CUSUM with optional Bayesian changepoint fusion.

    Detects persistent mean shifts in a normalized innovation sequence.
    S_high tracks positive shifts, S_low tracks negative shifts.
    An alarm fires when either accumulator exceeds the threshold.
    """

    def __init__(
        self,
        drift: float = 0.5,
        threshold: float = 5.0,
        hazard_lambda: float = 200.0,
        fusion_cusum_weight: float = 0.6,
        fusion_bayesian_weight: float = 0.4,
    ) -> None:
        self._drift = drift
        self._threshold = threshold
        self._s_high = 0.0
        self._s_low = 0.0

        # Bayesian changepoint state
        self._hazard_lambda = hazard_lambda
        self._run_length_dist = [1.0]
        self._run_means = [0.0]
        self._run_m2s = [0.0]
        self._run_counts = [0.0]
        self._max_run_length = 256

        self._fusion_cusum_weight = fusion_cusum_weight
        self._fusion_bayesian_weight = fusion_bayesian_weight

    def update(self, z: float) -> CUSUMState:
        """Update with a new normalized innovation value.

        Returns alarm status and scores.
        """
        alarm, cusum_score = self._update_cusum(z)
        cp_prob = self._update_bayesian(z)

        stress = (
            self._fusion_cusum_weight * cusum_score + self._fusion_bayesian_weight * cp_prob
        )
        stress = max(0.0, min(1.0, stress))

        return CUSUMState(
            alarm=alarm,
            score=cusum_score,
            s_high=self._s_high,
            s_low=self._s_low,
            changepoint_probability=cp_prob,
            stress_score=stress,
        )

    def _update_cusum(self, z: float) -> tuple[bool, float]:
        k = self._drift
        h = self._threshold

        self._s_high = max(self._s_high + z - k, 0.0)
        self._s_low = max(self._s_low - z - k, 0.0)

        alarm = self._s_high > h or self._s_low > h
        score = max(0.0, min(1.0, max(self._s_high, self._s_low) / h))

        if alarm:
            self._s_high = 0.0
            self._s_low = 0.0

        return alarm, score

    def _update_bayesian(self, z: float) -> float:
        hazard = 1.0 / self._hazard_lambda
        n = len(self._run_length_dist)

        # Predictive probability under each run length
        pred_probs = []
        for i in range(n):
            count = self._run_counts[i]
            mean = self._run_means[i]
            if count > 1.0:
                variance = self._run_m2s[i] / (count - 1.0) + 1.0 / (count + 1.0)
            else:
                variance = 1.0
            pred_probs.append(_gaussian_pdf(z, mean, max(variance, 0.01)))

        # Growth probabilities
        growth = [self._run_length_dist[i] * pred_probs[i] * (1.0 - hazard) for i in range(n)]

        # Changepoint mass
        cp_mass = sum(self._run_length_dist[i] * pred_probs[i] * hazard for i in range(n))

        # New distribution
        new_dist = [cp_mass] + growth
        total = sum(new_dist)
        if total > 1e-300:
            new_dist = [v / total for v in new_dist]
        else:
            new_dist = [1.0]

        # Update sufficient statistics (Welford online)
        new_means = [0.0]
        new_m2s = [0.0]
        new_counts = [0.0]

        for i in range(n):
            count = self._run_counts[i] + 1.0
            old_mean = self._run_means[i]
            new_mean = old_mean + (z - old_mean) / count
            new_m2 = self._run_m2s[i] + (z - old_mean) * (z - new_mean)
            new_means.append(new_mean)
            new_m2s.append(new_m2)
            new_counts.append(count)

        # Prune
        if len(new_dist) > self._max_run_length:
            new_dist = new_dist[: self._max_run_length]
            new_means = new_means[: self._max_run_length]
            new_m2s = new_m2s[: self._max_run_length]
            new_counts = new_counts[: self._max_run_length]
            total = sum(new_dist)
            if total > 1e-300:
                new_dist = [v / total for v in new_dist]

        self._run_length_dist = new_dist
        self._run_means = new_means
        self._run_m2s = new_m2s
        self._run_counts = new_counts

        return self._run_length_dist[0]


def _gaussian_pdf(x: float, mean: float, variance: float) -> float:
    z = (x - mean) / variance**0.5
    return math.exp(-0.5 * z * z) / (2.0 * math.pi * variance) ** 0.5


# ---------------------------------------------------------------------------
# SpectralEventDetector — Hilbert transform phase analysis
# ---------------------------------------------------------------------------


@dataclass
class SpectralEventState:
    amplitude_ratio: float = 1.0
    frequency_ratio: float = 1.0
    amplitude_intensity: float = 1.0
    frequency_intensity: float = 1.0
    event_intensity: float = 1.0
    event_detected: bool = False
    phase_coherence: float = 0.0
    inst_frequency: float = 0.0
    amplitude: float = 0.0
    inst_phase: float = 0.0
    phase_velocity: float = 0.0
    phase_velocity_ema: float = 0.0
    phase_decelerating: bool = False


class SpectralEventDetector:
    """Hilbert-based spectral event detector.

    Uses scipy.signal.hilbert to extract analytic signal, then computes
    instantaneous amplitude and frequency. Compares against dual EMA
    baselines (fast + slow) to detect anomalous events.
    """

    def __init__(
        self,
        fast_ema_window: int = 30,
        slow_ema_window: int = 500,
        phase_velocity_ema_window: int = 15,
        event_threshold: float = 4.0,
        min_warmup_ticks: int = 50,
        baseline_floor: float = 1e-6,
    ) -> None:
        self._amplitude_fast_ema = EMA(fast_ema_window)
        self._frequency_fast_ema = EMA(fast_ema_window)
        self._amplitude_slow_ema = EMA(slow_ema_window)
        self._frequency_slow_ema = EMA(slow_ema_window)
        self._phase_velocity_ema = EMA(phase_velocity_ema_window)

        self._event_threshold = event_threshold
        self._min_warmup_ticks = min_warmup_ticks
        self._baseline_floor = baseline_floor
        self._fast_ema_window = fast_ema_window

        self._tick_count = 0
        self._prev_inst_phase = 0.0
        self._prev_phase_velocity_ema = 0.0

    def update(self, prices: np.ndarray | list[float]) -> SpectralEventState:
        """Update with current price history slice.

        Requires at least 16 data points for the Hilbert transform.
        """
        self._tick_count += 1
        arr = np.asarray(prices, dtype=np.float64)

        if len(arr) < 16:
            return SpectralEventState()

        # Hilbert transform to get analytic signal
        analytic = hilbert(arr)
        inst_amplitude = np.abs(analytic)
        inst_phase_arr = np.unwrap(np.angle(analytic))

        # Use last sample's values
        amplitude = float(inst_amplitude[-1])
        inst_phase = float(np.angle(analytic[-1]))  # wrapped phase for velocity

        # Instantaneous frequency: d(phase)/dt
        if len(inst_phase_arr) >= 2:
            inst_frequency = abs(float(inst_phase_arr[-1] - inst_phase_arr[-2]))
        else:
            inst_frequency = 0.0

        # Phase coherence: consistency of phase differences
        if len(inst_phase_arr) >= 3:
            diffs = np.diff(inst_phase_arr)
            if len(diffs) > 1 and np.std(diffs) > 1e-12:
                phase_coherence = float(
                    1.0 / (1.0 + np.std(diffs) / max(abs(np.mean(diffs)), 1e-12))
                )
            else:
                phase_coherence = 1.0
        else:
            phase_coherence = 0.0

        # Update baselines
        self._amplitude_fast_ema.update(amplitude)
        self._amplitude_slow_ema.update(amplitude)
        self._frequency_fast_ema.update(inst_frequency)
        self._frequency_slow_ema.update(inst_frequency)

        # Phase velocity tracking
        if self._tick_count <= 1:
            phase_velocity = 0.0
        else:
            pv = inst_phase - self._prev_inst_phase
            if pv > math.pi:
                pv -= 2.0 * math.pi
            elif pv < -math.pi:
                pv += 2.0 * math.pi
            phase_velocity = pv

        pv_ema = self._phase_velocity_ema.update(phase_velocity)

        phase_decelerating = False
        if (
            self._tick_count > self._fast_ema_window
            and abs(self._prev_phase_velocity_ema) > 1e-4
        ):
            phase_decelerating = abs(pv_ema) < abs(self._prev_phase_velocity_ema) * 0.8

        self._prev_phase_velocity_ema = pv_ema
        self._prev_inst_phase = inst_phase

        # During warmup, don't fire events
        if self._tick_count < self._min_warmup_ticks:
            return SpectralEventState(
                phase_coherence=phase_coherence,
                inst_frequency=inst_frequency,
                amplitude=amplitude,
                inst_phase=inst_phase,
                phase_velocity=phase_velocity,
                phase_velocity_ema=pv_ema,
                phase_decelerating=phase_decelerating,
            )

        # Compute ratios
        floor = self._baseline_floor
        amp_fast = max(self._amplitude_fast_ema.value, floor)
        amp_slow = max(self._amplitude_slow_ema.value, floor)
        freq_fast = max(self._frequency_fast_ema.value, floor)
        freq_slow = max(self._frequency_slow_ema.value, floor)

        amplitude_ratio = amplitude / amp_fast
        frequency_ratio = inst_frequency / freq_fast

        amplitude_intensity = (amplitude / amp_fast) * (amplitude / amp_slow)
        frequency_intensity = (inst_frequency / freq_fast) * (inst_frequency / freq_slow)
        event_intensity = max(amplitude_intensity, frequency_intensity)
        event_detected = event_intensity > self._event_threshold

        return SpectralEventState(
            amplitude_ratio=amplitude_ratio,
            frequency_ratio=frequency_ratio,
            amplitude_intensity=amplitude_intensity,
            frequency_intensity=frequency_intensity,
            event_intensity=event_intensity,
            event_detected=event_detected,
            phase_coherence=phase_coherence,
            inst_frequency=inst_frequency,
            amplitude=amplitude,
            inst_phase=inst_phase,
            phase_velocity=phase_velocity,
            phase_velocity_ema=pv_ema,
            phase_decelerating=phase_decelerating,
        )

    @property
    def phase_coherence(self) -> float:
        return 0.0  # last update stores it in the returned state


# ---------------------------------------------------------------------------
# ReversalMonitor — Fuses CUSUM + spectral + Bayesian for reversal detection
# ---------------------------------------------------------------------------


@dataclass
class ReversalMonitorState:
    reversal_probability: float = 0.0
    reversal_detected: bool = False
    cusum_component: float = 0.0
    bayesian_component: float = 0.0
    spectral_component: float = 0.0


class ReversalMonitor:
    """Fuses reversal signals from CUSUM, Bayesian changepoint, and spectral
    phase deceleration into a single calibrated reversal probability.
    """

    def __init__(
        self,
        stress_weight: float = 0.35,
        spectral_weight: float = 0.25,
        bayesian_weight: float = 0.40,
        threshold: float = 0.6,
    ) -> None:
        self._stress_weight = stress_weight
        self._spectral_weight = spectral_weight
        self._bayesian_weight = bayesian_weight
        self._threshold = threshold

    def update(
        self,
        cusum_score: float,
        bayesian_prob: float,
        phase_decelerating: bool,
        phase_coherence: float,
    ) -> ReversalMonitorState:
        spectral_prob = min(phase_coherence, 1.0) if phase_decelerating else 0.0

        fused = max(
            0.0,
            min(
                1.0,
                self._stress_weight * cusum_score
                + self._bayesian_weight * bayesian_prob
                + self._spectral_weight * spectral_prob,
            ),
        )

        return ReversalMonitorState(
            reversal_probability=fused,
            reversal_detected=fused > self._threshold,
            cusum_component=cusum_score,
            bayesian_component=bayesian_prob,
            spectral_component=spectral_prob,
        )
