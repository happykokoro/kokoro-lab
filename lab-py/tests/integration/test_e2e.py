"""End-to-end integration tests for Python Lab.

These tests require Redis running locally. Skip if Redis unavailable.
Run with: pytest tests/integration/ -v --redis-url redis://localhost:6379
"""

from __future__ import annotations

import asyncio
import json
import time
import uuid

import pytest
from httpx import ASGITransport, AsyncClient

from kokoro_lab.app import create_app
from kokoro_lab.config import LabConfig
from kokoro_lab.factors.base import AlphaSignal, Direction, FactorRole
from kokoro_lab.factors.price_trend import PriceTrendFactor
from kokoro_lab.state import (
    BacktestJob,
    ComposedSignal,
    ExecutionHistoryEntry,
    LabState,
    Position,
    PositionStatus,
)
from kokoro_lab.streams.parsers import parse_price, parse_swap
from kokoro_lab.streams.pipeline import run_pipeline


# ---------------------------------------------------------------------------
# Fixtures
# ---------------------------------------------------------------------------


@pytest.fixture
def lab_config(redis_url: str) -> LabConfig:
    return LabConfig(redis_url=redis_url, min_confidence=0.3)


@pytest.fixture
def app(lab_config):
    return create_app(lab_config)


@pytest.fixture
def lab_state(app) -> LabState:
    return app.state.lab_state


@pytest.fixture
async def client(app):
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


# ---------------------------------------------------------------------------
# Test 1: Verify all API endpoints return 200
# ---------------------------------------------------------------------------


class TestAPIEndpoints:
    ENDPOINTS = [
        "/health",
        "/api/mode",
        "/api/signals",
        "/api/pending-signals",
        "/api/positions",
        "/api/positions/summary",
        "/api/positions/history",
        "/api/factors",
        "/api/predictions",
        "/api/predictions/results",
        "/api/strategy",
        "/api/execution/config",
        "/api/execution/history",
        "/api/diagnostics/filter-state",
        "/api/diagnostics/confidence",
        "/api/diagnostics/predictions",
        "/api/diagnostics/convergence-history",
        "/api/price-history",
        "/api/equity-curve",
        "/api/backtest/scenarios",
        "/api/metrics",
    ]

    @pytest.mark.asyncio
    @pytest.mark.parametrize("endpoint", ENDPOINTS)
    async def test_endpoint_returns_200(self, client, endpoint):
        r = await client.get(endpoint)
        assert r.status_code == 200, f"{endpoint} returned {r.status_code}: {r.text}"

    @pytest.mark.asyncio
    async def test_strategy_reload_post(self, client):
        r = await client.post("/api/strategy/reload")
        assert r.status_code == 200

    @pytest.mark.asyncio
    async def test_backtest_submit_post(self, client):
        r = await client.post(
            "/api/backtest/submit",
            json={"scenario": "crash", "steps": 50, "token_mint": "SOL"},
        )
        assert r.status_code == 200
        data = r.json()
        assert "job_id" in data


# ---------------------------------------------------------------------------
# Test 2: Publish swap event, verify Lab processes it
# ---------------------------------------------------------------------------


class TestSwapProcessing:
    @pytest.mark.asyncio
    async def test_publish_swap_to_redis(self, redis_client, lab_state):
        """Publish a swap event to stream:swaps, verify pipeline processes it."""
        swap_data = {
            "signature": f"sig-{uuid.uuid4().hex[:8]}",
            "wallet": "wallet1",
            "action": "Buy",
            "token_in": {"mint": "SOL", "symbol": "SOL", "decimals": 9},
            "token_out": {"mint": "BONK", "symbol": "BONK", "decimals": 5},
            "amount_in": 1.0,
            "amount_out": 100000.0,
            "timestamp": int(time.time()),
            "dex": "Jupiter",
        }

        # Publish to Redis stream
        await redis_client.xadd(
            "stream:swaps", {"data": json.dumps(swap_data)}
        )

        # Verify the parser can handle this data
        parsed = parse_swap(swap_data)
        assert parsed is not None
        assert parsed["input_type"] == "swap"
        assert parsed["token_mint"] == "BONK"

        # Run through pipeline directly
        initial_count = lab_state.event_count
        await run_pipeline(lab_state, parsed)
        assert lab_state.event_count > initial_count

    @pytest.mark.asyncio
    async def test_swap_roundtrip_through_redis(self, redis_client_bytes):
        """Verify swap data survives Redis serialization roundtrip."""
        swap_data = {
            "action": "Sell",
            "token_in": {"mint": "BONK", "symbol": "BONK", "decimals": 5},
            "token_out": {"mint": "SOL", "symbol": "SOL", "decimals": 9},
            "amount_in": 50000.0,
            "amount_out": 0.5,
            "timestamp": int(time.time()),
        }

        msg_id = await redis_client_bytes.xadd(
            "stream:swaps", {"data": json.dumps(swap_data).encode()}
        )
        assert msg_id is not None

        # Read it back
        messages = await redis_client_bytes.xrange("stream:swaps", msg_id, msg_id)
        assert len(messages) == 1
        raw_data = messages[0][1]
        recovered = json.loads(raw_data[b"data"])
        assert recovered["action"] == "Sell"
        assert recovered["token_in"]["mint"] == "BONK"

        # Clean up
        await redis_client_bytes.xdel("stream:swaps", msg_id)


# ---------------------------------------------------------------------------
# Test 3: Publish price update, verify signal generator produces output
# ---------------------------------------------------------------------------


class TestPriceSignalGeneration:
    @pytest.mark.asyncio
    async def test_price_update_feeds_generator(self, redis_client, lab_state):
        """Publish price updates, verify the signal generator runs."""
        for i in range(30):
            price_data = {
                "token_mint": "SOL",
                "price": 100.0 + i * 0.5,
                "timestamp": int(time.time()) + i,
                "source": "jupiter",
            }
            parsed = parse_price(price_data)
            assert parsed is not None
            await run_pipeline(lab_state, parsed)

        # Generator should have processed prices
        gen = lab_state.generator
        assert gen.is_warmed_up()

    @pytest.mark.asyncio
    async def test_price_via_redis_stream(self, redis_client):
        """Verify price data can be published to stream:price-updates."""
        price_data = {
            "token_mint": "SOL",
            "price": 155.50,
            "timestamp": int(time.time()),
            "source": "jupiter",
            "depth_score": 0.85,
        }
        msg_id = await redis_client.xadd(
            "stream:price-updates", {"data": json.dumps(price_data)}
        )
        assert msg_id is not None

        # Verify it parses correctly
        parsed = parse_price(price_data)
        assert parsed["input_type"] == "price_update"
        assert parsed["price"] == 155.50

        # Clean up
        await redis_client.xdel("stream:price-updates", msg_id)


# ---------------------------------------------------------------------------
# Test 4: Verify signal stored in state and accessible via /api/signals
# ---------------------------------------------------------------------------


class TestSignalStorage:
    @pytest.mark.asyncio
    async def test_signal_stored_and_api_accessible(self, client, lab_state):
        """Add a signal to state, verify /api/signals returns it."""
        sig = AlphaSignal(
            factor_name="price-trend",
            token_mint="SOL",
            direction=Direction.LONG,
            confidence=0.8,
            role=FactorRole.PRIMARY,
            timestamp=time.time(),
        )
        lab_state.add_signal(sig)

        r = await client.get("/api/signals")
        assert r.status_code == 200
        data = r.json()
        assert data["count"] >= 1
        found = any(s["factor_name"] == "price-trend" for s in data["signals"])
        assert found, "price-trend signal not found in /api/signals"

    @pytest.mark.asyncio
    async def test_pipeline_produces_signals_with_factor(self, lab_state):
        """Register a factor, feed data, verify signals are stored."""
        factor = PriceTrendFactor(ema_period=5, threshold_pct=0.01)
        lab_state.factors.register(factor)

        # Feed rising prices to trigger a LONG signal
        for i in range(20):
            await run_pipeline(lab_state, {
                "input_type": "price_update",
                "token_mint": "TEST_TOKEN",
                "timestamp": time.time() + i,
                "price": 100.0 + i * 2.0,
            })

        # Check that at least one signal was stored
        token_signals = [
            s for s in lab_state.signals.values()
            if s.token_mint == "TEST_TOKEN"
        ]
        assert len(token_signals) > 0, "No signals produced for TEST_TOKEN"
        assert any(s.direction == Direction.LONG for s in token_signals)


# ---------------------------------------------------------------------------
# Test 5: Submit backtest job, verify completion
# ---------------------------------------------------------------------------


class TestBacktest:
    @pytest.mark.asyncio
    async def test_backtest_submit_and_query(self, client):
        """Submit a backtest via API, then query the jobs list."""
        r = await client.post(
            "/api/backtest/submit",
            json={"scenario": "ramp", "steps": 50, "token_mint": "SOL"},
        )
        assert r.status_code == 200
        data = r.json()
        job_id = data["job_id"]
        assert data["status"] == "pending"

        # Query jobs
        r = await client.get("/api/backtest/jobs")
        assert r.status_code == 200
        jobs_data = r.json()
        assert jobs_data["count"] >= 1
        job_ids = [j["id"] for j in jobs_data["jobs"]]
        assert job_id in job_ids

    @pytest.mark.asyncio
    async def test_backtest_scenarios_available(self, client):
        """Verify the three standard scenarios are listed."""
        r = await client.get("/api/backtest/scenarios")
        assert r.status_code == 200
        data = r.json()
        names = {s["name"] for s in data["scenarios"]}
        assert "crash" in names
        assert "ramp" in names
        assert "sideways" in names


# ---------------------------------------------------------------------------
# Test 6: Verify /api/metrics returns correct counts
# ---------------------------------------------------------------------------


class TestMetrics:
    @pytest.mark.asyncio
    async def test_metrics_after_processing(self, client, lab_state):
        """Process events, then verify /api/metrics reflects the counts."""
        # Add signals and positions
        lab_state.add_signal(AlphaSignal(
            factor_name="order-flow",
            token_mint="SOL",
            direction=Direction.LONG,
            confidence=0.7,
            role=FactorRole.PRIMARY,
            timestamp=time.time(),
        ))
        lab_state.positions["p-int-1"] = Position(
            id="p-int-1",
            token_mint="SOL",
            direction="long",
            amount_sol=1.0,
            entry_price=100.0,
            current_price=105.0,
            pnl_sol=0.05,
            status=PositionStatus.OPEN,
            opened_at=time.time(),
        )

        r = await client.get("/api/metrics")
        assert r.status_code == 200
        data = r.json()
        assert data["signals_count"] >= 1
        assert data["positions_count"] >= 1

    @pytest.mark.asyncio
    async def test_metrics_events_count(self, client, lab_state):
        """Verify event count increments correctly."""
        initial = lab_state.event_count
        for i in range(5):
            await run_pipeline(lab_state, {
                "input_type": "price_update",
                "token_mint": "SOL",
                "timestamp": time.time() + i,
                "price": 100.0 + i,
            })
        assert lab_state.event_count == initial + 5

        r = await client.get("/api/metrics")
        assert r.status_code == 200
        data = r.json()
        assert data["events_count"] >= 5
