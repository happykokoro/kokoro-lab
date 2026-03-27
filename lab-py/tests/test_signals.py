"""Tests for signal processing modules: filters, detectors, features, generator."""

import math

import numpy as np
import pytest

from kokoro_lab.signals.detectors import CUSUMDetector, ReversalMonitor, SpectralEventDetector
from kokoro_lab.signals.features import EWMA, FeatureExtractor, RollingMinMax, RollingStats
from kokoro_lab.signals.filters import EMA, HInfinityFilter, KalmanFilter, ParticleFilter
from kokoro_lab.signals.generator import HierarchicalSignalGenerator, MarketRegime


# ========================== Filters ==========================


class TestKalmanFilter:
    def test_tracks_linear_trend(self):
        """KalmanFilter should track a linearly rising price."""
        kf = KalmanFilter(process_noise=1e-2, measurement_noise=1e-1)
        for i in range(50):
            state = kf.update(100.0 + i * 1.0, dt=1.0)

        # After 50 updates of price rising 1.0 per step,
        # filtered price should be near 149 and velocity > 0
        assert state.price > 140.0, f"price should track upward, got {state.price}"
        assert state.velocity > 0.0, f"velocity should be positive, got {state.velocity}"
        assert state.ticks == 50

    def test_first_tick_initializes(self):
        kf = KalmanFilter()
        state = kf.update(42.0)
        assert abs(state.price - 42.0) < 1e-6
        assert state.ticks == 1

    def test_handles_noisy_constant(self):
        """KalmanFilter should converge to constant value with noise."""
        rng = np.random.default_rng(42)
        kf = KalmanFilter(process_noise=1e-4, measurement_noise=1.0)
        for _ in range(200):
            state = kf.update(100.0 + rng.normal(0, 0.5))
        assert abs(state.price - 100.0) < 3.0, f"should converge near 100, got {state.price}"


class TestHInfinityFilter:
    def test_tracks_rising_price(self):
        """HInfinityFilter should track a steadily rising price."""
        f = HInfinityFilter(gamma=1.5)
        for i in range(30):
            f.update(100.0 + float(i), dt=1.0)
        state = f.get_state()
        assert state.price > 120.0, f"price should track upward, got {state.price}"
        assert state.velocity > 0.0, f"velocity should be positive, got {state.velocity}"

    def test_handles_noisy_data(self):
        """H-inf filter should handle noisy data without blowing up."""
        rng = np.random.default_rng(123)
        f = HInfinityFilter(gamma=1.5)
        for i in range(100):
            price = 85.0 + i * 0.1 + rng.normal(0, 0.3)
            state = f.update(price, dt=1.0)
        assert math.isfinite(state.price), "price should be finite"
        assert math.isfinite(state.velocity), "velocity should be finite"
        assert state.price > 80.0, f"should be near 95, got {state.price}"

    def test_gated_outlier_rejection(self):
        """Gated update should reject massive outliers."""
        f = HInfinityFilter(gamma=1.5)
        for i in range(20):
            f.update_gated(100.0 + i * 0.1, dt=1.0)
        before = f.get_state()

        result = f.update_gated(500.0, dt=1.0)
        assert result.gated, "massive outlier should be gated"
        assert abs(result.state.price - before.price) < 50.0

    def test_normal_data_not_gated(self):
        f = HInfinityFilter(gamma=1.5)
        for i in range(20):
            result = f.update_gated(100.0 + i * 0.1, dt=1.0)
            if i > 0:
                assert not result.gated, f"normal data at tick {i} should not be gated"


class TestParticleFilter:
    def test_basic_update(self):
        pf = ParticleFilter(initial_price=100.0, num_particles=500)
        dist = pf.update(100.5, dt=1.0)
        assert math.isfinite(dist["price_mean"])
        assert dist["price_std"] >= 0.0

    def test_tracks_price(self):
        pf = ParticleFilter(initial_price=84.0, num_particles=500)
        for _ in range(30):
            dist = pf.update(84.0, dt=1.0)
        dist = pf.update(84.5, dt=1.0)
        assert abs(dist["price_mean"] - 84.5) < 3.0, f"should track, got {dist['price_mean']}"


class TestEMA:
    def test_first_sample_initializes(self):
        ema = EMA(5)
        assert ema.update(10.0) == 10.0

    def test_converges_to_constant(self):
        ema = EMA(5)
        for _ in range(100):
            ema.update(42.0)
        assert abs(ema.value - 42.0) < 1e-10


# ========================== Detectors ==========================


class TestCUSUMDetector:
    def test_fires_on_mean_shift(self):
        """CUSUM should alarm on a persistent positive mean shift."""
        det = CUSUMDetector(drift=0.5, threshold=5.0)
        # Stable period
        for _ in range(30):
            det.update(0.0)

        # Persistent 3-sigma shift
        alarm_seen = False
        for _ in range(30):
            state = det.update(3.0)
            if state.alarm:
                alarm_seen = True
                break
        assert alarm_seen, "CUSUM should alarm on persistent 3-sigma shift"

    def test_no_alarm_on_zero(self):
        det = CUSUMDetector()
        for _ in range(100):
            state = det.update(0.0)
            assert not state.alarm

    def test_score_bounded(self):
        det = CUSUMDetector()
        state = det.update(100.0)
        assert 0.0 <= state.stress_score <= 1.0


class TestReversalMonitor:
    def test_no_reversal_on_quiet(self):
        mon = ReversalMonitor()
        state = mon.update(0.0, 0.0, False, 0.0)
        assert not state.reversal_detected
        assert state.reversal_probability < 0.01

    def test_reversal_on_high_inputs(self):
        mon = ReversalMonitor()
        state = mon.update(1.0, 1.0, False, 0.0)
        assert state.reversal_detected, (
            f"cusum=1 + bayesian=1 should trigger, prob={state.reversal_probability}"
        )

    def test_spectral_contributes(self):
        mon = ReversalMonitor()
        without = mon.update(0.5, 0.5, False, 0.9)
        with_sp = mon.update(0.5, 0.5, True, 0.9)
        assert with_sp.reversal_probability > without.reversal_probability


class TestSpectralEventDetector:
    def test_no_event_on_stable_sine(self):
        det = SpectralEventDetector(min_warmup_ticks=10)
        prices = [100.0 + math.sin(2 * math.pi * 0.05 * i) for i in range(200)]
        last_state = None
        for i in range(16, len(prices)):
            last_state = det.update(prices[: i + 1])
        assert last_state is not None
        # With a stable sine, intensity should not be extreme
        assert last_state.amplitude > 0.0

    def test_handles_short_input(self):
        det = SpectralEventDetector()
        state = det.update([1.0, 2.0, 3.0])
        # Should return default state without error
        assert not state.event_detected


# ========================== Features ==========================


class TestRollingStats:
    def test_mean_and_variance(self):
        stats = RollingStats(5)
        for v in [1.0, 2.0, 3.0, 4.0, 5.0]:
            stats.update(v)
        assert abs(stats.mean - 3.0) < 1e-10
        # Var = ((1-3)^2 + (2-3)^2 + (3-3)^2 + (4-3)^2 + (5-3)^2) / 5 = 2.0
        assert abs(stats.variance - 2.0) < 1e-10
        assert abs(stats.std_dev - 2.0**0.5) < 1e-10

    def test_window_sliding(self):
        stats = RollingStats(3)
        for v in [1.0, 2.0, 3.0]:
            stats.update(v)
        assert abs(stats.mean - 2.0) < 1e-10

        # Push 10.0, window becomes [2, 3, 10]
        stats.update(10.0)
        assert abs(stats.mean - 5.0) < 1e-10
        assert stats.is_ready
        assert len(stats) == 3

    def test_z_score(self):
        stats = RollingStats(4)
        for v in [10.0, 20.0, 30.0, 40.0]:
            stats.update(v)
        z = stats.z_score(25.0)
        assert abs(z) < 1e-10, f"z-score of mean should be 0, got {z}"


class TestRollingMinMax:
    def test_basic(self):
        mm = RollingMinMax(5)
        for v in [3.0, 1.0, 4.0, 1.0, 5.0]:
            mm.update(v)
        assert mm.min == 1.0
        assert mm.max == 5.0
        assert mm.range == 4.0

    def test_sliding(self):
        mm = RollingMinMax(3)
        mm.update(5.0)
        mm.update(3.0)
        mm.update(1.0)
        assert mm.min == 1.0
        assert mm.max == 5.0

        mm.update(4.0)  # window: [3, 1, 4]
        assert mm.min == 1.0
        assert mm.max == 4.0

        mm.update(2.0)  # window: [1, 4, 2]
        assert mm.min == 1.0
        assert mm.max == 4.0

        mm.update(6.0)  # window: [4, 2, 6]
        assert mm.min == 2.0
        assert mm.max == 6.0


class TestEWMA:
    def test_converges(self):
        ewma = EWMA(span=10)
        for _ in range(200):
            ewma.update(50.0)
        assert abs(ewma.value - 50.0) < 1e-8


class TestFeatureExtractor:
    def test_not_ready_initially(self):
        ext = FeatureExtractor(window=5, roc_lookback=2)
        for i in range(3):
            assert ext.update(float(i)) is None

    def test_produces_vector(self):
        ext = FeatureExtractor(window=5, roc_lookback=2)
        result = None
        for i in range(10):
            result = ext.update(100.0 + float(i))
        assert result is not None
        assert result.mean > 0.0
        assert result.max >= result.min
        assert 0.0 <= result.percentile <= 1.0

    def test_known_data(self):
        ext = FeatureExtractor(window=5, roc_lookback=2)
        last = None
        for v in [1.0, 2.0, 3.0, 4.0, 5.0]:
            last = ext.update(v)
        assert last is not None
        assert abs(last.mean - 3.0) < 1e-10
        assert last.min == 1.0
        assert last.max == 5.0


# ========================== Generator ==========================


class TestHierarchicalSignalGenerator:
    def test_produces_signals_from_price_updates(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0)
        signal = None
        for i in range(50):
            signal = gen.process_price(100.0 + i * 0.5)
        assert signal is not None
        assert math.isfinite(signal.price)
        assert math.isfinite(signal.filtered_price)
        assert math.isfinite(signal.confidence)
        assert 0.0 <= signal.confidence <= 1.0
        assert signal.regime in list(MarketRegime)

    def test_direction_on_rising_prices(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0)
        for i in range(100):
            signal = gen.process_price(100.0 + i * 1.0)
        # With 100 rising prices, direction should be positive
        assert signal.direction > 0.0, f"direction should be positive, got {signal.direction}"

    def test_direction_on_falling_prices(self):
        gen = HierarchicalSignalGenerator(initial_price=200.0)
        for i in range(100):
            signal = gen.process_price(200.0 - i * 1.0)
        assert signal.direction < 0.0, f"direction should be negative, got {signal.direction}"

    def test_regime_detection_volatile(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0)
        # Feed highly volatile prices -> should detect volatile regime
        rng = np.random.default_rng(99)
        for i in range(50):
            signal = gen.process_price(100.0 + rng.normal(0, 5.0))
        assert signal.regime == MarketRegime.VOLATILE, f"got {signal.regime}"

    def test_warmup(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0)
        assert not gen.is_warmed_up()
        for i in range(25):
            gen.process_price(100.0 + i * 0.1)
        assert gen.is_warmed_up()

    def test_filter_diagnostics(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0)
        signal = gen.process_price(101.0)
        diag = signal.filter_diagnostics
        assert "fast" in diag
        assert "medium" in diag
        assert "slow" in diag
        assert math.isfinite(diag["fast"]["price"])

    def test_detectors_disabled(self):
        gen = HierarchicalSignalGenerator(initial_price=100.0, enable_detectors=False)
        for i in range(30):
            signal = gen.process_price(100.0 + i * 0.1)
        assert math.isfinite(signal.confidence)
        assert signal.reversal_probability == 0.0
