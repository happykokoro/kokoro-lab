"""Tests for all Lab API endpoints — verifies 200 status and correct response shape."""

import time
import uuid

import pytest
from httpx import ASGITransport, AsyncClient

from kokoro_lab.app import create_app
from kokoro_lab.config import LabConfig
from kokoro_lab.factors.base import AlphaSignal, Direction, FactorRole
from kokoro_lab.state import (
    BacktestJob,
    ComposedSignal,
    ConvergenceEvent,
    EquityPoint,
    ExecutionHistoryEntry,
    LabState,
    Position,
    PositionStatus,
    PredictionRecord,
    PricePoint,
)


@pytest.fixture
def app():
    return create_app(LabConfig())


@pytest.fixture
def lab_state(app) -> LabState:
    return app.state.lab_state


@pytest.fixture
async def client(app):
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


# ── Health ──


@pytest.mark.asyncio
async def test_health(client):
    r = await client.get("/health")
    assert r.status_code == 200
    data = r.json()
    assert data["status"] == "ok"
    assert data["service"] == "kokoro-lab-py"


@pytest.mark.asyncio
async def test_mode(client):
    r = await client.get("/api/mode")
    assert r.status_code == 200
    data = r.json()
    assert data["mode"] == "paper"


# ── Signals ──


@pytest.mark.asyncio
async def test_signals_empty(client):
    r = await client.get("/api/signals")
    assert r.status_code == 200
    data = r.json()
    assert data["signals"] == []
    assert data["count"] == 0


@pytest.mark.asyncio
async def test_signals_with_data(client, lab_state):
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
    assert data["count"] == 1
    assert data["signals"][0]["factor_name"] == "price-trend"
    assert data["signals"][0]["direction"] == "long"


@pytest.mark.asyncio
async def test_pending_signals(client, lab_state):
    lab_state.add_pending_signal(
        ComposedSignal(
            id="sig-1",
            token_mint="SOL",
            direction="long",
            confidence=0.75,
            factors=["price-trend", "order-flow"],
            timestamp=time.time(),
        )
    )
    r = await client.get("/api/pending-signals")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] == 1
    assert data["pending"][0]["id"] == "sig-1"


@pytest.mark.asyncio
async def test_approve_signal(client, lab_state):
    lab_state.add_pending_signal(
        ComposedSignal(
            id="sig-2",
            token_mint="SOL",
            direction="long",
            confidence=0.9,
            factors=["price-trend"],
            timestamp=time.time(),
        )
    )
    r = await client.post("/api/signals/approve/sig-2")
    assert r.status_code == 200
    data = r.json()
    assert data["approved"] is True
    assert data["signal"]["id"] == "sig-2"
    assert "sig-2" not in lab_state.pending_signals


@pytest.mark.asyncio
async def test_approve_signal_not_found(client):
    r = await client.post("/api/signals/approve/nonexistent")
    assert r.status_code == 404


@pytest.mark.asyncio
async def test_reject_signal(client, lab_state):
    lab_state.add_pending_signal(
        ComposedSignal(
            id="sig-3",
            token_mint="SOL",
            direction="short",
            confidence=0.6,
            factors=["order-flow"],
            timestamp=time.time(),
        )
    )
    r = await client.post("/api/signals/reject/sig-3")
    assert r.status_code == 200
    data = r.json()
    assert data["rejected"] is True
    assert "sig-3" not in lab_state.pending_signals


@pytest.mark.asyncio
async def test_reject_signal_not_found(client):
    r = await client.post("/api/signals/reject/nonexistent")
    assert r.status_code == 404


# ── Positions ──


@pytest.mark.asyncio
async def test_positions_empty(client):
    r = await client.get("/api/positions")
    assert r.status_code == 200
    data = r.json()
    assert data["positions"] == []
    assert data["count"] == 0


@pytest.mark.asyncio
async def test_positions_summary(client, lab_state):
    lab_state.positions["p1"] = Position(
        id="p1",
        token_mint="SOL",
        direction="long",
        amount_sol=1.0,
        entry_price=100.0,
        current_price=110.0,
        pnl_sol=0.1,
        status=PositionStatus.OPEN,
        opened_at=time.time(),
    )
    r = await client.get("/api/positions/summary")
    assert r.status_code == 200
    data = r.json()
    assert data["open_positions"] == 1
    assert data["total_positions"] == 1
    assert "win_rate" in data
    assert "total_pnl_sol" in data


@pytest.mark.asyncio
async def test_positions_history(client, lab_state):
    lab_state.closed_positions.append(
        Position(
            id="p2",
            token_mint="SOL",
            direction="long",
            amount_sol=1.0,
            entry_price=100.0,
            current_price=90.0,
            pnl_sol=-0.1,
            status=PositionStatus.CLOSED,
            opened_at=time.time() - 3600,
            closed_at=time.time(),
        )
    )
    r = await client.get("/api/positions/history")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] == 1
    assert data["positions"][0]["status"] == "closed"


# ── Factors ──


@pytest.mark.asyncio
async def test_factors_empty(client):
    r = await client.get("/api/factors")
    assert r.status_code == 200
    data = r.json()
    assert data["factors"] == []


@pytest.mark.asyncio
async def test_factor_scorecard_not_found(client):
    r = await client.get("/api/factors/nonexistent/scorecard")
    assert r.status_code == 404


@pytest.mark.asyncio
async def test_factor_accuracy_not_found(client):
    r = await client.get("/api/factors/nonexistent/accuracy")
    assert r.status_code == 404


# ── Predictions ──


@pytest.mark.asyncio
async def test_predictions_empty(client):
    r = await client.get("/api/predictions")
    assert r.status_code == 200
    data = r.json()
    assert data["predictions"] == []
    assert data["count"] == 0


@pytest.mark.asyncio
async def test_prediction_results(client, lab_state):
    lab_state.predictions.append(
        PredictionRecord(
            id="pred-1",
            factor="price-trend",
            token_mint="SOL",
            predicted_direction="long",
            predicted_price=110.0,
            horizon_secs=3600,
            created_at=time.time(),
            validated=True,
            correct=True,
        )
    )
    r = await client.get("/api/predictions/results")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] == 1
    assert data["results"][0]["factor"] == "price-trend"
    assert data["results"][0]["directional_accuracy"] == 1.0


# ── Strategy ──


@pytest.mark.asyncio
async def test_strategy(client):
    r = await client.get("/api/strategy")
    assert r.status_code == 200
    data = r.json()
    assert "strategy" in data
    assert "path" in data


@pytest.mark.asyncio
async def test_strategy_reload(client):
    r = await client.post("/api/strategy/reload")
    assert r.status_code == 200
    data = r.json()
    assert "reloaded" in data
    assert "strategy" in data


# ── Execution ──


@pytest.mark.asyncio
async def test_execution_config(client):
    r = await client.get("/api/execution/config")
    assert r.status_code == 200
    data = r.json()
    assert "backend" in data
    assert "config" in data


@pytest.mark.asyncio
async def test_execution_history_empty(client):
    r = await client.get("/api/execution/history")
    assert r.status_code == 200
    data = r.json()
    assert data["orders"] == []
    assert data["count"] == 0
    assert data["summary"] is None


@pytest.mark.asyncio
async def test_execution_history_with_data(client, lab_state):
    lab_state.execution_history.append(
        ExecutionHistoryEntry(
            id="exec-1",
            token_mint="SOL",
            direction="long",
            amount_sol=0.5,
            slippage_bps=5.0,
            latency_ms=120.0,
            fill_quality=0.95,
            timestamp=time.time(),
        )
    )
    r = await client.get("/api/execution/history")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] == 1
    assert data["summary"] is not None
    assert data["summary"]["total_executed"] == 1


# ── Diagnostics ──


@pytest.mark.asyncio
async def test_diagnostics_filter_state(client):
    r = await client.get("/api/diagnostics/filter-state")
    assert r.status_code == 200
    data = r.json()
    assert "layers" in data
    assert len(data["layers"]) == 3
    assert data["layers"][0]["name"] == "fast"
    assert data["layers"][1]["name"] == "medium"
    assert data["layers"][2]["name"] == "slow"


@pytest.mark.asyncio
async def test_diagnostics_confidence(client):
    r = await client.get("/api/diagnostics/confidence")
    assert r.status_code == 200
    data = r.json()
    assert "total_confidence" in data
    assert "filter_confidence" in data
    assert "components" in data


@pytest.mark.asyncio
async def test_diagnostics_predictions(client):
    r = await client.get("/api/diagnostics/predictions")
    assert r.status_code == 200
    data = r.json()
    assert "horizons" in data


@pytest.mark.asyncio
async def test_diagnostics_convergence_history(client):
    r = await client.get("/api/diagnostics/convergence-history")
    assert r.status_code == 200
    data = r.json()
    assert "events" in data
    assert data["count"] == 0


@pytest.mark.asyncio
async def test_diagnostics_convergence_with_data(client, lab_state):
    lab_state.convergence_history.append(
        ConvergenceEvent(
            timestamp=time.time(),
            gate_name="filter-agreement",
            passed=True,
            score=0.85,
            threshold=0.5,
        )
    )
    r = await client.get("/api/diagnostics/convergence-history")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] == 1


# ── Chart Data ──


@pytest.mark.asyncio
async def test_price_history_empty(client):
    r = await client.get("/api/price-history")
    assert r.status_code == 200
    data = r.json()
    assert data["candles"] == []


@pytest.mark.asyncio
async def test_price_history_with_data(client, lab_state):
    lab_state.price_history.append(
        PricePoint(
            timestamp=time.time(),
            open=100.0,
            high=105.0,
            low=99.0,
            close=103.0,
            volume=1000.0,
        )
    )
    r = await client.get("/api/price-history")
    assert r.status_code == 200
    data = r.json()
    assert len(data["candles"]) == 1
    assert data["candles"][0]["close"] == 103.0


@pytest.mark.asyncio
async def test_equity_curve_empty(client):
    r = await client.get("/api/equity-curve")
    assert r.status_code == 200
    data = r.json()
    assert data["points"] == []


@pytest.mark.asyncio
async def test_equity_curve_with_data(client, lab_state):
    lab_state.equity_history.append(
        EquityPoint(timestamp=time.time(), equity=10.0, pnl=0.5)
    )
    r = await client.get("/api/equity-curve")
    assert r.status_code == 200
    data = r.json()
    assert len(data["points"]) == 1
    assert data["points"][0]["equity"] == 10.0


# ── Metrics ──


@pytest.mark.asyncio
async def test_metrics(client):
    r = await client.get("/api/metrics")
    assert r.status_code == 200
    data = r.json()
    assert "signals_count" in data
    assert "pending_count" in data
    assert "positions_count" in data
    assert "events_count" in data
    assert "traces_count" in data


# ── Backtest ──


@pytest.mark.asyncio
async def test_backtest_scenarios(client):
    r = await client.get("/api/backtest/scenarios")
    assert r.status_code == 200
    data = r.json()
    assert len(data["scenarios"]) == 3
    names = [s["name"] for s in data["scenarios"]]
    assert "crash" in names
    assert "ramp" in names
    assert "sideways" in names


@pytest.mark.asyncio
async def test_backtest_submit(client):
    r = await client.post(
        "/api/backtest/submit",
        json={"scenario": "crash", "steps": 120, "token_mint": "SOL"},
    )
    assert r.status_code == 200
    data = r.json()
    assert "job_id" in data
    assert data["status"] == "pending"


@pytest.mark.asyncio
async def test_backtest_jobs(client, lab_state):
    lab_state.submit_backtest("ramp")
    r = await client.get("/api/backtest/jobs")
    assert r.status_code == 200
    data = r.json()
    assert data["count"] >= 1
    assert data["jobs"][0]["scenario"] == "ramp"
