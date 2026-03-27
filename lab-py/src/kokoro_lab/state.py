"""Lab application state — holds references to factor registry, signal generator, positions, etc."""

from __future__ import annotations

import time
import uuid
from collections import OrderedDict
from dataclasses import dataclass, field
from enum import Enum
from typing import TYPE_CHECKING

from .config import LabConfig
from .factors.base import AlphaSignal, Direction, FactorRole
from .factors.registry import FactorRegistry
from .signals.generator import HierarchicalSignalGenerator

if TYPE_CHECKING:
    from .streams.staleness import StalenessTracker

MAX_SIGNALS = 5000


class PositionStatus(str, Enum):
    OPEN = "open"
    CLOSED = "closed"
    STOPPED = "stopped"


@dataclass
class Position:
    id: str
    token_mint: str
    direction: str
    amount_sol: float
    entry_price: float
    current_price: float
    pnl_sol: float
    status: PositionStatus
    opened_at: float
    closed_at: float | None = None
    factor_name: str = ""


@dataclass
class ComposedSignal:
    id: str
    token_mint: str
    direction: str
    confidence: float
    factors: list[str]
    timestamp: float


@dataclass
class PredictionRecord:
    id: str
    factor: str
    token_mint: str
    predicted_direction: str
    predicted_price: float
    horizon_secs: int
    created_at: float
    validated: bool = False
    correct: bool = False


@dataclass
class PricePoint:
    timestamp: float
    open: float
    high: float
    low: float
    close: float
    volume: float = 0.0


@dataclass
class EquityPoint:
    timestamp: float
    equity: float
    pnl: float = 0.0


@dataclass
class ConvergenceEvent:
    timestamp: float
    gate_name: str
    passed: bool
    score: float
    threshold: float


@dataclass
class ExecutionHistoryEntry:
    id: str
    token_mint: str
    direction: str
    amount_sol: float
    slippage_bps: float
    latency_ms: float
    fill_quality: float
    timestamp: float
    status: str = "filled"


@dataclass
class BacktestJob:
    id: str
    scenario: str
    status: str  # "pending", "running", "completed", "failed"
    submitted_at: float
    completed_at: float | None = None
    result: dict | None = None


@dataclass
class LabState:
    config: LabConfig
    factors: FactorRegistry = field(default_factory=FactorRegistry)
    generator: HierarchicalSignalGenerator = field(default_factory=HierarchicalSignalGenerator)
    signals: OrderedDict[str, AlphaSignal] = field(default_factory=OrderedDict)
    pending_signals: dict[str, ComposedSignal] = field(default_factory=dict)
    positions: dict[str, Position] = field(default_factory=dict)
    closed_positions: list[Position] = field(default_factory=list)
    predictions: list[PredictionRecord] = field(default_factory=list)
    price_history: list[PricePoint] = field(default_factory=list)
    equity_history: list[EquityPoint] = field(default_factory=list)
    convergence_history: list[ConvergenceEvent] = field(default_factory=list)
    execution_history: list[ExecutionHistoryEntry] = field(default_factory=list)
    backtest_jobs: dict[str, BacktestJob] = field(default_factory=dict)
    strategy_path: str = "strategies/lab/strategy.toml"
    strategy_config: dict = field(default_factory=lambda: {
        "name": "default",
        "factors": [],
        "metadata": {"name": "default", "version": "0.1.0"},
    })
    execution_config: dict = field(default_factory=lambda: {
        "backend": "paper",
        "sizer_strategy": "fixed",
        "base_amount_sol": 0.1,
        "min_trade_sol": 0.01,
        "max_slippage_bps": 100,
        "auto_execute": False,
    })
    staleness: StalenessTracker = field(default=None, repr=False)
    start_time: float = field(default_factory=time.time)
    event_count: int = 0
    _composer: object | None = field(default=None, repr=False)

    def __post_init__(self) -> None:
        if self.staleness is None:
            from .streams.staleness import StalenessTracker
            self.staleness = StalenessTracker(
                self.config.stale_threshold_secs,
                self.config.dead_threshold_secs,
            )

    def get_composer(self):
        """Return cached Composer, building from strategy config if needed."""
        if self._composer is None:
            from .factors.composer import Composer
            self._composer = Composer.from_config(self.strategy_config)
        return self._composer

    def invalidate_composer(self) -> None:
        """Clear cached Composer so next access rebuilds from strategy config."""
        self._composer = None

    def add_signal(self, signal: AlphaSignal) -> str:
        key = f"{signal.factor_name}:{signal.token_mint}:{signal.timestamp}"
        self.signals[key] = signal
        while len(self.signals) > MAX_SIGNALS:
            self.signals.popitem(last=False)
        return key

    def add_pending_signal(self, signal: ComposedSignal) -> None:
        self.pending_signals[signal.id] = signal

    def approve_signal(self, signal_id: str) -> ComposedSignal | None:
        return self.pending_signals.pop(signal_id, None)

    def reject_signal(self, signal_id: str) -> ComposedSignal | None:
        return self.pending_signals.pop(signal_id, None)

    def submit_backtest(self, scenario: str) -> BacktestJob:
        job = BacktestJob(
            id=str(uuid.uuid4()),
            scenario=scenario,
            status="pending",
            submitted_at=time.time(),
        )
        self.backtest_jobs[job.id] = job
        return job
