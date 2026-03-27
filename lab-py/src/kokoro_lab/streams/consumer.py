"""Redis Streams consumer with protobuf + JSON dual-format support.

Consumes all 9 Redis Streams and feeds parsed messages into the factor pipeline.
Mirrors the Rust consumer at `apps/lab/src/consumers/mod.rs`.

Dual-format protocol:
- Each Redis Stream message has a "data" field (JSON string or proto bytes)
- An optional "enc" field: "proto" = protobuf MarketEvent, absent = JSON
- Proto messages are decoded via the manual decoder in proto.types
- JSON messages are parsed directly
"""

from __future__ import annotations

import asyncio
import json
import logging
import uuid
from typing import Any, Callable

from ..proto.types import decode_market_event_to_json
from ..state import LabState
from .parsers import STREAM_PARSERS
from .pipeline import run_pipeline

logger = logging.getLogger(__name__)

StreamParser = Callable[[dict[str, Any]], dict[str, Any] | None]


class StreamConsumer:
    """Consume all 9 Redis Streams and feed into the factor pipeline.

    Uses XREADGROUP with consumer groups for reliable delivery.
    Supports both JSON and protobuf-encoded messages (dual-format).
    """

    STREAMS = list(STREAM_PARSERS.keys())

    def __init__(
        self,
        redis_url: str,
        group: str = "lab-py",
        consumer: str | None = None,
    ) -> None:
        self._redis_url = redis_url
        self._group = group
        self._consumer = consumer or f"lab-py-{uuid.uuid4().hex[:8]}"
        self._running = False
        self._tasks: list[asyncio.Task] = []
        self._connections: list[Any] = []
        self._message_count = 0
        self._state: LabState | None = None

    @property
    def message_count(self) -> int:
        return self._message_count

    async def start(self, state: LabState) -> None:
        """Start consuming from all 9 streams."""
        self._state = state
        try:
            import redis.asyncio as aioredis
            import redis.exceptions
        except ImportError:
            logger.error("redis package required: pip install redis")
            return

        client = aioredis.from_url(self._redis_url, decode_responses=False)
        self._running = True

        # Create consumer groups for all streams
        for stream in self.STREAMS:
            try:
                await client.xgroup_create(stream, self._group, id="0", mkstream=True)
                logger.info("Created consumer group for %s", stream)
            except redis.exceptions.ResponseError as e:
                if "BUSYGROUP" in str(e):
                    pass  # Group already exists
                else:
                    logger.error("Redis error creating group for %s: %s", stream, e)
                    raise

        logger.info(
            "StreamConsumer starting: group=%s consumer=%s streams=%d",
            self._group,
            self._consumer,
            len(self.STREAMS),
        )

        # Spawn a consumer loop per stream
        for stream_name in self.STREAMS:
            parser = STREAM_PARSERS[stream_name]
            con = aioredis.from_url(self._redis_url, decode_responses=False)
            self._connections.append(con)
            task = asyncio.create_task(
                self._consumer_loop(con, stream_name, parser, state),
                name=f"consumer:{stream_name}",
            )
            self._tasks.append(task)

        logger.info("All %d stream consumers started", len(self._tasks))

        # Wait for all tasks (they run forever until cancelled)
        try:
            await asyncio.gather(*self._tasks, return_exceptions=True)
        except asyncio.CancelledError:
            pass
        finally:
            for con in self._connections:
                try:
                    await con.aclose()
                except Exception:
                    logger.warning("Failed to close stream connection", exc_info=True)
            self._connections.clear()
            await client.aclose()

    async def _consumer_loop(
        self,
        con: Any,
        stream: str,
        parser: StreamParser,
        state: LabState,
    ) -> None:
        """Generic consumer loop for a single Redis stream."""
        while self._running:
            try:
                results = await con.xreadgroup(
                    self._group,
                    self._consumer,
                    {stream: ">"},
                    count=10,
                    block=5000,
                )

                if not results:
                    continue

                for stream_name, messages in results:
                    for msg_id, data in messages:
                        processed = await self._process_message(
                            stream, data, parser, state
                        )

                        # ACK if successfully processed
                        if processed:
                            stream_key = (
                                stream_name.decode()
                                if isinstance(stream_name, bytes)
                                else stream_name
                            )
                            await con.xack(stream_key, self._group, msg_id)

            except asyncio.CancelledError:
                break
            except Exception:
                logger.exception("Consumer error on %s, reconnecting...", stream)
                await asyncio.sleep(1)

        await con.aclose()

    async def _process_message(
        self,
        stream: str,
        raw_data: dict[bytes, bytes],
        parser: StreamParser,
        state: LabState,
    ) -> bool:
        """Process a single message from a Redis stream.

        Handles dual-format: checks "enc" field for "proto" vs JSON.
        Returns True if processed successfully, False otherwise.
        """
        # Decode raw bytes keys/values
        decoded: dict[str, Any] = {}
        for k, v in raw_data.items():
            key = k.decode() if isinstance(k, bytes) else k
            decoded[key] = v

        # Check encoding marker
        enc = decoded.get("enc", b"")
        if isinstance(enc, bytes):
            enc = enc.decode("utf-8", errors="replace")
        is_proto = enc == "proto"

        data_raw = decoded.get("data")
        if data_raw is None:
            logger.warning("%s: missing 'data' field in message", stream)
            return False

        # Decode based on encoding
        if is_proto:
            if isinstance(data_raw, str):
                data_raw = data_raw.encode("latin-1")
            payload = decode_market_event_to_json(data_raw)
            if payload is None:
                logger.warning("%s: failed to decode proto message", stream)
                return False
        else:
            # JSON path
            try:
                if isinstance(data_raw, bytes):
                    data_raw = data_raw.decode("utf-8")
                payload = json.loads(data_raw)
            except (json.JSONDecodeError, UnicodeDecodeError) as e:
                logger.warning("%s: failed to parse JSON: %s", stream, e)
                return False

        # Parse through the stream-specific parser
        factor_input = parser(payload)
        if factor_input is None:
            # Some messages (e.g., discovery) may parse to None - still ACK
            logger.debug("%s: parser returned None (valid, no factor input)", stream)
            return True

        # Record stream activity for staleness tracking
        state.staleness.record(stream)

        # Run through the pipeline
        try:
            await run_pipeline(state, factor_input)
            self._message_count += 1
            return True
        except Exception:
            logger.exception("%s: pipeline error", stream)
            return False

    def stop(self) -> None:
        """Stop all consumer loops."""
        self._running = False
        for task in self._tasks:
            task.cancel()
