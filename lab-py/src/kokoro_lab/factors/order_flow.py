"""Order flow factor: OFI-based directional signal generation."""

from __future__ import annotations

import time
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


class OrderFlowFactor:
    """Processes Order Flow Imbalance (OFI) summaries into directional signals.

    normalized_ofi > 2.0  -> LONG  high confidence (0.85)
    normalized_ofi > 0.5  -> LONG  low confidence  (0.5)
    normalized_ofi < -2.0 -> SHORT high confidence (0.85)
    normalized_ofi < -0.5 -> SHORT low confidence  (0.5)
    else                  -> no signal (hold)
    """

    def __init__(self, warmup_ticks: int = 3) -> None:
        self._warmup_ticks = warmup_ticks
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "order-flow"

    @property
    def role(self) -> FactorRole:
        return FactorRole.CONFIRMATION

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "ofi_update":
            return None

        ofi = input_data.get("normalized_ofi")
        if ofi is None:
            return None
        ofi = float(ofi)

        self._tick_count += 1

        token_mint = input_data.get("token_mint", "")

        if ofi > 2.0:
            direction, confidence = Direction.LONG, 0.85
        elif ofi > 0.5:
            direction, confidence = Direction.LONG, 0.5
        elif ofi < -2.0:
            direction, confidence = Direction.SHORT, 0.85
        elif ofi < -0.5:
            direction, confidence = Direction.SHORT, 0.5
        else:
            return None

        return AlphaSignal(
            factor_name=self.name,
            token_mint=token_mint,
            direction=direction,
            confidence=confidence,
            role=self.role,
            timestamp=time.time(),
        )

    def warmup_complete(self) -> bool:
        return self._tick_count >= self._warmup_ticks

    def reset(self) -> None:
        self._tick_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> OrderFlowFactor:
        return cls(warmup_ticks=config.get("warmup_ticks", 3))
