import asyncio
import logging
from contextlib import asynccontextmanager

from fastapi import FastAPI

from .config import LabConfig
from .state import LabState
from .streams.consumer import StreamConsumer

logger = logging.getLogger(__name__)


@asynccontextmanager
async def lifespan(app: FastAPI):
    """Manage application lifecycle: start/stop Redis Streams consumer."""
    config: LabConfig = app.state.config
    state: LabState = app.state.lab_state

    consumer = StreamConsumer(config.redis_url)
    app.state.stream_consumer = consumer

    task = asyncio.create_task(consumer.start(state), name="stream-consumer")
    logger.info("Stream consumer task started")

    yield

    consumer.stop()
    task.cancel()
    try:
        await task
    except asyncio.CancelledError:
        pass
    logger.info("Stream consumer stopped (processed %d messages)", consumer.message_count)


def create_app(config: LabConfig | None = None) -> FastAPI:
    config = config or LabConfig()
    app = FastAPI(title="Kokoro Alpha Lab", version="0.1.0", lifespan=lifespan)
    app.state.config = config
    app.state.lab_state = LabState(config=config)

    from .api import routes

    routes.register(app)
    return app


def main() -> None:
    import uvicorn

    config = LabConfig()
    uvicorn.run("kokoro_lab.app:create_app", host=config.host, port=config.port, factory=True)
