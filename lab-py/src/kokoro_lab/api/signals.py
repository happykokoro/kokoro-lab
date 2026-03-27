from fastapi import APIRouter, Depends, HTTPException, Query

from ..state import LabState
from .deps import get_state
from .models import (
    ApproveResponse,
    PendingSignalItem,
    PendingSignalsResponse,
    RejectResponse,
    SignalItem,
    SignalsResponse,
)

router = APIRouter()


@router.get("/signals")
async def list_signals(
    limit: int = Query(100, ge=0, le=1000),
    offset: int = Query(0, ge=0, le=1000),
    state: LabState = Depends(get_state),
) -> SignalsResponse:
    all_signals = list(state.signals.values())
    count = len(all_signals)
    page = all_signals[offset : offset + limit]
    return SignalsResponse(
        signals=[
            SignalItem(
                factor_name=s.factor_name,
                token_mint=s.token_mint,
                direction=s.direction.value,
                confidence=s.confidence,
                role=s.role.value,
                timestamp=s.timestamp,
            )
            for s in page
        ],
        count=count,
    )


@router.get("/pending-signals")
async def list_pending_signals(
    state: LabState = Depends(get_state),
) -> PendingSignalsResponse:
    pending = list(state.pending_signals.values())
    return PendingSignalsResponse(
        pending=[
            PendingSignalItem(
                id=s.id,
                token_mint=s.token_mint,
                direction=s.direction,
                confidence=s.confidence,
                factors=s.factors,
                timestamp=s.timestamp,
            )
            for s in pending
        ],
        count=len(pending),
    )


@router.post("/signals/approve/{signal_id}")
async def approve_signal(
    signal_id: str,
    state: LabState = Depends(get_state),
) -> ApproveResponse:
    signal = state.approve_signal(signal_id)
    if signal is None:
        raise HTTPException(status_code=404, detail="signal not found")
    return ApproveResponse(
        approved=True,
        signal=PendingSignalItem(
            id=signal.id,
            token_mint=signal.token_mint,
            direction=signal.direction,
            confidence=signal.confidence,
            factors=signal.factors,
            timestamp=signal.timestamp,
        ),
    )


@router.post("/signals/reject/{signal_id}")
async def reject_signal(
    signal_id: str,
    state: LabState = Depends(get_state),
) -> RejectResponse:
    signal = state.reject_signal(signal_id)
    if signal is None:
        raise HTTPException(status_code=404, detail="signal not found")
    return RejectResponse(rejected=True, signal_id=signal_id)
