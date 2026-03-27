"""Swap momentum factor: Kalman-filtered swap detection with buy/sell pressure tracking."""

from __future__ import annotations

import math
import time
from dataclasses import dataclass, field
from typing import Any

import numpy as np

from .base import AlphaSignal, Direction, FactorRole


@dataclass
class KalmanConfig:
    q_price: float = 0.001
    q_velocity: float = 0.0001
    r_measurement: float = 0.01
    velocity_decay: float = 0.98
    min_observations: int = 10
    covariance_threshold: float = 50.0


@dataclass
class KalmanState:
    x0: float = 0.0  # filtered price
    x1: float = 0.0  # velocity
    p: list[float] = field(default_factory=lambda: [1000.0, 0.0, 0.0, 1000.0])
    last_ts: float = 0.0
    ticks: int = 0


def kalman_update(
    state: KalmanState, measurement: float, timestamp_ms: float, config: KalmanConfig
) -> tuple[float, float]:
    """1D Kalman filter tracking [price, velocity]. Returns (filtered_price, velocity)."""
    if state.ticks == 0:
        state.x0 = measurement
        state.x1 = 0.0
        state.last_ts = timestamp_ms
        state.ticks = 1
        return (measurement, 0.0)

    dt = (timestamp_ms - state.last_ts) / 1000.0
    dt = max(dt, 0.001)
    state.last_ts = timestamp_ms

    lam = config.velocity_decay
    x0_pred = state.x0 + state.x1 * dt
    x1_pred = state.x1 * lam

    p00, p01, p10, p11 = state.p
    pp00 = p00 + dt * p10 + dt * (p01 + dt * p11) + config.q_price
    pp01 = (p01 + dt * p11) * lam
    pp10 = (p10 + dt * p11) * lam
    pp11 = p11 * lam * lam + config.q_velocity

    innovation = measurement - x0_pred
    s = pp00 + config.r_measurement
    k0 = pp00 / s
    k1 = pp10 / s

    state.x0 = x0_pred + k0 * innovation
    state.x1 = x1_pred + k1 * innovation

    state.p = [
        (1.0 - k0) * pp00,
        (1.0 - k0) * pp01,
        pp10 - k1 * pp00,
        pp11 - k1 * pp01,
    ]

    state.ticks += 1
    return (state.x0, state.x1)


def get_confidence(state: KalmanState, config: KalmanConfig) -> float:
    """Compute confidence from Kalman state convergence."""
    if state.ticks < config.min_observations or abs(state.p[0]) > config.covariance_threshold:
        return 0.0

    price_var = abs(state.p[0])
    base_confidence = 1.0 - (price_var / (price_var + 1.0))
    ticks_past = max(state.ticks - config.min_observations, 0)
    maturity = min(ticks_past / 20.0, 1.0)

    return max(0.0, min(1.0, base_confidence * 0.7 + maturity * 0.3))


def get_momentum(velocity: float) -> float:
    """Normalize velocity to [-1, 1] via tanh."""
    return math.tanh(velocity * 200.0)


class SwapMomentumFactor:
    """Processes swap events through a Kalman filter for momentum-based signals.

    Buy swaps -> LONG direction, Sell swaps -> SHORT direction.
    Confidence derived from Kalman filter convergence.
    """

    def __init__(
        self,
        min_confidence: float = 0.3,
        kalman_config: KalmanConfig | None = None,
    ) -> None:
        self._min_confidence = min_confidence
        self._kalman_config = kalman_config or KalmanConfig()
        self._kalman_states: dict[str, KalmanState] = {}
        self._warmup_count = 0

    @property
    def name(self) -> str:
        return "swap-momentum"

    @property
    def role(self) -> FactorRole:
        return FactorRole.PRIMARY

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "swap":
            return None

        action = input_data.get("action")
        if action not in ("Buy", "Sell"):
            return None

        token_mint = input_data.get("token_mint", "")
        amount_in = float(input_data.get("amount_in", 0))
        amount_out = float(input_data.get("amount_out", 0))
        timestamp = float(input_data.get("timestamp", time.time()))

        # Estimate price proxy from swap amounts
        if amount_out > 0 and action == "Buy":
            price_proxy = amount_in / amount_out
        elif amount_in > 0 and action == "Sell":
            price_proxy = amount_out / amount_in
        else:
            price_proxy = 0.0

        if price_proxy <= 0:
            return None

        # Kalman update
        if token_mint not in self._kalman_states:
            self._kalman_states[token_mint] = KalmanState()

        state = self._kalman_states[token_mint]
        now_ms = timestamp * 1000.0
        _filtered_price, velocity = kalman_update(state, price_proxy, now_ms, self._kalman_config)
        confidence = get_confidence(state, self._kalman_config)
        momentum = get_momentum(velocity)

        self._warmup_count += 1

        direction = Direction.LONG if action == "Buy" else Direction.SHORT

        # Confidence gate for buys
        if direction == Direction.LONG and confidence < self._min_confidence:
            return None

        return AlphaSignal(
            factor_name=self.name,
            token_mint=token_mint,
            direction=direction,
            confidence=max(0.0, min(1.0, confidence)),
            role=self.role,
            timestamp=time.time(),
        )

    def warmup_complete(self) -> bool:
        return self._warmup_count >= self._kalman_config.min_observations

    def reset(self) -> None:
        self._kalman_states.clear()
        self._warmup_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> SwapMomentumFactor:
        kc = KalmanConfig(
            q_price=config.get("q_price", 0.001),
            q_velocity=config.get("q_velocity", 0.0001),
            r_measurement=config.get("r_measurement", 0.01),
            velocity_decay=config.get("velocity_decay", 0.98),
            min_observations=config.get("min_observations", 10),
            covariance_threshold=config.get("covariance_threshold", 50.0),
        )
        return cls(
            min_confidence=config.get("min_confidence", 0.3),
            kalman_config=kc,
        )
