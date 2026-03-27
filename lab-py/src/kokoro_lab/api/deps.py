"""FastAPI dependency injection for LabState."""

from __future__ import annotations

from fastapi import Request

from ..state import LabState


def get_state(request: Request) -> LabState:
    return request.app.state.lab_state
