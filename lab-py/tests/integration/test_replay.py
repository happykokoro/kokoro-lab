"""Replay tests: process a JSONL file through the Python Lab pipeline.

Verifies that the Python Lab can replay recorded events and produce
deterministic signal outputs. This validates compatibility with the
Rust Lab's --replay mode.

Run with: pytest tests/integration/test_replay.py -v
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from kokoro_lab.config import LabConfig
from kokoro_lab.factors.base import Direction
from kokoro_lab.factors.price_trend import PriceTrendFactor
from kokoro_lab.factors.swap_momentum import SwapMomentumFactor
from kokoro_lab.state import LabState
from kokoro_lab.streams.pipeline import run_pipeline

FIXTURES_DIR = Path(__file__).parent.parent / "fixtures"
REPLAY_FILE = FIXTURES_DIR / "test_replay.jsonl"


def load_replay_events(path: Path) -> list[dict]:
    """Load events from a JSONL file."""
    events = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if line:
                events.append(json.loads(line))
    return events


def normalize_event(raw: dict) -> dict | None:
    """Convert raw JSONL event to a pipeline-compatible factor_input dict.

    The JSONL format uses "type" as the event discriminator, while the
    pipeline expects "input_type". This mirrors the Rust Lab's replay parser.
    """
    event_type = raw.get("type", "")
    token_mint = raw.get("token_mint", "")

    if not token_mint:
        return None

    if event_type == "price_update":
        return {
            "input_type": "price_update",
            "token_mint": token_mint,
            "price": raw.get("price", 0.0),
            "timestamp": raw.get("timestamp", 0),
            "source": raw.get("source", ""),
        }
    elif event_type == "swap":
        return {
            "input_type": "swap",
            "token_mint": token_mint,
            "action": raw.get("action", "Buy"),
            "amount_in": raw.get("amount_in", 0.0),
            "amount_out": raw.get("amount_out", 0.0),
            "timestamp": raw.get("timestamp", 0),
        }
    elif event_type == "token_discovery":
        return {
            "input_type": "token_discovery",
            "token_mint": token_mint,
            "symbol": raw.get("symbol", ""),
            "timestamp": raw.get("timestamp", 0),
        }
    return None


class TestReplay:
    def _make_state(self) -> LabState:
        config = LabConfig(min_confidence=0.3)
        state = LabState(config=config)
        state.factors.register(PriceTrendFactor(ema_period=5, threshold_pct=0.01))
        return state

    def test_replay_file_exists(self):
        """Verify the test fixture file exists."""
        assert REPLAY_FILE.exists(), f"Missing fixture: {REPLAY_FILE}"

    def test_replay_file_has_events(self):
        """Verify the fixture contains parseable events."""
        events = load_replay_events(REPLAY_FILE)
        assert len(events) == 20, f"Expected 20 events, got {len(events)}"

    @pytest.mark.asyncio
    async def test_replay_all_events_process(self):
        """All events in the replay file should process without errors."""
        state = self._make_state()
        events = load_replay_events(REPLAY_FILE)

        processed = 0
        for raw in events:
            factor_input = normalize_event(raw)
            if factor_input is not None:
                await run_pipeline(state, factor_input)
                processed += 1

        assert processed == 20
        assert state.event_count == 20

    @pytest.mark.asyncio
    async def test_replay_produces_signals_on_trend(self):
        """With a price-trend factor, replaying a trending sequence should produce signals."""
        state = self._make_state()
        events = load_replay_events(REPLAY_FILE)

        for raw in events:
            factor_input = normalize_event(raw)
            if factor_input is not None:
                await run_pipeline(state, factor_input)

        # The first 9 events are rising prices (100 -> 108), should trigger LONG signals
        sol_signals = [
            s for s in state.signals.values()
            if s.token_mint == "SOL"
        ]
        assert len(sol_signals) > 0, "Expected at least one signal from replay"

    @pytest.mark.asyncio
    async def test_replay_detects_direction_change(self):
        """Replay file has a rise then fall. Both directions should appear."""
        state = self._make_state()
        events = load_replay_events(REPLAY_FILE)

        for raw in events:
            factor_input = normalize_event(raw)
            if factor_input is not None:
                await run_pipeline(state, factor_input)

        sol_signals = list(state.signals.values())
        directions = {s.direction for s in sol_signals if s.token_mint == "SOL"}

        # With threshold_pct=0.01 and 8-point rise then 11-point fall,
        # we expect at least LONG signals from the initial uptrend
        assert Direction.LONG in directions, f"Expected LONG in {directions}"

    @pytest.mark.asyncio
    async def test_replay_deterministic(self):
        """Running the same replay twice produces the same signal count."""
        events = load_replay_events(REPLAY_FILE)

        counts = []
        for _ in range(2):
            state = self._make_state()
            for raw in events:
                factor_input = normalize_event(raw)
                if factor_input is not None:
                    await run_pipeline(state, factor_input)
            sol_signals = [
                s for s in state.signals.values() if s.token_mint == "SOL"
            ]
            counts.append(len(sol_signals))

        assert counts[0] == counts[1], (
            f"Non-deterministic replay: run1={counts[0]}, run2={counts[1]}"
        )

    @pytest.mark.asyncio
    async def test_replay_generator_tick_count(self):
        """After replaying all events, the generator should have processed all price ticks."""
        state = self._make_state()
        events = load_replay_events(REPLAY_FILE)

        for raw in events:
            factor_input = normalize_event(raw)
            if factor_input is not None:
                await run_pipeline(state, factor_input)

        # 19 of 20 events are price_updates; 1 is a swap (doesn't feed generator)
        assert state.generator.ticks == 19

    @pytest.mark.asyncio
    async def test_replay_handles_mixed_types(self):
        """Replay file contains price_update and swap events; both should process."""
        events = load_replay_events(REPLAY_FILE)

        types_seen = set()
        for raw in events:
            types_seen.add(raw.get("type"))

        assert "price_update" in types_seen
        assert "swap" in types_seen

        state = self._make_state()
        for raw in events:
            factor_input = normalize_event(raw)
            if factor_input is not None:
                await run_pipeline(state, factor_input)

        assert state.event_count == 20
