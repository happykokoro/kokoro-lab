"""Streaming feature extraction ported from Rust dsp-filters::features.

All features operate in O(1) per update (no full recomputation).
"""

from __future__ import annotations

import math
from collections import deque
from dataclasses import dataclass


# ---------------------------------------------------------------------------
# RollingStats — Running mean/variance/skewness in O(1)
# ---------------------------------------------------------------------------


class RollingStats:
    """Rolling statistics using sum/sum-of-squares tracking."""

    __slots__ = ("_window", "_values", "_sum", "_sum_sq")

    def __init__(self, window: int) -> None:
        assert window > 0, "window must be > 0"
        self._window = window
        self._values: deque[float] = deque()
        self._sum = 0.0
        self._sum_sq = 0.0

    def update(self, value: float) -> None:
        if len(self._values) == self._window:
            old = self._values.popleft()
            self._sum -= old
            self._sum_sq -= old * old
        self._values.append(value)
        self._sum += value
        self._sum_sq += value * value

    @property
    def mean(self) -> float:
        if not self._values:
            return 0.0
        return self._sum / len(self._values)

    @property
    def variance(self) -> float:
        n = len(self._values)
        if n < 2:
            return 0.0
        m = self.mean
        return max((self._sum_sq / n) - m * m, 0.0)

    @property
    def std_dev(self) -> float:
        return self.variance**0.5

    def z_score(self, value: float) -> float:
        sd = self.std_dev
        if sd < 1e-15:
            return 0.0
        return (value - self.mean) / sd

    @property
    def is_ready(self) -> bool:
        return len(self._values) == self._window

    def __len__(self) -> int:
        return len(self._values)


# ---------------------------------------------------------------------------
# RollingMinMax — Running min/max using monotonic deques, O(1) amortized
# ---------------------------------------------------------------------------


class RollingMinMax:
    """Rolling min/max tracker using monotonic deques."""

    __slots__ = ("_window", "_values", "_min_dq", "_max_dq", "_index")

    def __init__(self, window: int) -> None:
        assert window > 0, "window must be > 0"
        self._window = window
        self._values: deque[float] = deque()
        self._min_dq: deque[tuple[int, float]] = deque()
        self._max_dq: deque[tuple[int, float]] = deque()
        self._index = 0

    def update(self, value: float) -> None:
        expire_before = self._index - self._window + 1 if self._index >= self._window else 0

        # Expire old entries
        while self._min_dq and self._min_dq[0][0] < expire_before:
            self._min_dq.popleft()
        while self._max_dq and self._max_dq[0][0] < expire_before:
            self._max_dq.popleft()

        # Maintain monotonic increasing for min
        while self._min_dq and self._min_dq[-1][1] >= value:
            self._min_dq.pop()
        self._min_dq.append((self._index, value))

        # Maintain monotonic decreasing for max
        while self._max_dq and self._max_dq[-1][1] <= value:
            self._max_dq.pop()
        self._max_dq.append((self._index, value))

        if len(self._values) == self._window:
            self._values.popleft()
        self._values.append(value)
        self._index += 1

    @property
    def min(self) -> float | None:
        return self._min_dq[0][1] if self._min_dq else None

    @property
    def max(self) -> float | None:
        return self._max_dq[0][1] if self._max_dq else None

    @property
    def range(self) -> float | None:
        mx, mn = self.max, self.min
        if mx is not None and mn is not None:
            return mx - mn
        return None

    @property
    def percentile(self) -> float | None:
        if not self._values:
            return None
        current = self._values[-1]
        mn = self.min
        mx = self.max
        if mn is None or mx is None:
            return None
        r = mx - mn
        if r < 1e-15:
            return 0.5
        return (current - mn) / r


# ---------------------------------------------------------------------------
# EWMA — Exponentially Weighted Moving Average (streaming)
# ---------------------------------------------------------------------------


class EWMA:
    """Exponentially weighted moving average with bias correction."""

    __slots__ = ("_alpha", "_value", "_initialized")

    def __init__(self, span: int = 10) -> None:
        self._alpha = 2.0 / (max(span, 1) + 1.0)
        self._value = 0.0
        self._initialized = False

    def update(self, value: float) -> float:
        if not self._initialized:
            self._value = value
            self._initialized = True
        else:
            self._value = self._alpha * value + (1.0 - self._alpha) * self._value
        return self._value

    @property
    def value(self) -> float:
        return self._value


# ---------------------------------------------------------------------------
# FeatureExtractor — Combines all features for a token
# ---------------------------------------------------------------------------


@dataclass
class FeatureVector:
    mean: float = 0.0
    std_dev: float = 0.0
    z_score: float = 0.0
    min: float = 0.0
    max: float = 0.0
    range: float = 0.0
    percentile: float = 0.5
    roc: float = 0.0
    log_return: float = 0.0


class FeatureExtractor:
    """Composite feature extractor — combines RollingStats, RollingMinMax, and rate-of-change
    into a single update call.
    """

    def __init__(self, window: int = 20, roc_lookback: int = 5) -> None:
        self._stats = RollingStats(window)
        self._minmax = RollingMinMax(window)
        self._roc_lookback = roc_lookback
        self._roc_values: deque[float] = deque(maxlen=roc_lookback + 1)
        self._window = window

    def update(self, value: float) -> FeatureVector | None:
        self._stats.update(value)
        self._minmax.update(value)
        self._roc_values.append(value)

        if not self._stats.is_ready or len(self._roc_values) < self._roc_lookback + 1:
            return None

        past = self._roc_values[0]
        roc = (value - past) / past if abs(past) > 1e-15 else 0.0
        log_ret = math.log(value / past) if past > 0 and value > 0 else 0.0

        return FeatureVector(
            mean=self._stats.mean,
            std_dev=self._stats.std_dev,
            z_score=self._stats.z_score(value),
            min=self._minmax.min or 0.0,
            max=self._minmax.max or 0.0,
            range=self._minmax.range or 0.0,
            percentile=self._minmax.percentile or 0.5,
            roc=roc,
            log_return=log_ret,
        )

    @property
    def is_ready(self) -> bool:
        return self._stats.is_ready and len(self._roc_values) >= self._roc_lookback + 1
