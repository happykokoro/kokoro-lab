"""Pydantic response models matching Rust typeshare responses."""

from __future__ import annotations

from typing import Literal

from pydantic import BaseModel, Field


# ── Signals ──


class SignalItem(BaseModel):
    factor_name: str
    token_mint: str
    direction: str
    confidence: float
    role: str
    timestamp: float


class SignalsResponse(BaseModel):
    signals: list[SignalItem]
    count: int


class PendingSignalItem(BaseModel):
    id: str
    token_mint: str
    direction: str
    confidence: float
    factors: list[str]
    timestamp: float


class PendingSignalsResponse(BaseModel):
    pending: list[PendingSignalItem]
    count: int


class ApproveResponse(BaseModel):
    approved: bool
    signal: PendingSignalItem


class RejectResponse(BaseModel):
    rejected: bool
    signal_id: str


# ── Positions ──


class PositionItem(BaseModel):
    id: str
    token_mint: str
    direction: str
    amount_sol: float
    entry_price: float
    current_price: float
    pnl_sol: float
    status: str
    opened_at: float
    closed_at: float | None = None
    factor_name: str = ""


class PositionsResponse(BaseModel):
    positions: list[PositionItem]
    count: int


class PositionsSummaryResponse(BaseModel):
    open_positions: int
    closed_positions: int
    total_positions: int
    total_pnl_sol: float
    total_deployed_sol: float
    total_realized_pnl: float
    total_unrealized_pnl: float
    win_rate: float


# ── Factors ──


class FactorSummary(BaseModel):
    name: str
    enabled: bool
    role: str
    weight: float
    win_rate: float
    total_pnl: float
    consecutive_losses: int
    total_signals: int
    avg_confidence: float


class FactorsResponse(BaseModel):
    factors: list[FactorSummary]


class ScorecardResponse(BaseModel):
    factor: str
    total_pnl: float
    win_rate: float
    winning_trades: int
    losing_trades: int
    total_signals: int
    avg_confidence: float
    max_consecutive_losses: int
    best_trade_pnl: float
    worst_trade_pnl: float


class FactorAccuracyResponse(BaseModel):
    factor: str
    predictions_made: int
    directional_accuracy: float
    mae: float
    rmse: float
    calibration: float
    predictions_correct_direction: int
    predictions_within_bounds: int


# ── Predictions ──


class PredictionItem(BaseModel):
    id: str
    factor: str
    token_mint: str
    predicted_direction: str
    predicted_price: float
    horizon_secs: int
    created_at: float
    validated: bool = False
    correct: bool = False


class PredictionsResponse(BaseModel):
    predictions: list[PredictionItem]
    count: int


class PredictionResult(BaseModel):
    factor: str
    predictions_made: int
    directional_accuracy: float
    mae: float
    rmse: float
    calibration: float


class PredictionResultsResponse(BaseModel):
    results: list[PredictionResult]
    count: int


# ── Strategy ──


class StrategyResponse(BaseModel):
    strategy: dict
    path: str


class StrategyReloadResponse(BaseModel):
    reloaded: bool
    strategy: str


# ── Execution ──


class ExecutionConfigResponse(BaseModel):
    config: dict | None
    backend: str
    note: str | None = None


class ExecutionSummary(BaseModel):
    avg_slippage_bps: float
    avg_latency_ms: float
    avg_fill_quality: float
    total_executed: int
    total_cost_bps: float


class ExecutionHistoryItem(BaseModel):
    id: str
    token_mint: str
    direction: str
    amount_sol: float
    slippage_bps: float
    latency_ms: float
    fill_quality: float
    timestamp: float
    status: str = "filled"


class ExecutionHistoryResponse(BaseModel):
    orders: list[ExecutionHistoryItem]
    count: int
    summary: ExecutionSummary | None = None


# ── Diagnostics ──


class FilterLayerState(BaseModel):
    name: str
    state: list[float]
    p_matrix: list[float]
    innovation: float
    innovation_variance: float
    gain: list[float]
    r_effective: float
    reference_price: float
    gated: bool
    inflated: bool


class FilterStateResponse(BaseModel):
    layers: list[FilterLayerState]
    precision_active: bool
    precision_ticks_remaining: int
    precision_trigger: str | None = None


class ConfidenceComponent(BaseModel):
    name: str
    value: float


class ConfidenceBreakdownResponse(BaseModel):
    total_confidence: float
    filter_confidence: float
    components: list[ConfidenceComponent]


class HorizonPrediction(BaseModel):
    horizon_secs: int
    branch: str
    predicted_price: float
    drift: float
    reversion_factor: float
    damping: float
    filter_uncertainty: float
    conformal_low: float
    conformal_high: float
    hurst_exponent: float
    prediction_source: str


class PredictionInternalsResponse(BaseModel):
    horizons: list[HorizonPrediction]


class ConvergenceEventItem(BaseModel):
    timestamp: float
    gate_name: str
    passed: bool
    score: float
    threshold: float


class ConvergenceHistoryResponse(BaseModel):
    events: list[ConvergenceEventItem]
    count: int


# ── Chart Data ──


class PricePointItem(BaseModel):
    timestamp: float
    open: float
    high: float
    low: float
    close: float
    volume: float = 0.0


class PriceHistoryResponse(BaseModel):
    candles: list[PricePointItem]


class EquityPointItem(BaseModel):
    timestamp: float
    equity: float
    pnl: float = 0.0


class EquityCurveResponse(BaseModel):
    points: list[EquityPointItem]


# ── Metrics ──


class MetricsResponse(BaseModel):
    signals_count: int
    pending_count: int
    positions_count: int
    events_count: int
    traces_count: int


# ── Backtest ──


class ScenarioInfo(BaseModel):
    name: str
    default_steps: int
    description: str


class ScenariosResponse(BaseModel):
    scenarios: list[ScenarioInfo]


class BacktestJobItem(BaseModel):
    id: str
    scenario: str
    status: str
    submitted_at: float
    completed_at: float | None = None
    result: dict | None = None


class BacktestJobsResponse(BaseModel):
    jobs: list[BacktestJobItem]
    count: int


class BacktestSubmitRequest(BaseModel):
    scenario: Literal["crash", "ramp", "sideways"]
    steps: int = Field(120, ge=1, le=10_000)
    token_mint: str = "SOL"


class BacktestSubmitResponse(BaseModel):
    job_id: str
    status: str


# ── Error ──


class ErrorResponse(BaseModel):
    error: str
