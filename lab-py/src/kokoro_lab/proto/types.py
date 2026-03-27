"""Manual Python types matching proto/kokoro/common/v1/events.proto.

Uses the `protobuf` library for wire-format deserialization of MarketEvent envelopes.
Falls back to JSON when the "enc" field is not "proto".
"""

from __future__ import annotations

import dataclasses
import json
import logging
import struct
import typing
from dataclasses import dataclass, field
from typing import Any

logger = logging.getLogger(__name__)

# Try importing protobuf; if unavailable, proto decoding is a no-op.
try:
    from google.protobuf import descriptor_pb2  # noqa: F401
    from google.protobuf.descriptor import FieldDescriptor
    from google.protobuf.descriptor_pool import DescriptorPool
    from google.protobuf.message_factory import MessageFactory

    _HAS_PROTOBUF = True
except ImportError:
    _HAS_PROTOBUF = False


# ── Payload dataclasses (mirror proto messages) ─────────────────


@dataclass
class SwapEvent:
    signature: str = ""
    wallet: str = ""
    token_in: str = ""
    token_out: str = ""
    amount_in: float = 0.0
    amount_out: float = 0.0
    price: float = 0.0
    dex: str = ""
    pool_address: str = ""
    wallet_nickname: str = ""
    action: str = ""
    token_in_symbol: str = ""
    token_in_decimals: int = 0
    token_out_symbol: str = ""
    token_out_decimals: int = 0

    def to_json(self) -> dict[str, Any]:
        """Convert to the JSON shape expected by Rust parsers (DetectedSwap)."""
        action = self.action if self.action in ("Buy", "Sell") else "Buy"
        token_mint = self.token_out if action == "Buy" else self.token_in
        return {
            "signature": self.signature,
            "wallet": self.wallet,
            "wallet_nickname": self.wallet_nickname or None,
            "timestamp": 0,  # filled by envelope
            "dex": self.dex,
            "action": action,
            "token_in": {
                "mint": self.token_in,
                "symbol": self.token_in_symbol or None,
                "decimals": self.token_in_decimals,
            },
            "token_out": {
                "mint": self.token_out,
                "symbol": self.token_out_symbol or None,
                "decimals": self.token_out_decimals,
            },
            "amount_in": self.amount_in,
            "amount_out": self.amount_out,
            "token_mint": token_mint,
        }


@dataclass
class PriceUpdate:
    price: float = 0.0
    volume_24h: float = 0.0
    dex: str = ""
    bid: float = 0.0
    ask: float = 0.0
    liquidity: float = 0.0
    depth_score: float = 0.0
    bid_ask_ratio: float = 0.0
    slippage_1sol_bps: int = 0

    def to_json(self, asset: str, timestamp_ms: int, source: str) -> dict[str, Any]:
        return {
            "token_mint": asset,
            "price": self.price,
            "timestamp": timestamp_ms // 1000,
            "source": source,
            "depth_score": self.depth_score,
            "bid_ask_ratio": self.bid_ask_ratio,
            "slippage_1sol_bps": self.slippage_1sol_bps,
        }


@dataclass
class OfiSummary:
    buy_volume: float = 0.0
    sell_volume: float = 0.0
    net_flow: float = 0.0
    imbalance_ratio: float = 0.0
    window_secs: int = 0
    trade_count: int = 0
    ofi_1m: float = 0.0
    ofi_5m: float = 0.0
    ofi_15m: float = 0.0
    normalized_ofi: float = 0.0
    ofi_trend: str = ""
    pressure: str = ""

    def to_json(self, asset: str, timestamp_ms: int) -> dict[str, Any]:
        return {
            "token_mint": asset,
            "timestamp": timestamp_ms // 1000,
            "buy_volume": self.buy_volume,
            "sell_volume": self.sell_volume,
            "net_flow": self.net_flow,
            "imbalance_ratio": self.imbalance_ratio,
            "window_secs": self.window_secs,
            "trade_count": self.trade_count,
            "ofi_1m": self.ofi_1m,
            "ofi_5m": self.ofi_5m,
            "ofi_15m": self.ofi_15m,
            "normalized_ofi": self.normalized_ofi,
            "ofi_trend": self.ofi_trend,
            "pressure": self.pressure,
        }


@dataclass
class ClusterSignal:
    cluster_id: str = ""
    wallets: list[str] = field(default_factory=list)
    action: str = ""
    total_volume: float = 0.0
    confidence: float = 0.0
    participating_wallets: int = 0

    def to_json(self, asset: str, timestamp_ms: int) -> dict[str, Any]:
        return {
            "token_mint": asset,
            "timestamp": timestamp_ms // 1000,
            "cluster_id": self.cluster_id,
            "wallets": self.wallets,
            "action": self.action,
            "total_volume": self.total_volume,
            "confidence": self.confidence,
            "participating_wallets": self.participating_wallets,
        }


@dataclass
class PoolState:
    pool_address: str = ""
    token_a: str = ""
    token_b: str = ""
    reserve_a: float = 0.0
    reserve_b: float = 0.0
    fee_rate: float = 0.0
    tvl: float = 0.0
    amm_type: str = ""
    current_tick: int = 0
    sqrt_price: float = 0.0
    dex: str = ""
    tick_data: list[dict] = field(default_factory=list)

    def to_json(self, timestamp_ms: int) -> dict[str, Any]:
        return {
            "pool_address": self.pool_address,
            "token_a": self.token_a,
            "token_b": self.token_b,
            "reserve_a": self.reserve_a,
            "reserve_b": self.reserve_b,
            "fee_rate": self.fee_rate,
            "tvl": self.tvl,
            "amm_type": self.amm_type,
            "current_tick": self.current_tick,
            "sqrt_price": self.sqrt_price,
            "dex": self.dex,
            "tick_data": self.tick_data,
            "timestamp": timestamp_ms // 1000,
        }


@dataclass
class TokenDiscoveryEvent:
    token_mint: str = ""
    symbol: str = ""
    source: str = ""
    discovered_by_wallet: str = ""
    liquidity_usd: float = 0.0
    timestamp: int = 0

    def to_json(self) -> dict[str, Any]:
        return {
            "token_mint": self.token_mint,
            "symbol": self.symbol,
            "source": self.source,
            "discovered_by_wallet": self.discovered_by_wallet,
            "liquidity_usd": self.liquidity_usd,
            "timestamp": self.timestamp,
        }


@dataclass
class PredictionMarketUpdate:
    market_id: str = ""
    question: str = ""
    yes_price: float = 0.0
    no_price: float = 0.0
    volume_24h: float = 0.0
    liquidity: float = 0.0
    end_date_ms: int = 0
    condition_id: str = ""
    outcomes: list[str] = field(default_factory=list)
    outcome_prices: list[float] = field(default_factory=list)
    closed: bool = False

    def to_json(self, timestamp_ms: int) -> dict[str, Any]:
        return {
            "condition_id": self.condition_id,
            "market_id": self.market_id,
            "question": self.question,
            "yes_price": self.yes_price,
            "no_price": self.no_price,
            "volume_24h": self.volume_24h,
            "liquidity": self.liquidity,
            "end_date_ms": self.end_date_ms,
            "timestamp_ms": timestamp_ms,
            "outcomes": self.outcomes,
            "outcome_prices": self.outcome_prices,
            "closed": self.closed,
        }


@dataclass
class EquityBar:
    open: float = 0.0
    high: float = 0.0
    low: float = 0.0
    close: float = 0.0
    volume: float = 0.0
    interval_secs: int = 0
    vwap: float = 0.0

    def to_json(self, asset: str, timestamp_ms: int) -> dict[str, Any]:
        return {
            "symbol": asset,
            "timestamp_ms": timestamp_ms,
            "open": self.open,
            "high": self.high,
            "low": self.low,
            "close": self.close,
            "volume": self.volume,
            "interval_secs": self.interval_secs,
            "vwap": self.vwap,
        }


@dataclass
class SentimentUpdate:
    positive_ratio: float = 0.0
    negative_ratio: float = 0.0
    neutral_ratio: float = 0.0
    message_volume: int = 0
    velocity: float = 0.0
    source: str = ""
    timestamp: int = 0

    def to_json(self, asset: str, timestamp_ms: int) -> dict[str, Any]:
        return {
            "symbol": asset,
            "positive_ratio": self.positive_ratio,
            "negative_ratio": self.negative_ratio,
            "neutral_ratio": self.neutral_ratio,
            "message_volume": self.message_volume,
            "velocity": self.velocity,
            "source": self.source,
            "timestamp": self.timestamp or (timestamp_ms // 1000),
        }


# ── MarketEvent envelope ────────────────────────────────────────

# Payload field tag -> (field name, dataclass type)
_PAYLOAD_MAP: dict[int, tuple[str, type]] = {
    10: ("price", PriceUpdate),
    11: ("swap", SwapEvent),
    # 12: TradeEvent (not consumed by lab)
    # 13: OrderbookSnapshot (not consumed by lab)
    14: ("ofi", OfiSummary),
    15: ("cluster", ClusterSignal),
    16: ("pool", PoolState),
    17: ("prediction", PredictionMarketUpdate),
    18: ("equity_bar", EquityBar),
    19: ("discovery", TokenDiscoveryEvent),
    20: ("sentiment", SentimentUpdate),
    # 21: ArbOpportunity (not consumed by lab pipeline)
}


def decode_market_event_to_json(raw_bytes: bytes) -> dict[str, Any] | None:
    """Decode a protobuf MarketEvent envelope into a JSON-compatible dict.

    Returns the payload in the same JSON shape the Rust parsers expect,
    or None if decoding fails.

    This uses a lightweight manual approach: parse the outer envelope fields
    (source, asset, timestamp_ms, asset_class) then delegate the oneof payload
    to a simple protobuf-lite decoder.
    """
    if not _HAS_PROTOBUF:
        logger.warning("protobuf library not available, cannot decode proto messages")
        return None

    try:
        return _decode_envelope(raw_bytes)
    except Exception:
        logger.exception("Failed to decode MarketEvent proto")
        return None


def _decode_envelope(data: bytes) -> dict[str, Any] | None:
    """Parse MarketEvent wire format manually using varint/length-delimited decoding."""
    pos = 0
    source = ""
    asset = ""
    timestamp_ms = 0
    asset_class = ""
    payload_tag = 0
    payload_bytes = b""

    while pos < len(data):
        # Read field tag
        tag, pos = _read_varint(data, pos)
        field_number = tag >> 3
        wire_type = tag & 0x07

        if wire_type == 0:  # varint
            value, pos = _read_varint(data, pos)
            if field_number == 3:
                timestamp_ms = value
        elif wire_type == 2:  # length-delimited
            length, pos = _read_varint(data, pos)
            chunk = data[pos : pos + length]
            pos += length
            if field_number == 1:
                source = chunk.decode("utf-8", errors="replace")
            elif field_number == 2:
                asset = chunk.decode("utf-8", errors="replace")
            elif field_number == 4:
                asset_class = chunk.decode("utf-8", errors="replace")
            elif field_number in _PAYLOAD_MAP:
                payload_tag = field_number
                payload_bytes = chunk
        else:
            # Skip unknown wire types (fixed32/fixed64)
            if wire_type == 5:
                pos += 4
            elif wire_type == 1:
                pos += 8
            else:
                logger.warning("Unknown wire type %d at field %d in envelope", wire_type, field_number)
                return None

    if payload_tag == 0 or not payload_bytes:
        return None

    name, cls = _PAYLOAD_MAP[payload_tag]
    payload_obj = _decode_payload(cls, payload_bytes)
    if payload_obj is None:
        return None

    # Convert to JSON dict using the payload's to_json method
    if isinstance(payload_obj, SwapEvent):
        result = payload_obj.to_json()
        result["timestamp"] = timestamp_ms // 1000
    elif isinstance(payload_obj, PriceUpdate):
        result = payload_obj.to_json(asset, timestamp_ms, source)
    elif isinstance(payload_obj, OfiSummary):
        result = payload_obj.to_json(asset, timestamp_ms)
    elif isinstance(payload_obj, ClusterSignal):
        result = payload_obj.to_json(asset, timestamp_ms)
    elif isinstance(payload_obj, PoolState):
        result = payload_obj.to_json(timestamp_ms)
    elif isinstance(payload_obj, TokenDiscoveryEvent):
        result = payload_obj.to_json()
    elif isinstance(payload_obj, PredictionMarketUpdate):
        result = payload_obj.to_json(timestamp_ms)
    elif isinstance(payload_obj, EquityBar):
        result = payload_obj.to_json(asset, timestamp_ms)
    elif isinstance(payload_obj, SentimentUpdate):
        result = payload_obj.to_json(asset, timestamp_ms)
    else:
        return None

    return result


def _decode_payload(cls: type, data: bytes) -> Any:
    """Decode a nested proto message into a dataclass instance."""
    obj = cls()
    pos = 0

    # Build field map from dataclass fields using typing.get_type_hints for reliable resolution
    dc_fields = dataclasses.fields(cls)
    hints = typing.get_type_hints(cls)
    fields = {i + 1: (f, hints.get(f.name, f.type)) for i, f in enumerate(dc_fields)}

    while pos < len(data):
        tag, pos = _read_varint(data, pos)
        field_number = tag >> 3
        wire_type = tag & 0x07

        entry = fields.get(field_number)
        f = entry[0] if entry else None
        resolved_type = entry[1] if entry else None

        if wire_type == 0:  # varint
            value, pos = _read_varint(data, pos)
            if f is not None:
                origin = getattr(resolved_type, "__origin__", None)
                if resolved_type is int:
                    setattr(obj, f.name, value)
                elif resolved_type is bool:
                    setattr(obj, f.name, bool(value))
                elif resolved_type is float:
                    setattr(obj, f.name, float(value))
        elif wire_type == 1:  # fixed64 (double)
            value = struct.unpack_from("<d", data, pos)[0]
            pos += 8
            if f is not None:
                setattr(obj, f.name, value)
        elif wire_type == 5:  # fixed32 (float)
            value = struct.unpack_from("<f", data, pos)[0]
            pos += 4
            if f is not None:
                setattr(obj, f.name, value)
        elif wire_type == 2:  # length-delimited
            length, pos = _read_varint(data, pos)
            chunk = data[pos : pos + length]
            pos += length
            if f is not None:
                origin = getattr(resolved_type, "__origin__", None)
                args = getattr(resolved_type, "__args__", ())
                if resolved_type is str:
                    setattr(obj, f.name, chunk.decode("utf-8", errors="replace"))
                elif origin is list and args and args[0] is str:
                    lst = getattr(obj, f.name)
                    lst.append(chunk.decode("utf-8", errors="replace"))
                elif origin is list and args and args[0] is float:
                    # packed repeated double
                    lst = getattr(obj, f.name)
                    i = 0
                    while i + 8 <= len(chunk):
                        lst.append(struct.unpack_from("<d", chunk, i)[0])
                        i += 8
                elif origin is list and args and args[0] is dict:
                    # TickLevel sub-message
                    lst = getattr(obj, f.name)
                    tick = _decode_tick_level(chunk)
                    if tick:
                        lst.append(tick)
        else:
            # Unknown wire type, log warning and bail
            logger.warning("Unknown proto wire type %d at field %d", wire_type, field_number)
            return None

    return obj


def _decode_tick_level(data: bytes) -> dict[str, Any] | None:
    """Decode a TickLevel sub-message {tick: int32, liquidity: double}."""
    pos = 0
    tick = 0
    liquidity = 0.0
    while pos < len(data):
        tag, pos = _read_varint(data, pos)
        field_number = tag >> 3
        wire_type = tag & 0x07
        if wire_type == 0:
            value, pos = _read_varint(data, pos)
            if field_number == 1:
                tick = value
        elif wire_type == 1:
            value = struct.unpack_from("<d", data, pos)[0]
            pos += 8
            if field_number == 2:
                liquidity = value
        elif wire_type == 5:
            pos += 4
        elif wire_type == 2:
            length, pos = _read_varint(data, pos)
            pos += length
        else:
            return None
    return {"tick": tick, "liquidity": liquidity}


def _read_varint(data: bytes, pos: int) -> tuple[int, int]:
    """Read a protobuf varint from data at pos, return (value, new_pos)."""
    result = 0
    shift = 0
    while pos < len(data):
        b = data[pos]
        pos += 1
        result |= (b & 0x7F) << shift
        if (b & 0x80) == 0:
            return result, pos
        shift += 7
    return result, pos


def decode_data_field(raw_data: dict[str, str], is_proto: bool) -> dict[str, Any] | None:
    """Decode the 'data' field from a Redis Stream message.

    If is_proto is True, decode the 'data' bytes as a protobuf MarketEvent.
    Otherwise, parse 'data' as JSON.
    """
    data_str = raw_data.get("data", "")
    if not data_str:
        return None

    if is_proto:
        if isinstance(data_str, bytes):
            return decode_market_event_to_json(data_str)
        return decode_market_event_to_json(data_str.encode("latin-1"))

    try:
        return json.loads(data_str)
    except (json.JSONDecodeError, TypeError):
        logger.warning("Failed to parse JSON from stream data field")
        return None
