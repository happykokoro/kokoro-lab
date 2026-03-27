"""Shared fixtures for all test suites.

Integration tests require Redis; unit tests do not.
The redis_client fixture skips automatically when Redis is unavailable.
"""

from __future__ import annotations

import asyncio

import pytest


def pytest_addoption(parser):
    parser.addoption(
        "--redis-url",
        default="redis://localhost:6379",
        help="Redis URL for integration tests (default: redis://localhost:6379)",
    )


@pytest.fixture(scope="session")
def redis_url(request) -> str:
    return request.config.getoption("--redis-url")


@pytest.fixture(scope="session")
def event_loop():
    loop = asyncio.new_event_loop()
    yield loop
    loop.close()


@pytest.fixture
async def redis_client(redis_url: str):
    """Async Redis client that skips if Redis is not reachable."""
    try:
        import redis.asyncio as aioredis
    except ImportError:
        pytest.skip("redis package not installed")

    client = aioredis.from_url(redis_url, decode_responses=True)
    try:
        await client.ping()
    except Exception:
        pytest.skip(f"Redis not available at {redis_url}")

    yield client
    await client.aclose()


@pytest.fixture
async def redis_client_bytes(redis_url: str):
    """Async Redis client returning raw bytes (for stream operations)."""
    try:
        import redis.asyncio as aioredis
    except ImportError:
        pytest.skip("redis package not installed")

    client = aioredis.from_url(redis_url, decode_responses=False)
    try:
        await client.ping()
    except Exception:
        pytest.skip(f"Redis not available at {redis_url}")

    yield client
    await client.aclose()
