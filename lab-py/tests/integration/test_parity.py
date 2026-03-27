"""Signal parity test: verifies Python Lab produces signals compatible
with the Rust Engine's expectations.

This does NOT require the Rust Lab running. It verifies the Python Lab's
signal output format matches what the Rust Engine expects from Redis.

The Rust Engine consumes signals from `stream:approved-signals` and expects
each message to have these fields:
  - direction: "long" | "short" | "neutral"
  - confidence: float in [0.0, 1.0]
  - factor_name: str
  - token_mint: str
  - timestamp: float (unix epoch seconds)
  - role: "primary" | "confirmation" | "filter" | "observer"

Composed signals (from the Composer) must have:
  - id: str
  - token_mint: str
  - direction: "long" | "short"
  - confidence: float in [0.0, 1.0]
  - factors: list[str]
  - timestamp: float

Run with: pytest tests/integration/test_parity.py -v
"""

from __future__ import annotations

import json
import time
from dataclasses import asdict

import pytest

from kokoro_lab.config import LabConfig
from kokoro_lab.factors.base import AlphaSignal, Direction, FactorRole
from kokoro_lab.factors.composer import Composer, CompositionConfig, FactorConfig
from kokoro_lab.factors.price_trend import PriceTrendFactor
from kokoro_lab.state import ComposedSignal, LabState
from kokoro_lab.streams.pipeline import run_pipeline


# Expected fields the Rust Engine reads from a signal
REQUIRED_SIGNAL_FIELDS = {
    "factor_name",
    "token_mint",
    "direction",
    "confidence",
    "role",
    "timestamp",
}

# Expected fields in a composed signal
REQUIRED_COMPOSED_FIELDS = {
    "id",
    "token_mint",
    "direction",
    "confidence",
    "factors",
    "timestamp",
}

VALID_DIRECTIONS = {"long", "short", "neutral"}
VALID_ROLES = {"primary", "confirmation", "filter", "observer"}


def signal_to_dict(signal: AlphaSignal) -> dict:
    """Convert an AlphaSignal to the dict format expected by Redis/Engine."""
    return {
        "factor_name": signal.factor_name,
        "token_mint": signal.token_mint,
        "direction": signal.direction.value,
        "confidence": signal.confidence,
        "role": signal.role.value,
        "timestamp": signal.timestamp,
    }


def composed_to_dict(composed: ComposedSignal) -> dict:
    """Convert a ComposedSignal to the dict format expected by Redis/Engine."""
    return {
        "id": composed.id,
        "token_mint": composed.token_mint,
        "direction": composed.direction,
        "confidence": composed.confidence,
        "factors": composed.factors,
        "timestamp": composed.timestamp,
    }


class TestSignalParity:
    """Verify Python Lab signals have all fields the Rust Engine needs."""

    def test_signal_format_matches_engine_expectations(self):
        """AlphaSignal must contain all fields the Engine consumes."""
        signal = AlphaSignal(
            factor_name="price-trend",
            token_mint="SOL",
            direction=Direction.LONG,
            confidence=0.85,
            role=FactorRole.PRIMARY,
            timestamp=time.time(),
        )

        d = signal_to_dict(signal)

        # All required fields present
        missing = REQUIRED_SIGNAL_FIELDS - set(d.keys())
        assert not missing, f"Missing fields: {missing}"

        # Direction is a valid string
        assert d["direction"] in VALID_DIRECTIONS, f"Invalid direction: {d['direction']}"

        # Role is a valid string
        assert d["role"] in VALID_ROLES, f"Invalid role: {d['role']}"

        # Confidence in range
        assert 0.0 <= d["confidence"] <= 1.0, f"Confidence out of range: {d['confidence']}"

        # Timestamp is a positive number
        assert d["timestamp"] > 0, f"Invalid timestamp: {d['timestamp']}"

    def test_all_direction_values_valid(self):
        """Every Direction enum member must serialize to an Engine-expected string."""
        for d in Direction:
            assert d.value in VALID_DIRECTIONS, f"Direction.{d.name} = '{d.value}' not valid"

    def test_all_role_values_valid(self):
        """Every FactorRole enum member must serialize to an Engine-expected string."""
        for r in FactorRole:
            assert r.value in VALID_ROLES, f"FactorRole.{r.name} = '{r.value}' not valid"

    def test_signal_json_serializable(self):
        """Signals must be JSON-serializable for Redis publishing."""
        signal = AlphaSignal(
            factor_name="order-flow",
            token_mint="BONK",
            direction=Direction.SHORT,
            confidence=0.65,
            role=FactorRole.CONFIRMATION,
            timestamp=time.time(),
        )
        d = signal_to_dict(signal)
        serialized = json.dumps(d)
        recovered = json.loads(serialized)
        assert recovered["factor_name"] == "order-flow"
        assert recovered["direction"] == "short"
        assert recovered["role"] == "confirmation"


class TestComposedSignalParity:
    """Verify composed signals match the Engine's expected format."""

    def test_composed_signal_format(self):
        """ComposedSignal must contain all fields the Engine reads."""
        composed = ComposedSignal(
            id="SOL:long:1700000000",
            token_mint="SOL",
            direction="long",
            confidence=0.82,
            factors=["price-trend", "order-flow"],
            timestamp=time.time(),
        )

        d = composed_to_dict(composed)

        missing = REQUIRED_COMPOSED_FIELDS - set(d.keys())
        assert not missing, f"Missing fields: {missing}"

        assert d["direction"] in VALID_DIRECTIONS
        assert 0.0 <= d["confidence"] <= 1.0
        assert isinstance(d["factors"], list)
        assert len(d["factors"]) > 0
        assert d["timestamp"] > 0

    def test_composed_signal_json_serializable(self):
        """Composed signals must survive JSON round-trip for Redis."""
        composed = ComposedSignal(
            id="BONK:short:1700000001",
            token_mint="BONK",
            direction="short",
            confidence=0.55,
            factors=["depth-quality"],
            timestamp=time.time(),
        )
        d = composed_to_dict(composed)
        serialized = json.dumps(d)
        recovered = json.loads(serialized)
        assert recovered["id"] == "BONK:short:1700000001"
        assert recovered["direction"] == "short"
        assert isinstance(recovered["factors"], list)

    def test_composed_signal_id_format(self):
        """Composed signal IDs follow the token:direction:timestamp pattern."""
        composed = ComposedSignal(
            id="SOL:long:1700000000",
            token_mint="SOL",
            direction="long",
            confidence=0.7,
            factors=["price-trend"],
            timestamp=1700000000.0,
        )
        parts = composed.id.split(":")
        assert len(parts) == 3, f"ID should be token:direction:timestamp, got {composed.id}"
        assert parts[0] == composed.token_mint
        assert parts[1] in VALID_DIRECTIONS


class TestComposerOutputParity:
    """Verify the Composer produces signals compatible with Engine expectations."""

    def _make_composer(self) -> Composer:
        return Composer(
            factor_configs=[
                FactorConfig(name="price-trend", role=FactorRole.PRIMARY, weight=1.0),
                FactorConfig(name="order-flow", role=FactorRole.CONFIRMATION, weight=0.5),
                FactorConfig(name="depth-quality", role=FactorRole.FILTER, weight=1.0),
            ],
            composition_config=CompositionConfig(require_primary=True),
        )

    def test_composer_output_has_required_fields(self):
        """Composer.compose() output matches Engine expectations."""
        composer = self._make_composer()
        signals = [
            AlphaSignal(
                factor_name="price-trend",
                token_mint="SOL",
                direction=Direction.LONG,
                confidence=0.8,
                role=FactorRole.PRIMARY,
                timestamp=time.time(),
            ),
        ]

        composed, observers = composer.compose("SOL", signals)
        assert composed is not None

        # The Composer's ComposedSignal uses Direction enum
        assert composed.direction in (Direction.LONG, Direction.SHORT)
        assert composed.direction.value in VALID_DIRECTIONS
        assert 0.0 <= composed.confidence <= 1.0
        assert len(composed.contributing_factors) > 0

    def test_composer_no_primary_returns_none(self):
        """Without primary signals, Composer returns None (Engine should not receive it)."""
        composer = self._make_composer()
        signals = [
            AlphaSignal(
                factor_name="order-flow",
                token_mint="SOL",
                direction=Direction.LONG,
                confidence=0.9,
                role=FactorRole.CONFIRMATION,
                timestamp=time.time(),
            ),
        ]
        composed, _ = composer.compose("SOL", signals)
        assert composed is None

    def test_composer_confirmation_boosts_confidence(self):
        """Confirmation signals should boost primary confidence (bounded by cap)."""
        composer = self._make_composer()
        primary = AlphaSignal(
            factor_name="price-trend",
            token_mint="SOL",
            direction=Direction.LONG,
            confidence=0.6,
            role=FactorRole.PRIMARY,
            timestamp=time.time(),
        )
        confirmation = AlphaSignal(
            factor_name="order-flow",
            token_mint="SOL",
            direction=Direction.LONG,
            confidence=0.9,
            role=FactorRole.CONFIRMATION,
            timestamp=time.time(),
        )

        composed_without, _ = composer.compose("SOL", [primary])
        composed_with, _ = composer.compose("SOL", [primary, confirmation])

        assert composed_without is not None
        assert composed_with is not None
        assert composed_with.confidence >= composed_without.confidence


class TestPipelineToEngineParity:
    """Verify the full pipeline produces Engine-compatible output."""

    @pytest.mark.asyncio
    async def test_pipeline_pending_signals_have_correct_format(self):
        """Pending signals from the pipeline must match Engine expectations."""
        config = LabConfig(min_confidence=0.1)
        state = LabState(config=config)

        # Set up strategy with primary factor
        state.strategy_config = {
            "factors": [
                {"name": "price-trend", "enabled": True, "role": "primary", "weight": 1.0},
            ],
            "composition": {"require_primary": True, "amplification_cap": 1.2},
        }
        state.factors.register(PriceTrendFactor(ema_period=5, threshold_pct=0.01))

        # Feed rising prices to generate a signal
        for i in range(30):
            await run_pipeline(state, {
                "input_type": "price_update",
                "token_mint": "SOL",
                "timestamp": time.time() + i,
                "price": 100.0 + i * 2.0,
            })

        # If any pending signals were produced, verify their format
        for sig_id, sig in state.pending_signals.items():
            d = composed_to_dict(sig)
            missing = REQUIRED_COMPOSED_FIELDS - set(d.keys())
            assert not missing, f"Pending signal {sig_id} missing: {missing}"
            assert d["direction"] in VALID_DIRECTIONS
            assert 0.0 <= d["confidence"] <= 1.0

    @pytest.mark.asyncio
    async def test_pipeline_signals_have_correct_format(self):
        """Raw signals stored by the pipeline must match Engine expectations."""
        config = LabConfig(min_confidence=0.1)
        state = LabState(config=config)
        state.factors.register(PriceTrendFactor(ema_period=5, threshold_pct=0.01))

        for i in range(30):
            await run_pipeline(state, {
                "input_type": "price_update",
                "token_mint": "SOL",
                "timestamp": time.time() + i,
                "price": 100.0 + i * 2.0,
            })

        for key, signal in state.signals.items():
            d = signal_to_dict(signal)
            missing = REQUIRED_SIGNAL_FIELDS - set(d.keys())
            assert not missing, f"Signal {key} missing: {missing}"
            assert d["direction"] in VALID_DIRECTIONS
            assert d["role"] in VALID_ROLES
            assert 0.0 <= d["confidence"] <= 1.0
