from .base import AlphaFactor


class FactorRegistry:
    """Discover and manage alpha factors."""

    def __init__(self) -> None:
        self._factors: dict[str, AlphaFactor] = {}

    def register(self, factor: AlphaFactor) -> None:
        self._factors[factor.name] = factor

    def get(self, name: str) -> AlphaFactor | None:
        return self._factors.get(name)

    def list_factors(self) -> list[str]:
        return list(self._factors.keys())

    def __len__(self) -> int:
        return len(self._factors)

    def __contains__(self, name: str) -> bool:
        return name in self._factors
