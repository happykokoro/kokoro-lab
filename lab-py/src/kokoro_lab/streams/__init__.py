"""Redis Streams consumer infrastructure with dual-format (JSON + proto) support."""

from .consumer import StreamConsumer
from .parsers import (
    STREAM_PARSERS,
    parse_cluster,
    parse_discovery,
    parse_equity,
    parse_ofi,
    parse_polymarket,
    parse_pool_state,
    parse_price,
    parse_social,
    parse_swap,
)
from .pipeline import run_pipeline
from .staleness import StalenessTracker, StreamHealth

__all__ = [
    "STREAM_PARSERS",
    "StalenessTracker",
    "StreamConsumer",
    "StreamHealth",
    "parse_cluster",
    "parse_discovery",
    "parse_equity",
    "parse_ofi",
    "parse_polymarket",
    "parse_pool_state",
    "parse_price",
    "parse_social",
    "parse_swap",
    "run_pipeline",
]
