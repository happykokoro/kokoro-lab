"""Depth quality factor: liquidity depth scoring and slippage-based filter."""

from __future__ import annotations

import time
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


class DepthQualityFactor:
    """Filter-role factor that vetoes signals when liquidity is poor.

    - depth_score < min_depth_score  -> SHORT (veto: low depth)
    - slippage at ~1 SOL > max_slippage_bps -> SHORT (veto: high slippage)
    - otherwise -> no signal (no objection)
    """

    def __init__(
        self,
        min_depth_score: float = 0.3,
        max_slippage_bps: int = 200,
        warmup_ticks: int = 0,
    ) -> None:
        self._min_depth_score = min_depth_score
        self._max_slippage_bps = max_slippage_bps
        self._warmup_ticks = warmup_ticks
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "depth-quality"

    @property
    def role(self) -> FactorRole:
        return FactorRole.FILTER

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "depth_update":
            return None

        depth_score = input_data.get("depth_score")
        if depth_score is None:
            return None
        depth_score = float(depth_score)

        self._tick_count += 1
        token_mint = input_data.get("token_mint", "")

        # Check depth score
        if depth_score < self._min_depth_score:
            return AlphaSignal(
                factor_name=self.name,
                token_mint=token_mint,
                direction=Direction.SHORT,
                confidence=0.9,
                role=self.role,
                timestamp=time.time(),
            )

        # Check slippage at ~1 SOL
        slippage_estimates = input_data.get("slippage_estimates", [])
        for est in slippage_estimates:
            trade_size = float(est.get("trade_size_sol", 0))
            if abs(trade_size - 1.0) < 0.5:
                slippage_bps = int(est.get("slippage_bps", 0))
                if slippage_bps > self._max_slippage_bps:
                    return AlphaSignal(
                        factor_name=self.name,
                        token_mint=token_mint,
                        direction=Direction.SHORT,
                        confidence=0.8,
                        role=self.role,
                        timestamp=time.time(),
                    )
                break

        return None

    def warmup_complete(self) -> bool:
        return self._tick_count >= self._warmup_ticks

    def reset(self) -> None:
        self._tick_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> DepthQualityFactor:
        return cls(
            min_depth_score=config.get("min_depth_score", 0.3),
            max_slippage_bps=config.get("max_slippage_bps", 200),
            warmup_ticks=config.get("warmup_ticks", 0),
        )
