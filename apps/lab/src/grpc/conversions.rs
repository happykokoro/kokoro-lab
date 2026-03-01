use kokoro_proto::common;

/// Convert internal Direction to proto Direction.
pub fn direction_to_proto(d: factor_core::Direction) -> i32 {
    match d {
        factor_core::Direction::Buy => common::Direction::Buy as i32,
        factor_core::Direction::Sell => common::Direction::Sell as i32,
        factor_core::Direction::Hold => common::Direction::Hold as i32,
    }
}

/// Convert internal FactorRole to proto FactorRole.
pub fn factor_role_to_proto(r: factor_core::FactorRole) -> i32 {
    match r {
        factor_core::FactorRole::Primary => common::FactorRole::Primary as i32,
        factor_core::FactorRole::Confirmation => common::FactorRole::Confirmation as i32,
        factor_core::FactorRole::Filter => common::FactorRole::Filter as i32,
        factor_core::FactorRole::Observer => common::FactorRole::Observer as i32,
    }
}

/// Convert an internal AlphaSignal to a proto ComposedSignal (simplified).
pub fn composed_signal_to_proto(s: &factor_core::ComposedSignal) -> common::ComposedSignal {
    common::ComposedSignal {
        token_mint: s.token_mint.clone(),
        direction: direction_to_proto(s.direction),
        confidence: s.confidence,
        contributing_factors: s.contributing_factors.clone(),
        vetoed_by: s.vetoed_by.clone(),
        timestamp_ms: s.timestamp,
        predictions: vec![],
    }
}

/// Convert an internal Position to a proto Position.
pub fn position_to_proto(p: &shared::types::Position) -> common::Position {
    let direction = match p.direction.as_deref() {
        Some("long") => common::Direction::Buy as i32,
        Some("short") => common::Direction::Sell as i32,
        _ => common::Direction::Hold as i32,
    };

    common::Position {
        id: p.id.clone(),
        token_mint: p.token_mint.clone(),
        token_symbol: p.token_symbol.clone(),
        direction,
        entry_price: p.entry_price,
        current_price: p.current_price,
        size_sol: p.amount_sol,
        token_amount: p.token_amount,
        unrealized_pnl: p.pnl_sol,
        pnl_pct: p.pnl_pct,
        entry_timestamp_ms: p.entry_timestamp,
        source_signal_id: p.source_signal_id.clone(),
        stop_loss_pct: p.stop_loss_pct,
        take_profit_pct: p.take_profit_pct,
        status: p.status.to_string(),
    }
}
