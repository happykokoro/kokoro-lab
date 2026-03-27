"""Pipeline runner: processes factor inputs through the full signal stack.

Mirrors the Rust pipeline at `apps/lab/src/consumers/pipeline.rs`:
  1. Run input through all registered factors
  2. Collect signals
  3. Compose signals (Composer)
  4. Update state (signals, positions, etc.)
  5. Broadcast via SSE if enabled
"""

from __future__ import annotations

import logging
import math
import time
from typing import Any

from ..factors.base import AlphaSignal, Direction, FactorRole
from ..state import ComposedSignal as StateComposedSignal
from ..state import LabState

logger = logging.getLogger(__name__)

# Map input_type -> Redis stream name for staleness lookups
INPUT_TYPE_TO_STREAM: dict[str, str] = {
    "swap": "stream:swaps",
    "price_update": "stream:price-updates",
    "ofi_update": "stream:ofi-updates",
    "cluster_event": "stream:cluster-events",
    "token_discovery": "stream:token-discovery",
    "depth_update": "stream:pool-state",
    "equity_bar": "stream:equity-bars",
    "social_sentiment": "stream:social-sentiment",
    "prediction_market": "stream:polymarket",
}


async def run_pipeline(state: LabState, factor_input: dict[str, Any]) -> None:
    """Process a single factor input through the full pipeline.

    Args:
        state: The lab application state.
        factor_input: Parsed dict from a stream parser.
    """
    input_type = factor_input.get("input_type", "")
    token_mint = factor_input.get("token_mint", "")

    if not token_mint:
        return

    # Special handling: token_discovery updates universe but does not run factors
    if input_type == "token_discovery":
        logger.debug("Token discovery: %s (symbol=%s)", token_mint, factor_input.get("symbol"))
        state.event_count += 1
        return

    # Step 1: Update price tracking through the signal generator
    price = factor_input.get("price")
    if price and price > 0 and input_type == "price_update":
        timestamp = factor_input.get("timestamp", time.time())
        state.generator.update_tick_timing(float(timestamp))
        hsignal = state.generator.process_price(price)
        logger.debug(
            "Generator: price=%.4f direction=%.2f confidence=%.2f regime=%s",
            hsignal.price,
            hsignal.direction,
            hsignal.confidence,
            hsignal.regime.value,
        )

    # Step 2: Run all factors on this input
    new_signals: list[AlphaSignal] = []
    for factor_name in state.factors.list_factors():
        factor = state.factors.get(factor_name)
        if factor is None:
            continue
        try:
            signal = factor.process(factor_input)
            if signal is not None:
                new_signals.append(signal)
        except Exception:
            logger.exception("Factor %s raised an error", factor_name)

    if not new_signals:
        state.event_count += 1
        return

    # Step 3: Store signals
    for signal in new_signals:
        state.add_signal(signal)

    # Step 4: Collect all active signals for this token, applying staleness decay
    now = time.time()
    stale_thresh = state.config.stale_threshold_secs
    dead_thresh = state.config.dead_threshold_secs
    active_signals: list[AlphaSignal] = []

    for s in state.signals.values():
        if s.token_mint != token_mint:
            continue
        age = now - s.timestamp
        if age > dead_thresh:
            # Dead: exclude entirely
            continue
        if age > stale_thresh:
            # Stale: apply exponential decay
            staleness = age - stale_thresh
            half_life = float(stale_thresh)
            multiplier = math.exp(-staleness / half_life)
            decayed = AlphaSignal(
                factor_name=s.factor_name,
                token_mint=s.token_mint,
                direction=s.direction,
                confidence=s.confidence * multiplier,
                role=s.role,
                timestamp=s.timestamp,
            )
            active_signals.append(decayed)
        else:
            active_signals.append(s)

    # Step 5: Compose signals
    composer = state.get_composer()
    composed, observers = composer.compose(token_mint, active_signals)

    for obs in observers:
        logger.debug(
            "Observer signal: factor=%s token=%s direction=%s confidence=%.2f",
            obs.factor_name,
            obs.token_mint,
            obs.direction.value,
            obs.confidence,
        )

    if composed is None:
        state.event_count += 1
        return

    # Step 6: Check veto and confidence gate
    if composed.vetoed_by is not None:
        logger.info(
            "Signal vetoed: token=%s direction=%s vetoed_by=%s",
            token_mint,
            composed.direction.value,
            composed.vetoed_by,
        )
        state.event_count += 1
        return

    if composed.confidence < state.config.min_confidence:
        logger.debug(
            "Signal below confidence threshold: %.2f < %.2f",
            composed.confidence,
            state.config.min_confidence,
        )
        state.event_count += 1
        return

    # Step 7: Produce pending signal for approval
    pending = StateComposedSignal(
        id=f"{token_mint}:{composed.direction.value}:{int(time.time())}",
        token_mint=token_mint,
        direction=composed.direction.value,
        confidence=composed.confidence,
        factors=composed.contributing_factors,
        timestamp=time.time(),
    )
    state.add_pending_signal(pending)

    logger.info(
        "Signal composed: token=%s direction=%s confidence=%.2f factors=%s",
        token_mint,
        composed.direction.value,
        composed.confidence,
        composed.contributing_factors,
    )

    state.event_count += 1


