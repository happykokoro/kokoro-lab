"""Stream staleness tracker — detects fresh/stale/dead data per Redis stream.

Tracks last_seen_timestamp per stream and provides confidence decay multipliers
for the factor pipeline when data goes stale or dead.
"""

from __future__ import annotations

import logging
import math
import time
from enum import Enum

logger = logging.getLogger(__name__)


class StreamHealth(Enum):
    FRESH = "fresh"
    STALE = "stale"
    DEAD = "dead"


class StalenessTracker:
    """Track per-stream staleness and compute confidence decay."""

    def __init__(self, stale_threshold_secs: int = 30, dead_threshold_secs: int = 120) -> None:
        self._stale_threshold = stale_threshold_secs
        self._dead_threshold = dead_threshold_secs
        self._last_seen: dict[str, float] = {}
        self._health: dict[str, StreamHealth] = {}

    @property
    def last_seen(self) -> dict[str, float]:
        return dict(self._last_seen)

    def record(self, stream: str, now: float | None = None) -> None:
        """Record a message arrival for the given stream."""
        now = now or time.time()
        prev_health = self._health.get(stream)
        self._last_seen[stream] = now
        new_health = StreamHealth.FRESH
        self._health[stream] = new_health

        if prev_health is not None and prev_health != StreamHealth.FRESH:
            logger.info(
                "Stream %s recovered: %s -> fresh (was absent %.1fs)",
                stream,
                prev_health.value,
                now - self._last_seen.get(stream, now),
            )

    def get_health(self, stream: str, now: float | None = None) -> StreamHealth:
        """Return the current health status of a stream."""
        now = now or time.time()
        last = self._last_seen.get(stream)
        if last is None:
            return StreamHealth.DEAD

        age = now - last
        if age > self._dead_threshold:
            return StreamHealth.DEAD
        if age > self._stale_threshold:
            return StreamHealth.STALE
        return StreamHealth.FRESH

    def update_health(self, now: float | None = None) -> None:
        """Re-evaluate health for all tracked streams, logging transitions."""
        now = now or time.time()
        for stream in list(self._last_seen.keys()):
            new_health = self.get_health(stream, now)
            prev = self._health.get(stream, StreamHealth.FRESH)
            if new_health != prev:
                age = now - self._last_seen[stream]
                logger.info(
                    "Stream %s: %s -> %s (age=%.1fs)",
                    stream,
                    prev.value,
                    new_health.value,
                    age,
                )
                self._health[stream] = new_health

    def confidence_multiplier(self, stream: str, now: float | None = None) -> float:
        """Return a confidence multiplier in [0, 1] based on stream staleness.

        - Fresh: 1.0
        - Stale: exponential decay  confidence *= exp(-staleness / half_life)
          where half_life = stale_threshold
        - Dead: 0.0 (exclude factor entirely)
        """
        now = now or time.time()
        last = self._last_seen.get(stream)
        if last is None:
            return 0.0

        age = now - last
        if age <= self._stale_threshold:
            return 1.0
        if age > self._dead_threshold:
            return 0.0

        # Stale zone: exponential decay with half_life = stale_threshold
        staleness = age - self._stale_threshold
        half_life = float(self._stale_threshold)
        return math.exp(-staleness / half_life)

    def is_dead(self, stream: str, now: float | None = None) -> bool:
        return self.get_health(stream, now) == StreamHealth.DEAD
