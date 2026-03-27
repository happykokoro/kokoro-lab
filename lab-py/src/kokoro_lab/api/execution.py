from fastapi import APIRouter, Depends

from ..state import LabState
from .deps import get_state
from .models import (
    ExecutionConfigResponse,
    ExecutionHistoryItem,
    ExecutionHistoryResponse,
    ExecutionSummary,
)

router = APIRouter()


@router.get("/execution/config")
async def get_execution_config(
    state: LabState = Depends(get_state),
) -> ExecutionConfigResponse:
    return ExecutionConfigResponse(
        config=state.execution_config,
        backend=state.execution_config.get("backend", "paper"),
        note=None,
    )


@router.get("/execution/history")
async def get_execution_history(
    limit: int = 100,
    state: LabState = Depends(get_state),
) -> ExecutionHistoryResponse:
    history = state.execution_history[:limit]
    count = len(history)

    summary = None
    if history:
        total = len(history)
        avg_slippage = sum(e.slippage_bps for e in history) / total
        avg_latency = sum(e.latency_ms for e in history) / total
        avg_fill = sum(e.fill_quality for e in history) / total
        total_cost = sum(e.slippage_bps for e in history)
        summary = ExecutionSummary(
            avg_slippage_bps=avg_slippage,
            avg_latency_ms=avg_latency,
            avg_fill_quality=avg_fill,
            total_executed=total,
            total_cost_bps=total_cost,
        )

    return ExecutionHistoryResponse(
        orders=[
            ExecutionHistoryItem(
                id=e.id,
                token_mint=e.token_mint,
                direction=e.direction,
                amount_sol=e.amount_sol,
                slippage_bps=e.slippage_bps,
                latency_ms=e.latency_ms,
                fill_quality=e.fill_quality,
                timestamp=e.timestamp,
                status=e.status,
            )
            for e in history
        ],
        count=count,
        summary=summary,
    )
