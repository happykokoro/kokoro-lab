"""Signal processing — filters, detectors, features, and generator."""

from .detectors import (
    CUSUMDetector,
    CUSUMState,
    ReversalMonitor,
    ReversalMonitorState,
    SpectralEventDetector,
    SpectralEventState,
)
from .features import (
    EWMA,
    FeatureExtractor,
    FeatureVector,
    RollingMinMax,
    RollingStats,
)
from .filters import (
    EMA,
    HInfConfig,
    HInfState,
    HInfUpdateResult,
    HInfinityFilter,
    KalmanFilter,
    KalmanState,
    ParticleFilter,
)
from .generator import (
    HierarchicalSignal,
    HierarchicalSignalGenerator,
    MarketRegime,
)

__all__ = [
    "CUSUMDetector",
    "CUSUMState",
    "EMA",
    "EWMA",
    "FeatureExtractor",
    "FeatureVector",
    "HInfConfig",
    "HInfState",
    "HInfUpdateResult",
    "HInfinityFilter",
    "HierarchicalSignal",
    "HierarchicalSignalGenerator",
    "KalmanFilter",
    "KalmanState",
    "MarketRegime",
    "ParticleFilter",
    "ReversalMonitor",
    "ReversalMonitorState",
    "RollingMinMax",
    "RollingStats",
    "SpectralEventDetector",
    "SpectralEventState",
]
