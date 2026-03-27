# Kokoro Alpha Lab (Python)

Python port of the Rust Lab quant engine.

## Setup

```bash
python -m venv .venv
source .venv/bin/activate
pip install -e ".[dev]"
```

## Run Locally

```bash
kokoro-lab                 # starts FastAPI on :4100
LAB_PORT=4200 kokoro-lab   # override via env
```

The Lab requires Redis for stream consumption. Set `LAB_REDIS_URL` to point at your Redis instance (default: `redis://127.0.0.1:6379`).

## Unit Tests

Unit tests run without any external dependencies:

```bash
pytest tests/ -v --ignore=tests/integration
```

## Integration Tests

Integration tests verify Redis stream processing, signal parity with the Rust Engine, and JSONL replay.

### With local Redis

Start Redis locally, then run:

```bash
pytest tests/integration/ -v --redis-url redis://localhost:6379
```

Tests that require Redis will skip automatically if the connection fails.

### With Docker Compose

Spin up Redis and the Lab together:

```bash
docker compose -f docker-compose.test.yml up -d
pytest tests/integration/ -v --redis-url redis://localhost:6379
docker compose -f docker-compose.test.yml down
```

### Test categories

| File                               | What it tests                                                                         |
| ---------------------------------- | ------------------------------------------------------------------------------------- |
| `tests/integration/test_e2e.py`    | API endpoints, Redis publish/consume, pipeline processing, backtest, metrics          |
| `tests/integration/test_replay.py` | JSONL replay determinism, direction detection, mixed event types                      |
| `tests/integration/test_parity.py` | Signal format compatibility with Rust Engine, composed signal format, Composer output |

## Docker

```bash
docker build -t kokoro-lab-py .
docker run -p 4100:4100 kokoro-lab-py
```

## Deploy with Rust Engine

The Python Lab replaces the Rust Lab while keeping the same Redis Streams interface. To run alongside the Rust Engine:

1. Start Redis: `docker run -d -p 6379:6379 redis:7-alpine`
2. Start the Python Lab: `LAB_REDIS_URL=redis://localhost:6379 kokoro-lab`
3. Start the Rust Engine: `cargo run -p engine` (reads from `stream:approved-signals`)

The Python Lab consumes the same 11 Redis Streams and produces signals in the same format the Engine expects.
