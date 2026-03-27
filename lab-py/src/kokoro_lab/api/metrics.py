import time

from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import MetricsResponse

router = APIRouter()


@router.get("/metrics")
async def get_metrics(
    state: LabState = Depends(get_state),
) -> MetricsResponse:
    return MetricsResponse(
        signals_count=len(state.signals),
        pending_count=len(state.pending_signals),
        positions_count=len(state.positions),
        events_count=state.event_count,
        traces_count=0,
    )
