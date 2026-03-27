"""Whale flow factor: large transaction detection with directional flow tracking."""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


@dataclass
class _FlowAccumulator:
    net_flow_usd: float = 0.0
    event_count: int = 0
    last_update: float = 0.0


class WhaleFlowFactor:
    """Generates signals from whale transaction flow.

    Large exchange inflows (selling pressure) -> SHORT.
    Large exchange outflows (accumulation) -> LONG.
    Accumulated flow decays each tick by a configurable factor.
    """

    def __init__(
        self,
        min_flow_usd: float = 100_000.0,
        decay: float = 0.95,
        warmup_ticks: int = 3,
    ) -> None:
        self._min_flow_usd = min_flow_usd
        self._decay = decay
        self._warmup_ticks = warmup_ticks
        self._token_flows: dict[str, _FlowAccumulator] = {}
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "whale-flow"

    @property
    def role(self) -> FactorRole:
        return FactorRole.CONFIRMATION

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "custom":
            return None

        if input_data.get("event_type") != "whale_alert":
            return None

        direction_str = input_data.get("direction")
        value_usd = input_data.get("value_usd")
        if direction_str is None or value_usd is None:
            return None
        value_usd = float(value_usd)

        token_mint = input_data.get("token_mint", "")
        timestamp = float(input_data.get("timestamp", time.time()))

        if token_mint not in self._token_flows:
            self._token_flows[token_mint] = _FlowAccumulator(last_update=timestamp)

        acc = self._token_flows[token_mint]

        # Apply decay
        acc.net_flow_usd *= self._decay

        # Inflow to exchange = selling pressure (negative)
        # Outflow from exchange = accumulation (positive)
        if direction_str == "Inflow":
            acc.net_flow_usd -= value_usd
        elif direction_str == "Outflow":
            acc.net_flow_usd += value_usd
        else:
            return None

        acc.event_count += 1
        acc.last_update = timestamp
        self._tick_count += 1

        net = acc.net_flow_usd

        if abs(net) < self._min_flow_usd:
            return None

        if net > 0.0:
            conf = max(0.3, min(net / self._min_flow_usd * 0.3, 0.85))
            sig_direction = Direction.LONG
        else:
            conf = max(0.3, min(abs(net) / self._min_flow_usd * 0.3, 0.85))
            sig_direction = Direction.SHORT

        return AlphaSignal(
            factor_name=self.name,
            token_mint=token_mint,
            direction=sig_direction,
            confidence=conf,
            role=self.role,
            timestamp=time.time(),
        )

    def warmup_complete(self) -> bool:
        return self._tick_count >= self._warmup_ticks

    def reset(self) -> None:
        self._token_flows.clear()
        self._tick_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> WhaleFlowFactor:
        return cls(
            min_flow_usd=config.get("min_flow_usd", 100_000.0),
            decay=config.get("decay", 0.95),
            warmup_ticks=config.get("warmup_ticks", 3),
        )
