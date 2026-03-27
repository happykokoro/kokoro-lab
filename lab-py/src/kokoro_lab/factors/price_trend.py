"""Price trend factor: EMA-based trend detection with threshold crossover signals."""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


@dataclass
class _EmaState:
    ema: float = 0.0
    initialized: bool = False


class PriceTrendFactor:
    """Tracks EMA of price, produces signals when price deviates significantly.

    price > EMA * (1 + threshold) -> LONG
    price < EMA * (1 - threshold) -> SHORT
    """

    def __init__(
        self,
        ema_period: int = 20,
        threshold_pct: float = 0.02,
        warmup_ticks: int = 5,
    ) -> None:
        self._ema_alpha = 2.0 / (ema_period + 1.0)
        self._threshold_pct = threshold_pct
        self._warmup_ticks = warmup_ticks
        self._ema_states: dict[str, _EmaState] = {}
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "price-trend"

    @property
    def role(self) -> FactorRole:
        return FactorRole.PRIMARY

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "price_update":
            return None

        price = input_data.get("price")
        if price is None:
            return None
        price = float(price)

        token_mint = input_data.get("token_mint", "")

        if token_mint not in self._ema_states:
            self._ema_states[token_mint] = _EmaState()

        state = self._ema_states[token_mint]

        if not state.initialized:
            state.ema = price
            state.initialized = True
            self._tick_count += 1
            return None

        # Update EMA
        state.ema = self._ema_alpha * price + (1.0 - self._ema_alpha) * state.ema

        if state.ema == 0.0:
            self._tick_count += 1
            return None

        deviation_pct = (price - state.ema) / state.ema
        ema_val = state.ema

        self._tick_count += 1

        if deviation_pct > self._threshold_pct:
            conf = min(max(deviation_pct / self._threshold_pct * 0.5, 0.3), 0.9)
            direction = Direction.LONG
        elif deviation_pct < -self._threshold_pct:
            conf = min(max(abs(deviation_pct) / self._threshold_pct * 0.5, 0.3), 0.9)
            direction = Direction.SHORT
        else:
            return None

        return AlphaSignal(
            factor_name=self.name,
            token_mint=token_mint,
            direction=direction,
            confidence=conf,
            role=self.role,
            timestamp=time.time(),
        )

    def warmup_complete(self) -> bool:
        return self._tick_count >= self._warmup_ticks

    def reset(self) -> None:
        self._ema_states.clear()
        self._tick_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> PriceTrendFactor:
        return cls(
            ema_period=config.get("ema_period", 20),
            threshold_pct=config.get("threshold_pct", 0.02),
            warmup_ticks=config.get("warmup_ticks", 5),
        )
