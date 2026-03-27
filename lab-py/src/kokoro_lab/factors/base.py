from dataclasses import dataclass
from enum import Enum
from typing import Protocol, runtime_checkable


class Direction(Enum):
    LONG = "long"
    SHORT = "short"
    NEUTRAL = "neutral"


class FactorRole(Enum):
    PRIMARY = "primary"
    CONFIRMATION = "confirmation"
    FILTER = "filter"
    OBSERVER = "observer"


@dataclass
class AlphaSignal:
    factor_name: str
    token_mint: str
    direction: Direction
    confidence: float
    role: FactorRole
    timestamp: float


@runtime_checkable
class AlphaFactor(Protocol):
    @property
    def name(self) -> str: ...

    @property
    def role(self) -> FactorRole: ...

    def process(self, input_data: dict) -> AlphaSignal | None: ...
