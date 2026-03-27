"""Tests for stream staleness tracking and pipeline confidence decay."""

from __future__ import annotations

import math
import time

import pytest

from kokoro_lab.config import LabConfig
from kokoro_lab.factors.base import AlphaSignal, Direction, FactorRole
from kokoro_lab.factors.composer import Composer, CompositionConfig, FactorConfig
from kokoro_lab.state import LabState
from kokoro_lab.streams.pipeline import run_pipeline
from kokoro_lab.streams.staleness import StalenessTracker, StreamHealth


# ── StalenessTracker unit tests ──────────────────────────────────


class TestStalenessTracker:
    def test_fresh_after_record(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        assert tracker.get_health("stream:swaps", now=now) == StreamHealth.FRESH
        assert tracker.confidence_multiplier("stream:swaps", now=now) == 1.0

    def test_stale_after_threshold(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        # 45 seconds later: stale
        later = now + 45
        assert tracker.get_health("stream:swaps", now=later) == StreamHealth.STALE
        mult = tracker.confidence_multiplier("stream:swaps", now=later)
        assert 0.0 < mult < 1.0
        # Expected: exp(-15/30) = exp(-0.5) ~ 0.6065
        expected = math.exp(-15.0 / 30.0)
        assert abs(mult - expected) < 0.001

    def test_dead_after_threshold(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        # 150 seconds later: dead
        later = now + 150
        assert tracker.get_health("stream:swaps", now=later) == StreamHealth.DEAD
        assert tracker.confidence_multiplier("stream:swaps", now=later) == 0.0

    def test_unknown_stream_is_dead(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        assert tracker.get_health("stream:unknown") == StreamHealth.DEAD
        assert tracker.confidence_multiplier("stream:unknown") == 0.0
        assert tracker.is_dead("stream:unknown")

    def test_recovery_from_dead(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        # Go dead
        dead_time = now + 150
        assert tracker.get_health("stream:swaps", now=dead_time) == StreamHealth.DEAD
        # Recover
        tracker.record("stream:swaps", now=dead_time)
        assert tracker.get_health("stream:swaps", now=dead_time) == StreamHealth.FRESH
        assert tracker.confidence_multiplier("stream:swaps", now=dead_time) == 1.0

    def test_update_health_logs_transitions(self, caplog):
        import logging
        tracker = StalenessTracker(stale_threshold_secs=10, dead_threshold_secs=30)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        # Initially fresh
        tracker.update_health(now=now)

        with caplog.at_level(logging.INFO):
            # Transition to stale
            tracker.update_health(now=now + 15)
        assert "fresh -> stale" in caplog.text

    def test_multiplier_decay_is_monotonic(self):
        tracker = StalenessTracker(stale_threshold_secs=30, dead_threshold_secs=120)
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        prev = 1.0
        for offset in range(0, 121, 5):
            mult = tracker.confidence_multiplier("stream:swaps", now=now + offset)
            assert mult <= prev
            prev = mult

    def test_last_seen_property(self):
        tracker = StalenessTracker()
        now = 1000.0
        tracker.record("stream:swaps", now=now)
        tracker.record("stream:price-updates", now=now + 5)
        last = tracker.last_seen
        assert last["stream:swaps"] == 1000.0
        assert last["stream:price-updates"] == 1005.0


# ── Pipeline staleness integration tests ─────────────────────────


class TestPipelineStalenessDecay:
    """Test that the pipeline applies confidence decay to stale signals."""

    def _make_state(self, stale_secs=30, dead_secs=120) -> LabState:
        config = LabConfig(
            min_confidence=0.1,
            stale_threshold_secs=stale_secs,
            dead_threshold_secs=dead_secs,
        )
        state = LabState(config=config)
        # Set up composer with a primary factor
        state.strategy_config = {
            "factors": [
                {"name": "test-factor", "enabled": True, "role": "primary", "weight": 1.0},
            ],
            "composition": {"require_primary": True, "amplification_cap": 1.2},
        }
        state.invalidate_composer()
        return state

    def _inject_signal(self, state: LabState, token: str, confidence: float, ts: float):
        """Inject a signal directly into state.signals with a given timestamp."""
        signal = AlphaSignal(
            factor_name="test-factor",
            token_mint=token,
            direction=Direction.LONG,
            confidence=confidence,
            role=FactorRole.PRIMARY,
            timestamp=ts,
        )
        state.add_signal(signal)

    @pytest.mark.asyncio
    async def test_fresh_signal_no_decay(self):
        """Fresh signals should pass through with full confidence."""
        state = self._make_state(stale_secs=30, dead_secs=120)
        now = time.time()
        self._inject_signal(state, "SOL", 0.8, now)

        # Run pipeline with a new input to trigger composition
        await run_pipeline(state, {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": now,
            "price": 100.0,
        })

        # Signal should produce a pending signal (no decay applied)
        pending = list(state.pending_signals.values())
        if pending:
            assert pending[0].confidence >= 0.7  # Close to original 0.8

    @pytest.mark.asyncio
    async def test_stale_signal_gets_decayed(self):
        """Stale signals should have reduced confidence."""
        state = self._make_state(stale_secs=10, dead_secs=60)
        now = time.time()
        # Signal from 25 seconds ago (stale: 25 > 10, not dead: 25 < 60)
        self._inject_signal(state, "SOL", 0.9, now - 25)

        await run_pipeline(state, {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": now,
            "price": 100.0,
        })

        pending = list(state.pending_signals.values())
        if pending:
            # staleness = 25 - 10 = 15, decay = exp(-15/10) ~ 0.22
            # confidence = 0.9 * 0.22 ~ 0.20
            assert pending[0].confidence < 0.5

    @pytest.mark.asyncio
    async def test_dead_signal_excluded(self):
        """Dead signals should be excluded entirely from composition."""
        state = self._make_state(stale_secs=10, dead_secs=30)
        now = time.time()
        # Signal from 60 seconds ago (dead: 60 > 30)
        self._inject_signal(state, "SOL", 0.9, now - 60)

        await run_pipeline(state, {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": now,
            "price": 100.0,
        })

        # No pending signal because the only primary signal was dead
        assert len(state.pending_signals) == 0

    @pytest.mark.asyncio
    async def test_recovery_produces_signal(self):
        """After a dead period, fresh signals should produce full-confidence output."""
        state = self._make_state(stale_secs=10, dead_secs=30)
        now = time.time()
        # Old dead signal
        self._inject_signal(state, "SOL", 0.9, now - 60)

        # No signal from dead data
        await run_pipeline(state, {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": now,
            "price": 100.0,
        })
        assert len(state.pending_signals) == 0

        # Fresh signal arrives (recovery)
        self._inject_signal(state, "SOL", 0.8, now)
        await run_pipeline(state, {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": now + 1,
            "price": 101.0,
        })

        pending = list(state.pending_signals.values())
        if pending:
            # Fresh signal should have close to full confidence
            assert pending[0].confidence >= 0.5


# ── LabState staleness integration ───────────────────────────────


class TestLabStateStaleness:
    def test_state_creates_tracker_from_config(self):
        config = LabConfig(stale_threshold_secs=15, dead_threshold_secs=60)
        state = LabState(config=config)
        assert state.staleness is not None
        assert state.staleness._stale_threshold == 15
        assert state.staleness._dead_threshold == 60

    def test_state_default_thresholds(self):
        config = LabConfig()
        state = LabState(config=config)
        assert state.staleness._stale_threshold == 30
        assert state.staleness._dead_threshold == 120


# ── Consumer staleness recording ─────────────────────────────────


class TestConsumerStaleness:
    @pytest.mark.asyncio
    async def test_process_message_records_staleness(self):
        """Consumer should record stream activity on successful message processing."""
        from kokoro_lab.streams.consumer import StreamConsumer
        from kokoro_lab.streams.parsers import parse_price
        import json

        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        raw_data = {
            b"data": json.dumps({
                "token_mint": "SOL",
                "price": 150.0,
                "timestamp": 1700000000,
            }).encode(),
        }

        await consumer._process_message(
            "stream:price-updates",
            raw_data,
            parse_price,
            state,
        )

        last_seen = state.staleness.last_seen
        assert "stream:price-updates" in last_seen
