"""Tests for Redis Streams consumer, parsers, and pipeline."""

from __future__ import annotations

import asyncio
import json
import time
from unittest.mock import AsyncMock, MagicMock, patch

import pytest

from kokoro_lab.config import LabConfig
from kokoro_lab.state import LabState
from kokoro_lab.streams.consumer import StreamConsumer
from kokoro_lab.streams.parsers import (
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
from kokoro_lab.streams.pipeline import run_pipeline


# ── Parser tests ────────────────────────────────────────────────


class TestParseSwap:
    def test_buy_swap(self):
        data = {
            "signature": "sig123",
            "wallet": "wallet1",
            "action": "Buy",
            "token_in": {"mint": "SOL", "symbol": "SOL", "decimals": 9},
            "token_out": {"mint": "BONK", "symbol": "BONK", "decimals": 5},
            "amount_in": 1.0,
            "amount_out": 100000.0,
            "timestamp": 1700000000,
            "dex": "Jupiter",
        }
        result = parse_swap(data)
        assert result is not None
        assert result["input_type"] == "swap"
        assert result["token_mint"] == "BONK"  # Buy => token_out
        assert result["action"] == "Buy"
        assert result["timestamp"] == 1700000000

    def test_sell_swap(self):
        data = {
            "action": "Sell",
            "token_in": {"mint": "BONK", "symbol": "BONK", "decimals": 5},
            "token_out": {"mint": "SOL", "symbol": "SOL", "decimals": 9},
            "amount_in": 100000.0,
            "amount_out": 1.0,
            "timestamp": 1700000000,
        }
        result = parse_swap(data)
        assert result is not None
        assert result["token_mint"] == "BONK"  # Sell => token_in

    def test_missing_token_returns_none(self):
        result = parse_swap({"action": "Buy"})
        assert result is None

    def test_flat_token_mint_fallback(self):
        data = {"action": "Buy", "token_mint": "FLAT_TOKEN", "timestamp": 100}
        result = parse_swap(data)
        assert result is not None
        assert result["token_mint"] == "FLAT_TOKEN"


class TestParsePrice:
    def test_valid_price_update(self):
        data = {
            "token_mint": "SOL",
            "price": 150.5,
            "timestamp": 1700000000,
            "source": "jupiter",
            "depth_score": 0.8,
        }
        result = parse_price(data)
        assert result is not None
        assert result["input_type"] == "price_update"
        assert result["token_mint"] == "SOL"
        assert result["price"] == 150.5

    def test_missing_token_returns_none(self):
        result = parse_price({"price": 100.0})
        assert result is None


class TestParseOfi:
    def test_valid_ofi(self):
        data = {
            "token_mint": "SOL",
            "timestamp": 1700000000,
            "normalized_ofi": 2.5,
            "buy_volume": 1000.0,
            "sell_volume": 500.0,
        }
        result = parse_ofi(data)
        assert result is not None
        assert result["input_type"] == "ofi_update"
        assert result["normalized_ofi"] == 2.5

    def test_missing_token_returns_none(self):
        result = parse_ofi({"normalized_ofi": 1.0})
        assert result is None


class TestParseCluster:
    def test_valid_cluster(self):
        data = {
            "token_mint": "BONK",
            "timestamp": 1700000000,
            "cluster_id": "c1",
            "action": "coordinated_buy",
            "total_volume": 50.0,
            "confidence": 0.85,
            "participating_wallets": 5,
        }
        result = parse_cluster(data)
        assert result is not None
        assert result["input_type"] == "cluster_event"
        assert result["token_mint"] == "BONK"
        assert result["coordination_score"] == 0.85

    def test_missing_token_returns_none(self):
        result = parse_cluster({"action": "buy"})
        assert result is None


class TestParseDiscovery:
    def test_valid_discovery(self):
        data = {
            "token_mint": "NEW_TOKEN",
            "symbol": "NT",
            "source": "smart_money_swap",
            "discovered_by_wallet": "wallet1",
            "liquidity_usd": 50000.0,
            "timestamp": 1700000000,
        }
        result = parse_discovery(data)
        assert result is not None
        assert result["input_type"] == "token_discovery"
        assert result["symbol"] == "NT"

    def test_missing_token_returns_none(self):
        result = parse_discovery({"symbol": "NT"})
        assert result is None


class TestParsePoolState:
    def test_valid_pool_state(self):
        data = {
            "pool_address": "pool123",
            "token_a": "SOL",
            "token_b": "USDC",
            "reserve_a": 1000.0,
            "reserve_b": 150000.0,
            "fee_rate": 0.003,
            "current_tick": 100,
            "tick_data": [{"tick": 99, "liquidity": 1000.0}],
            "dex": "Orca",
            "timestamp": 1700000000,
        }
        result = parse_pool_state(data)
        assert result is not None
        assert result["input_type"] == "depth_update"
        assert result["token_mint"] == "SOL"  # Uses token_a

    def test_missing_token_a_returns_none(self):
        result = parse_pool_state({"pool_address": "pool123"})
        assert result is None


class TestParseEquity:
    def test_valid_equity_bar(self):
        data = {
            "symbol": "AAPL",
            "timestamp_ms": 1700000000000,
            "open": 150.0,
            "high": 155.0,
            "low": 149.0,
            "close": 153.0,
            "volume": 1000000.0,
            "vwap": 152.0,
        }
        result = parse_equity(data)
        assert result is not None
        assert result["input_type"] == "equity_bar"
        assert result["token_mint"] == "AAPL"
        assert result["chain"] == "alpaca"
        assert result["price"] == 153.0

    def test_iso_timestamp(self):
        data = {
            "symbol": "MSFT",
            "timestamp": "2024-01-15T10:30:00Z",
            "close": 400.0,
        }
        result = parse_equity(data)
        assert result is not None
        assert result["timestamp"] > 0

    def test_missing_symbol_returns_none(self):
        result = parse_equity({"close": 100.0})
        assert result is None


class TestParseSocial:
    def test_valid_social(self):
        data = {
            "symbol": "SOL",
            "positive_ratio": 0.6,
            "negative_ratio": 0.2,
            "neutral_ratio": 0.2,
            "message_volume": 150,
            "velocity": 8.5,
            "source": "twitter",
            "timestamp": 1700000000,
        }
        result = parse_social(data)
        assert result is not None
        assert result["input_type"] == "social_sentiment"
        assert result["token_mint"] == "SOL"
        assert result["positive_ratio"] == 0.6

    def test_token_mint_fallback(self):
        data = {"token_mint": "BONK", "timestamp": 100}
        result = parse_social(data)
        assert result is not None
        assert result["token_mint"] == "BONK"

    def test_missing_identifier_returns_none(self):
        result = parse_social({"positive_ratio": 0.5})
        assert result is None


class TestParsePolymarket:
    def test_valid_polymarket(self):
        data = {
            "condition_id": "0xabc123",
            "market_id": "market1",
            "question": "Will X happen?",
            "yes_price": 0.65,
            "no_price": 0.35,
            "volume_24h": 50000.0,
            "liquidity": 100000.0,
            "timestamp_ms": 1700000000000,
        }
        result = parse_polymarket(data)
        assert result is not None
        assert result["input_type"] == "prediction_market"
        assert result["token_mint"] == "0xabc123"
        assert result["chain"] == "polygon"

    def test_missing_condition_id_returns_none(self):
        result = parse_polymarket({"market_id": "m1"})
        assert result is None


class TestStreamParsersMapping:
    def test_all_9_streams_have_parsers(self):
        expected = {
            "stream:swaps",
            "stream:price-updates",
            "stream:ofi-updates",
            "stream:cluster-events",
            "stream:token-discovery",
            "stream:pool-state",
            "stream:equity-bars",
            "stream:social-sentiment",
            "stream:polymarket",
        }
        assert set(STREAM_PARSERS.keys()) == expected

    def test_all_parsers_are_callable(self):
        for name, parser in STREAM_PARSERS.items():
            assert callable(parser), f"Parser for {name} is not callable"


# ── Pipeline tests ──────────────────────────────────────────────


class TestPipeline:
    def _make_state(self) -> LabState:
        config = LabConfig(min_confidence=0.3)
        return LabState(config=config)

    @pytest.mark.asyncio
    async def test_pipeline_processes_price_update(self):
        state = self._make_state()
        factor_input = {
            "input_type": "price_update",
            "token_mint": "SOL",
            "timestamp": time.time(),
            "price": 150.0,
        }
        await run_pipeline(state, factor_input)
        assert state.event_count >= 1

    @pytest.mark.asyncio
    async def test_pipeline_handles_token_discovery(self):
        state = self._make_state()
        factor_input = {
            "input_type": "token_discovery",
            "token_mint": "NEW_TOKEN",
            "timestamp": time.time(),
            "symbol": "NT",
        }
        await run_pipeline(state, factor_input)
        assert state.event_count == 1

    @pytest.mark.asyncio
    async def test_pipeline_skips_empty_token(self):
        state = self._make_state()
        factor_input = {"input_type": "price_update", "token_mint": "", "price": 100.0}
        await run_pipeline(state, factor_input)
        assert state.event_count == 0

    @pytest.mark.asyncio
    async def test_pipeline_runs_factors(self):
        state = self._make_state()
        # Feed price data to warm up
        for i in range(25):
            await run_pipeline(state, {
                "input_type": "price_update",
                "token_mint": "SOL",
                "timestamp": time.time() + i,
                "price": 100.0,
            })
        # All events should be counted
        assert state.event_count == 25

    @pytest.mark.asyncio
    async def test_pipeline_swap_input(self):
        state = self._make_state()
        factor_input = {
            "input_type": "swap",
            "token_mint": "BONK",
            "timestamp": time.time(),
            "action": "Buy",
            "amount_in": 1.0,
            "amount_out": 10000.0,
        }
        await run_pipeline(state, factor_input)
        assert state.event_count >= 1


# ── Consumer tests (mocked Redis) ──────────────────────────────


class TestStreamConsumer:
    def test_consumer_has_all_9_streams(self):
        consumer = StreamConsumer("redis://localhost:6379")
        assert len(consumer.STREAMS) == 9

    def test_consumer_defaults(self):
        consumer = StreamConsumer("redis://localhost:6379")
        assert consumer._group == "lab-py"
        assert consumer._consumer.startswith("lab-py-")
        assert consumer.message_count == 0

    def test_stop_sets_running_false(self):
        consumer = StreamConsumer("redis://localhost:6379")
        consumer._running = True
        consumer.stop()
        assert not consumer._running

    @pytest.mark.asyncio
    async def test_process_message_json(self):
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        raw_data = {
            b"data": json.dumps({
                "token_mint": "SOL",
                "price": 150.0,
                "timestamp": 1700000000,
            }).encode(),
        }

        result = await consumer._process_message(
            "stream:price-updates",
            raw_data,
            parse_price,
            state,
        )
        assert result is True
        assert consumer.message_count == 1

    @pytest.mark.asyncio
    async def test_process_message_missing_data(self):
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        result = await consumer._process_message(
            "stream:price-updates",
            {},
            parse_price,
            state,
        )
        assert result is False

    @pytest.mark.asyncio
    async def test_process_message_invalid_json(self):
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        raw_data = {b"data": b"not-valid-json{{{"}
        result = await consumer._process_message(
            "stream:price-updates",
            raw_data,
            parse_price,
            state,
        )
        assert result is False

    @pytest.mark.asyncio
    async def test_process_message_swap(self):
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        raw_data = {
            b"data": json.dumps({
                "signature": "sig1",
                "wallet": "w1",
                "action": "Buy",
                "token_in": {"mint": "SOL", "decimals": 9},
                "token_out": {"mint": "BONK", "decimals": 5},
                "amount_in": 1.0,
                "amount_out": 50000.0,
                "timestamp": 1700000000,
                "dex": "Jupiter",
            }).encode(),
        }

        result = await consumer._process_message(
            "stream:swaps",
            raw_data,
            parse_swap,
            state,
        )
        assert result is True

    @pytest.mark.asyncio
    async def test_process_message_proto_marker(self):
        """Proto-encoded messages with enc=proto are handled."""
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        # This will fail to decode (invalid proto bytes) but should not crash
        raw_data = {
            b"enc": b"proto",
            b"data": b"\x00\x01\x02",
        }
        result = await consumer._process_message(
            "stream:price-updates",
            raw_data,
            parse_price,
            state,
        )
        # Invalid proto should return False
        assert result is False

    @pytest.mark.asyncio
    async def test_process_message_discovery_returns_true(self):
        """Discovery events parse to None factor_input but should still ACK."""
        consumer = StreamConsumer("redis://localhost:6379")
        state = LabState(config=LabConfig())

        raw_data = {
            b"data": json.dumps({
                "token_mint": "NEW",
                "symbol": "NEW",
                "source": "manual",
                "timestamp": 100,
            }).encode(),
        }

        result = await consumer._process_message(
            "stream:token-discovery",
            raw_data,
            parse_discovery,
            state,
        )
        # Discovery returns a factor_input (non-None), runs through pipeline
        assert result is True


# ── Proto types tests ───────────────────────────────────────────


class TestProtoTypes:
    def test_decode_data_field_json(self):
        from kokoro_lab.proto.types import decode_data_field

        raw = {"data": '{"token_mint": "SOL", "price": 150.0}'}
        result = decode_data_field(raw, is_proto=False)
        assert result is not None
        assert result["token_mint"] == "SOL"

    def test_decode_data_field_invalid_json(self):
        from kokoro_lab.proto.types import decode_data_field

        raw = {"data": "not json"}
        result = decode_data_field(raw, is_proto=False)
        assert result is None

    def test_decode_data_field_empty(self):
        from kokoro_lab.proto.types import decode_data_field

        raw = {}
        result = decode_data_field(raw, is_proto=False)
        assert result is None

    def test_varint_decode(self):
        from kokoro_lab.proto.types import _read_varint

        # Encode 150 as varint: 0x96 0x01
        data = bytes([0x96, 0x01])
        value, pos = _read_varint(data, 0)
        assert value == 150
        assert pos == 2

    def test_varint_single_byte(self):
        from kokoro_lab.proto.types import _read_varint

        data = bytes([42])
        value, pos = _read_varint(data, 0)
        assert value == 42
        assert pos == 1

    def test_swap_event_to_json(self):
        from kokoro_lab.proto.types import SwapEvent

        swap = SwapEvent(
            signature="sig1",
            wallet="w1",
            token_in="SOL",
            token_out="BONK",
            amount_in=1.0,
            amount_out=50000.0,
            action="Buy",
            dex="Jupiter",
        )
        result = swap.to_json()
        assert result["token_mint"] == "BONK"
        assert result["action"] == "Buy"

    def test_price_update_to_json(self):
        from kokoro_lab.proto.types import PriceUpdate

        pu = PriceUpdate(price=150.5, depth_score=0.8)
        result = pu.to_json("SOL", 1700000000000, "jupiter")
        assert result["token_mint"] == "SOL"
        assert result["price"] == 150.5
        assert result["timestamp"] == 1700000000

    def test_ofi_summary_to_json(self):
        from kokoro_lab.proto.types import OfiSummary

        ofi = OfiSummary(normalized_ofi=2.5, buy_volume=1000.0)
        result = ofi.to_json("SOL", 1700000000000)
        assert result["token_mint"] == "SOL"
        assert result["normalized_ofi"] == 2.5
