"""Cluster activity factor: coordinated wallet cluster signal detection."""

from __future__ import annotations

import time
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


class ClusterActivityFactor:
    """Processes cluster events where multiple wallets act in coordination.

    Requires:
    - coordination_score >= min_coordination (default 0.7)
    - total_volume_sol >= volume_threshold_sol

    Confidence = coordination_score * 0.7 + wallet_factor * 0.3
    where wallet_factor = min(participating_wallets / 5, 1.0)
    """

    def __init__(
        self,
        volume_threshold_sol: float = 1.0,
        min_coordination: float = 0.7,
        warmup_ticks: int = 3,
    ) -> None:
        self._volume_threshold_sol = volume_threshold_sol
        self._min_coordination = min_coordination
        self._warmup_ticks = warmup_ticks
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "cluster-activity"

    @property
    def role(self) -> FactorRole:
        return FactorRole.CONFIRMATION

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "cluster_event":
            return None

        coordination_score = input_data.get("coordination_score")
        total_volume_sol = input_data.get("total_volume_sol")
        action = input_data.get("action")
        participating_wallets = input_data.get("participating_wallets", 0)

        if coordination_score is None or total_volume_sol is None or action is None:
            return None

        coordination_score = float(coordination_score)
        total_volume_sol = float(total_volume_sol)
        participating_wallets = int(participating_wallets)

        self._tick_count += 1
        token_mint = input_data.get("token_mint", "")

        if coordination_score < self._min_coordination:
            return None

        if total_volume_sol < self._volume_threshold_sol:
            return None

        if action == "Buy":
            direction = Direction.LONG
        elif action == "Sell":
            direction = Direction.SHORT
        else:
            return None

        wallet_factor = min(participating_wallets / 5.0, 1.0)
        confidence = max(0.0, min(1.0, coordination_score * 0.7 + wallet_factor * 0.3))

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
    def from_config(cls, config: dict[str, Any]) -> ClusterActivityFactor:
        return cls(
            volume_threshold_sol=config.get("volume_threshold_sol", 1.0),
            min_coordination=config.get("min_coordination", 0.7),
            warmup_ticks=config.get("warmup_ticks", 3),
        )
