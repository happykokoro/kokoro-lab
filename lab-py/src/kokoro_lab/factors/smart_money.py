"""Smart money factor: consensus tracking among historically profitable wallets."""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


@dataclass
class _ConsensusState:
    wallet_actions: dict[str, float] = field(default_factory=dict)
    total_confidence: float = 0.0
    last_update: float = 0.0


class SmartMoneyFactor:
    """Tracks consensus among smart money wallets for a given token.

    Multiple smart wallets accumulating the same token -> LONG.
    Multiple smart wallets distributing the same token -> SHORT.
    Wallet contributions weighted by historical win rate.
    """

    def __init__(
        self,
        min_wallets: int = 2,
        min_consensus: float = 0.3,
        decay: float = 0.95,
        warmup_ticks: int = 3,
    ) -> None:
        self._min_wallets = min_wallets
        self._min_consensus = min_consensus
        self._decay = decay
        self._warmup_ticks = warmup_ticks
        self._token_consensus: dict[str, _ConsensusState] = {}
        self._tick_count = 0

    @property
    def name(self) -> str:
        return "smart-money"

    @property
    def role(self) -> FactorRole:
        return FactorRole.CONFIRMATION

    def process(self, input_data: dict) -> AlphaSignal | None:
        if input_data.get("input_type") != "custom":
            return None

        if input_data.get("event_type") != "smart_money":
            return None

        wallet = input_data.get("wallet")
        action = input_data.get("action")
        wallet_win_rate = input_data.get("wallet_win_rate")
        if wallet is None or action is None or wallet_win_rate is None:
            return None

        wallet_win_rate = float(wallet_win_rate)
        confidence_input = float(input_data.get("confidence", 0.5))

        token_mint = input_data.get("token_mint", "")
        timestamp = float(input_data.get("timestamp", time.time()))

        if token_mint not in self._token_consensus:
            self._token_consensus[token_mint] = _ConsensusState(last_update=timestamp)

        state = self._token_consensus[token_mint]

        # Apply decay to existing confidence
        state.total_confidence *= self._decay

        # Map action to directional weight
        if action in ("Accumulating", "NewPosition"):
            action_weight = 1.0
        elif action in ("Distributing", "ExitPosition"):
            action_weight = -1.0
        else:
            action_weight = 0.0

        weighted_action = action_weight * wallet_win_rate * confidence_input
        state.wallet_actions[wallet] = weighted_action
        state.total_confidence += weighted_action
        state.last_update = timestamp

        self._tick_count += 1

        active_wallets = len(state.wallet_actions)
        if active_wallets < self._min_wallets:
            return None

        # Compute consensus: average directional agreement
        total = sum(state.wallet_actions.values())
        consensus = total / active_wallets

        if abs(consensus) < self._min_consensus:
            return None

        if consensus > 0.0:
            conf = max(0.3, min(consensus * 0.8, 0.9))
            direction = Direction.LONG
        else:
            conf = max(0.3, min(abs(consensus) * 0.8, 0.9))
            direction = Direction.SHORT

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
        self._token_consensus.clear()
        self._tick_count = 0

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> SmartMoneyFactor:
        return cls(
            min_wallets=config.get("min_wallets", 2),
            min_consensus=config.get("min_consensus", 0.3),
            decay=config.get("decay", 0.95),
            warmup_ticks=config.get("warmup_ticks", 3),
        )
