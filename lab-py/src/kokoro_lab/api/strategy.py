import os

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel

from ..state import LabState
from .deps import get_state
from .models import StrategyReloadResponse, StrategyResponse

router = APIRouter()


class ReloadRequest(BaseModel):
    toml_content: str | None = None


@router.get("/strategy")
async def get_strategy(
    state: LabState = Depends(get_state),
) -> StrategyResponse:
    return StrategyResponse(
        strategy=state.strategy_config,
        path=state.strategy_path,
    )


@router.post("/strategy/reload")
async def reload_strategy(
    body: ReloadRequest | None = None,
    state: LabState = Depends(get_state),
) -> StrategyReloadResponse:
    if body and body.toml_content:
        try:
            import tomllib
            parsed = tomllib.loads(body.toml_content)
            state.strategy_config = parsed
            state.invalidate_composer()
            name = parsed.get("metadata", {}).get("name", "reloaded")
            return StrategyReloadResponse(reloaded=True, strategy=name)
        except Exception as e:
            raise HTTPException(status_code=400, detail=f"invalid strategy TOML: {e}")

    path = state.strategy_path
    if not os.path.exists(path):
        return StrategyReloadResponse(reloaded=True, strategy=state.strategy_config.get("name", "default"))

    try:
        import tomllib
        with open(path, "rb") as f:
            parsed = tomllib.load(f)
        state.strategy_config = parsed
        state.invalidate_composer()
        name = parsed.get("metadata", {}).get("name", "file-reloaded")
        return StrategyReloadResponse(reloaded=True, strategy=name)
    except Exception as e:
        raise HTTPException(status_code=500, detail=f"failed to read strategy file: {e}")
