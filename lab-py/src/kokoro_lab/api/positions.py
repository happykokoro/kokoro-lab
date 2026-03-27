from fastapi import APIRouter, Depends

from ..state import LabState, PositionStatus
from .deps import get_state
from .models import (
    PositionItem,
    PositionsResponse,
    PositionsSummaryResponse,
)

router = APIRouter()


def _to_item(p) -> PositionItem:
    return PositionItem(
        id=p.id,
        token_mint=p.token_mint,
        direction=p.direction,
        amount_sol=p.amount_sol,
        entry_price=p.entry_price,
        current_price=p.current_price,
        pnl_sol=p.pnl_sol,
        status=p.status.value,
        opened_at=p.opened_at,
        closed_at=p.closed_at,
        factor_name=p.factor_name,
    )


@router.get("/positions")
async def list_positions(
    state: LabState = Depends(get_state),
) -> PositionsResponse:
    positions = list(state.positions.values())
    return PositionsResponse(
        positions=[_to_item(p) for p in positions],
        count=len(positions),
    )


@router.get("/positions/summary")
async def positions_summary(
    state: LabState = Depends(get_state),
) -> PositionsSummaryResponse:
    open_pos = list(state.positions.values())
    closed_pos = list(state.closed_positions)

    total_unrealized_pnl = sum(p.pnl_sol for p in open_pos)
    total_realized_pnl = sum(p.pnl_sol for p in closed_pos)
    total_pnl_sol = total_unrealized_pnl + total_realized_pnl
    total_deployed_sol = sum(p.amount_sol for p in open_pos)
    winning = sum(1 for p in closed_pos if p.pnl_sol > 0.0)
    win_rate = winning / len(closed_pos) if closed_pos else 0.0

    return PositionsSummaryResponse(
        open_positions=len(open_pos),
        closed_positions=len(closed_pos),
        total_positions=len(open_pos) + len(closed_pos),
        total_pnl_sol=total_pnl_sol,
        total_deployed_sol=total_deployed_sol,
        total_realized_pnl=total_realized_pnl,
        total_unrealized_pnl=total_unrealized_pnl,
        win_rate=win_rate,
    )


@router.get("/positions/history")
async def positions_history(
    status: str | None = None,
    limit: int = 100,
    state: LabState = Depends(get_state),
) -> PositionsResponse:
    closed = state.closed_positions
    if status:
        closed = [p for p in closed if p.status.value == status]
    page = closed[:limit]
    return PositionsResponse(
        positions=[_to_item(p) for p in page],
        count=len(page),
    )
