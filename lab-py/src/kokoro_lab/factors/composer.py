"""Composer: role-based signal composition (Primary/Confirmation/Filter/Observer)."""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from typing import Any

from .base import AlphaSignal, Direction, FactorRole


@dataclass
class CompositionConfig:
    require_primary: bool = True
    amplification_cap: float = 1.2
    correlation_warning_threshold: float = 0.7


@dataclass
class FactorConfig:
    name: str = ""
    enabled: bool = True
    role: FactorRole = FactorRole.OBSERVER
    weight: float = 1.0


@dataclass
class ComposedSignal:
    token_mint: str
    direction: Direction
    confidence: float
    contributing_factors: list[str]
    vetoed_by: str | None = None
    timestamp: float = 0.0


class Composer:
    """Composes multiple factor signals into a single trading decision.

    Processing order: Primary -> Confirmation (boost) -> Filter (veto) -> Observer (record).

    Port of `crates/composer/src/composer.rs`.
    """

    def __init__(
        self,
        factor_configs: list[FactorConfig] | None = None,
        composition_config: CompositionConfig | None = None,
    ) -> None:
        self._factor_configs = {fc.name: fc for fc in (factor_configs or [])}
        self._composition = composition_config or CompositionConfig()

    def compose(
        self,
        token_mint: str,
        signals: list[AlphaSignal],
        factor_accuracy: dict[str, float] | None = None,
    ) -> tuple[ComposedSignal | None, list[AlphaSignal]]:
        """Compose factor signals for a specific token.

        Returns (composed_signal_or_none, observer_signals).
        """
        if factor_accuracy is None:
            factor_accuracy = {}

        # Categorize signals by role
        primaries: list[AlphaSignal] = []
        confirmations: list[AlphaSignal] = []
        filters: list[AlphaSignal] = []
        observers: list[AlphaSignal] = []

        for signal in signals:
            if signal.token_mint != token_mint:
                continue

            fc = self._factor_configs.get(signal.factor_name)
            role = fc.role if fc and fc.enabled else FactorRole.OBSERVER

            if role == FactorRole.PRIMARY:
                primaries.append(signal)
            elif role == FactorRole.CONFIRMATION:
                confirmations.append(signal)
            elif role == FactorRole.FILTER:
                filters.append(signal)
            else:
                observers.append(signal)

        # Step 1: Require at least one primary signal
        if self._composition.require_primary and not primaries:
            return (None, observers)

        # Step 2: Aggregate primaries
        direction, base_confidence, contributing = self._aggregate_primaries(
            primaries, factor_accuracy
        )

        if direction == Direction.NEUTRAL:
            return (None, observers)

        # Step 3: Apply confirmation boost
        boosted_confidence = self._apply_confirmations(direction, base_confidence, confirmations)

        # Step 4: Apply filter vetoes / dampening
        dampened_confidence = boosted_confidence
        vetoed_by: str | None = None

        for fsignal in filters:
            opposing = (
                (fsignal.direction == Direction.SHORT and direction == Direction.LONG)
                or (fsignal.direction == Direction.LONG and direction == Direction.SHORT)
            )
            if not opposing:
                continue

            # Compute filter certainty from precision_uncertainty metadata
            # (Not available in Python base AlphaSignal metadata, use default)
            uncertainty = 1.0  # default: fully uncertain
            filter_certainty = max(0.0, min(1.0, 1.0 / (1.0 + uncertainty)))

            if filter_certainty > 0.8:
                # High certainty opposing filter: full veto
                vetoed_by = fsignal.factor_name
                dampened_confidence = 0.0
                break
            else:
                # Proportional dampening
                dampened_confidence *= (1.0 - filter_certainty)

        composed = ComposedSignal(
            token_mint=token_mint,
            direction=direction,
            confidence=dampened_confidence,
            contributing_factors=contributing,
            vetoed_by=vetoed_by,
            timestamp=time.time(),
        )

        return (composed, observers)

    def _aggregate_primaries(
        self,
        primaries: list[AlphaSignal],
        factor_accuracy: dict[str, float],
    ) -> tuple[Direction, float, list[str]]:
        """Returns (direction, base_confidence, contributing_factor_names)."""
        if not primaries:
            return (Direction.NEUTRAL, 0.0, [])

        buy_weight = 0.0
        sell_weight = 0.0
        contributing: list[str] = []

        for signal in primaries:
            fc = self._factor_configs.get(signal.factor_name)
            config_weight = fc.weight if fc else 1.0

            # Scale weight by prediction accuracy when available
            accuracy_mult = max(factor_accuracy.get(signal.factor_name, 1.0), 0.1)
            weight = config_weight * accuracy_mult

            weighted = signal.confidence * weight
            if signal.direction == Direction.LONG:
                buy_weight += weighted
            elif signal.direction == Direction.SHORT:
                sell_weight += weighted

            contributing.append(signal.factor_name)

        total = buy_weight + sell_weight
        if total == 0.0:
            return (Direction.NEUTRAL, 0.0, contributing)

        if buy_weight > sell_weight:
            return (Direction.LONG, min(buy_weight / total, 1.0), contributing)
        else:
            return (Direction.SHORT, min(sell_weight / total, 1.0), contributing)

    def _apply_confirmations(
        self,
        direction: Direction,
        base_confidence: float,
        confirmations: list[AlphaSignal],
    ) -> float:
        """Apply confirmation boost capped by amplification_cap."""
        boost = 0.0

        for signal in confirmations:
            fc = self._factor_configs.get(signal.factor_name)
            weight = fc.weight if fc else 0.5
            alignment = 1.0 if signal.direction == direction else 0.0
            boost += signal.confidence * weight * 0.2 * alignment

        max_boost = self._composition.amplification_cap - 1.0
        capped_boost = min(boost, max_boost)

        return min(base_confidence * (1.0 + capped_boost), 1.0)

    @classmethod
    def from_config(cls, config: dict[str, Any]) -> Composer:
        """Build from a TOML-style config dict.

        Expected structure:
        {
            "factors": [{"name": "...", "enabled": true, "role": "primary", "weight": 1.0}, ...],
            "composition": {"require_primary": true, "amplification_cap": 1.2, ...}
        }
        """
        factor_configs = []
        for fc_dict in config.get("factors", []):
            role_str = fc_dict.get("role", "observer")
            role = FactorRole(role_str)
            factor_configs.append(FactorConfig(
                name=fc_dict.get("name", ""),
                enabled=fc_dict.get("enabled", True),
                role=role,
                weight=fc_dict.get("weight", 1.0),
            ))

        comp_dict = config.get("composition", {})
        composition_config = CompositionConfig(
            require_primary=comp_dict.get("require_primary", True),
            amplification_cap=comp_dict.get("amplification_cap", 1.2),
            correlation_warning_threshold=comp_dict.get("correlation_warning_threshold", 0.7),
        )

        return cls(factor_configs=factor_configs, composition_config=composition_config)
