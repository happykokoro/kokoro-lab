"""Stream parsers: convert raw JSON/proto messages into factor input dicts.

Each parser returns a dict with `input_type`, `token_mint`, `timestamp`, and
payload fields that the factor pipeline can consume. Returns None if the
message cannot be parsed.

These mirror the Rust parsers in `apps/lab/src/consumers/parsers.rs`.
"""

from __future__ import annotations

import logging
import time
from typing import Any

logger = logging.getLogger(__name__)


def parse_swap(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:swaps → factor input (FactorInputType::Swap).

    Expected JSON shape (DetectedSwap):
    {
        "signature": "...",
        "wallet": "...",
        "action": "Buy" | "Sell",
        "token_in": {"mint": "...", ...},
        "token_out": {"mint": "...", ...},
        "amount_in": 1.0,
        "amount_out": 100.0,
        "timestamp": 1234567890,
        "dex": "Jupiter",
        ...
    }
    """
    action = data.get("action", "Buy")

    # Determine token_mint: the target token depends on the swap direction.
    if action == "Buy":
        token_out = data.get("token_out", {})
        token_mint = (
            token_out.get("mint") if isinstance(token_out, dict) else data.get("token_mint")
        )
    else:
        token_in = data.get("token_in", {})
        token_mint = (
            token_in.get("mint") if isinstance(token_in, dict) else data.get("token_mint")
        )

    if not token_mint:
        token_mint = data.get("token_mint")
    if not token_mint:
        return None

    timestamp = data.get("timestamp", int(time.time()))

    return {
        "input_type": "swap",
        "token_mint": token_mint,
        "timestamp": timestamp,
        "action": action,
        "amount_in": data.get("amount_in", 0.0),
        "amount_out": data.get("amount_out", 0.0),
        "signature": data.get("signature", ""),
        "wallet": data.get("wallet", ""),
        "dex": data.get("dex", ""),
        "payload": data,
    }


def parse_price(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:price-updates → factor input (FactorInputType::PriceUpdate)."""
    token_mint = data.get("token_mint")
    if not token_mint:
        return None

    timestamp = data.get("timestamp", int(time.time()))
    price = data.get("price", 0.0)

    return {
        "input_type": "price_update",
        "token_mint": token_mint,
        "timestamp": timestamp,
        "price": price,
        "source": data.get("source", ""),
        "depth_score": data.get("depth_score", 0.0),
        "bid_ask_ratio": data.get("bid_ask_ratio", 0.0),
        "slippage_1sol_bps": data.get("slippage_1sol_bps", 0),
        "payload": data,
    }


def parse_ofi(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:ofi-updates → factor input (FactorInputType::OfiUpdate)."""
    token_mint = data.get("token_mint")
    if not token_mint:
        return None

    timestamp = data.get("timestamp", int(time.time()))

    return {
        "input_type": "ofi_update",
        "token_mint": token_mint,
        "timestamp": timestamp,
        "normalized_ofi": data.get("normalized_ofi", 0.0),
        "buy_volume": data.get("buy_volume", 0.0),
        "sell_volume": data.get("sell_volume", 0.0),
        "net_flow": data.get("net_flow", 0.0),
        "imbalance_ratio": data.get("imbalance_ratio", 0.0),
        "ofi_trend": data.get("ofi_trend", ""),
        "pressure": data.get("pressure", ""),
        "payload": data,
    }


def parse_cluster(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:cluster-events → factor input (FactorInputType::ClusterEvent)."""
    token_mint = data.get("token_mint")
    if not token_mint:
        return None

    timestamp = data.get("timestamp", int(time.time()))

    return {
        "input_type": "cluster_event",
        "token_mint": token_mint,
        "timestamp": timestamp,
        "cluster_id": data.get("cluster_id", ""),
        "action": data.get("action", ""),
        "total_volume": data.get("total_volume", 0.0),
        "total_volume_sol": data.get("total_volume", 0.0),
        "confidence": data.get("confidence", 0.0),
        "participating_wallets": data.get("participating_wallets", 0),
        "coordination_score": data.get("confidence", 0.0),
        "payload": data,
    }


def parse_discovery(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:token-discovery → factor input (FactorInputType::TokenDiscovery).

    Note: In the Rust consumer, discovery events are handled by the universe
    manager and do NOT produce a FactorInput. We return a dict for state
    management but mark input_type as 'token_discovery' for special handling.
    """
    token_mint = data.get("token_mint")
    if not token_mint:
        return None

    return {
        "input_type": "token_discovery",
        "token_mint": token_mint,
        "timestamp": data.get("timestamp", int(time.time())),
        "symbol": data.get("symbol", ""),
        "source": data.get("source", ""),
        "discovered_by_wallet": data.get("discovered_by_wallet", ""),
        "liquidity_usd": data.get("liquidity_usd", 0.0),
        "payload": data,
    }


def parse_pool_state(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:pool-state → factor input (FactorInputType::DepthUpdate)."""
    token_a = data.get("token_a")
    if not token_a:
        return None

    timestamp = data.get("timestamp", int(time.time()))

    return {
        "input_type": "depth_update",
        "token_mint": token_a,
        "timestamp": timestamp,
        "pool_address": data.get("pool_address", ""),
        "dex": data.get("dex", ""),
        "fee_rate": data.get("fee_rate", 0.0),
        "current_tick": data.get("current_tick", 0),
        "tick_data": data.get("tick_data", []),
        "depth_score": 0.0,
        "payload": data,
    }


def parse_equity(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:equity-bars → factor input (FactorInputType::EquityBar)."""
    symbol = data.get("symbol")
    if not symbol:
        return None

    # Timestamp can be ISO string or ms integer
    timestamp = data.get("timestamp_ms")
    if timestamp is None:
        ts_str = data.get("timestamp")
        if isinstance(ts_str, str):
            try:
                from datetime import datetime

                dt = datetime.fromisoformat(ts_str.replace("Z", "+00:00"))
                timestamp = int(dt.timestamp())
            except (ValueError, TypeError):
                timestamp = int(time.time())
        elif isinstance(ts_str, (int, float)):
            timestamp = int(ts_str)
        else:
            timestamp = int(time.time())

    return {
        "input_type": "equity_bar",
        "token_mint": symbol,
        "timestamp": timestamp,
        "chain": "alpaca",
        "open": data.get("open", 0.0),
        "high": data.get("high", 0.0),
        "low": data.get("low", 0.0),
        "close": data.get("close", 0.0),
        "volume": data.get("volume", 0.0),
        "vwap": data.get("vwap", 0.0),
        "price": data.get("close", 0.0),
        "payload": data,
    }


def parse_social(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:social-sentiment → factor input (FactorInputType::SocialSentiment)."""
    symbol = data.get("symbol") or data.get("token_mint")
    if not symbol:
        return None

    timestamp = data.get("timestamp", int(time.time()))

    return {
        "input_type": "social_sentiment",
        "token_mint": symbol,
        "timestamp": timestamp,
        "positive_ratio": data.get("positive_ratio", 0.0),
        "negative_ratio": data.get("negative_ratio", 0.0),
        "neutral_ratio": data.get("neutral_ratio", 0.0),
        "message_volume": data.get("message_volume", 0),
        "velocity": data.get("velocity", 0.0),
        "source": data.get("source", ""),
        "payload": data,
    }


def parse_polymarket(data: dict[str, Any]) -> dict[str, Any] | None:
    """Parse stream:polymarket → factor input (FactorInputType::PredictionMarket)."""
    condition_id = data.get("condition_id")
    if not condition_id:
        return None

    timestamp = data.get("timestamp_ms")
    if timestamp is None:
        end_date = data.get("end_date")
        if isinstance(end_date, str):
            try:
                from datetime import datetime

                dt = datetime.fromisoformat(end_date.replace("Z", "+00:00"))
                timestamp = int(dt.timestamp())
            except (ValueError, TypeError):
                timestamp = int(time.time())
        else:
            timestamp = int(time.time())

    return {
        "input_type": "prediction_market",
        "token_mint": condition_id,
        "timestamp": timestamp,
        "chain": "polygon",
        "market_id": data.get("market_id", ""),
        "question": data.get("question", ""),
        "yes_price": data.get("yes_price", 0.0),
        "no_price": data.get("no_price", 0.0),
        "volume_24h": data.get("volume_24h", 0.0),
        "liquidity": data.get("liquidity", 0.0),
        "payload": data,
    }


# Map of stream names to their parser functions
STREAM_PARSERS: dict[str, Any] = {
    "stream:swaps": parse_swap,
    "stream:price-updates": parse_price,
    "stream:ofi-updates": parse_ofi,
    "stream:cluster-events": parse_cluster,
    "stream:token-discovery": parse_discovery,
    "stream:pool-state": parse_pool_state,
    "stream:equity-bars": parse_equity,
    "stream:social-sentiment": parse_social,
    "stream:polymarket": parse_polymarket,
}
