from fastapi import APIRouter, Request

router = APIRouter()


@router.get("/health")
async def health() -> dict:
    return {"status": "ok", "service": "kokoro-lab-py"}


@router.get("/api/mode")
async def mode(request: Request) -> dict:
    config = request.app.state.config
    return {"mode": "paper", "port": config.port}
