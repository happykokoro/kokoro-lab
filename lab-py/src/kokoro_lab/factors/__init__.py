"""Alpha factor framework."""

from .base import AlphaFactor, AlphaSignal, Direction, FactorRole
from .cluster_activity import ClusterActivityFactor
from .composer import ComposedSignal, Composer, CompositionConfig, FactorConfig
from .depth_quality import DepthQualityFactor
from .order_flow import OrderFlowFactor
from .price_trend import PriceTrendFactor
from .registry import FactorRegistry
from .smart_money import SmartMoneyFactor
from .swap_momentum import SwapMomentumFactor
from .whale_flow import WhaleFlowFactor

__all__ = [
    "AlphaFactor",
    "AlphaSignal",
    "ClusterActivityFactor",
    "ComposedSignal",
    "Composer",
    "CompositionConfig",
    "DepthQualityFactor",
    "Direction",
    "FactorConfig",
    "FactorRegistry",
    "FactorRole",
    "OrderFlowFactor",
    "PriceTrendFactor",
    "SmartMoneyFactor",
    "SwapMomentumFactor",
    "WhaleFlowFactor",
]


def create_default_registry() -> FactorRegistry:
    """Create a registry pre-loaded with all 7 core factors."""
    registry = FactorRegistry()
    registry.register(PriceTrendFactor())
    registry.register(SwapMomentumFactor())
    registry.register(OrderFlowFactor())
    registry.register(DepthQualityFactor())
    registry.register(WhaleFlowFactor())
    registry.register(SmartMoneyFactor())
    registry.register(ClusterActivityFactor())
    return registry
