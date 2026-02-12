//! Bidirectional conversions between domain types and proto MarketEvent envelopes.
//!
//! Each conversion wraps the payload in a MarketEvent envelope (setting source, asset,
//! timestamp_ms, asset_class) and can unwrap it back to the domain type.

use kokoro_proto::common::{
    market_event, ArbOpportunity, ClusterSignal as ProtoClusterSignal, EquityBar as ProtoEquityBar,
    MarketEvent, OfiSummary as ProtoOfiSummary, PoolState as ProtoPoolState,
    PriceUpdate as ProtoPriceUpdate, SentimentUpdate,
    SwapEvent as ProtoSwapEvent, TickLevel, TokenDiscoveryEvent as ProtoTokenDiscoveryEvent,
};
#[cfg(feature = "polymarket")]
use kokoro_proto::common::PredictionMarketUpdate;
use shared_types::types::{
    bots::{BotType, Opportunity, OpportunitySource, OpportunityStatus},
    clusters::ClusterSignal,
    ofi::{OFISummary, OFITrend, OrderPressure},
    pool::PoolState,
    prices::PriceUpdate,
    signals::SignalAction,
    swaps::{DexType, DetectedSwap, SwapAction, TokenInfo},
    tokens::{DiscoverySource, TokenDiscoveryEvent},
};

use equity_data::types::AlpacaBar;
use social_sentiment::types::{SentimentScore, SentimentSource};

// ── SwapEvent ──────────────────────────────────────────────────────

pub fn detected_swap_to_proto(swap: &DetectedSwap) -> MarketEvent {
    let token_mint = match swap.action {
        SwapAction::Buy => &swap.token_out.mint,
        SwapAction::Sell => &swap.token_in.mint,
    };

    MarketEvent {
        source: format!("{:?}", swap.dex).to_lowercase(),
        asset: token_mint.to_string(),
        timestamp_ms: swap.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Swap(ProtoSwapEvent {
            signature: swap.signature.clone(),
            wallet: swap.wallet.clone(),
            token_in: swap.token_in.mint.clone(),
            token_out: swap.token_out.mint.clone(),
            amount_in: swap.amount_in,
            amount_out: swap.amount_out,
            price: if swap.amount_in > 0.0 {
                swap.amount_out / swap.amount_in
            } else {
                0.0
            },
            dex: format!("{:?}", swap.dex),
            pool_address: String::new(),
            wallet_nickname: swap.wallet_nickname.clone().unwrap_or_default(),
            action: format!("{:?}", swap.action),
            token_in_symbol: swap.token_in.symbol.clone().unwrap_or_default(),
            token_in_decimals: swap.token_in.decimals as u32,
            token_out_symbol: swap.token_out.symbol.clone().unwrap_or_default(),
            token_out_decimals: swap.token_out.decimals as u32,
        })),
    }
}

pub fn proto_to_detected_swap(event: &MarketEvent) -> Option<DetectedSwap> {
    let swap = match event.payload.as_ref()? {
        market_event::Payload::Swap(s) => s,
        _ => return None,
    };

    let action = match swap.action.as_str() {
        "Buy" => SwapAction::Buy,
        "Sell" => SwapAction::Sell,
        _ => SwapAction::Buy,
    };

    let dex = match swap.dex.to_lowercase().as_str() {
        "jupiter" => DexType::Jupiter,
        "raydium" => DexType::Raydium,
        "orca" => DexType::Orca,
        "pumpfun" => DexType::PumpFun,
        _ => DexType::Unknown,
    };

    Some(DetectedSwap {
        signature: swap.signature.clone(),
        wallet: swap.wallet.clone(),
        wallet_nickname: if swap.wallet_nickname.is_empty() {
            None
        } else {
            Some(swap.wallet_nickname.clone())
        },
        timestamp: event.timestamp_ms / 1000,
        dex,
        action,
        token_in: TokenInfo {
            mint: swap.token_in.clone(),
            symbol: if swap.token_in_symbol.is_empty() {
                None
            } else {
                Some(swap.token_in_symbol.clone())
            },
            decimals: swap.token_in_decimals as u8,
        },
        token_out: TokenInfo {
            mint: swap.token_out.clone(),
            symbol: if swap.token_out_symbol.is_empty() {
                None
            } else {
                Some(swap.token_out_symbol.clone())
            },
            decimals: swap.token_out_decimals as u8,
        },
        amount_in: swap.amount_in,
        amount_out: swap.amount_out,
    })
}

// ── PriceUpdate ────────────────────────────────────────────────────

pub fn price_update_to_proto(price: &PriceUpdate) -> MarketEvent {
    MarketEvent {
        source: price.source.clone(),
        asset: price.token_mint.clone(),
        timestamp_ms: price.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Price(ProtoPriceUpdate {
            price: price.price,
            volume_24h: 0.0,
            dex: price.source.clone(),
            bid: 0.0,
            ask: 0.0,
            liquidity: 0.0,
            depth_score: price.depth_score.unwrap_or(0.0),
            bid_ask_ratio: price.bid_ask_ratio.unwrap_or(0.0),
            slippage_1sol_bps: price.slippage_1sol_bps.unwrap_or(0),
        })),
    }
}

pub fn proto_to_price_update(event: &MarketEvent) -> Option<PriceUpdate> {
    let price = match event.payload.as_ref()? {
        market_event::Payload::Price(p) => p,
        _ => return None,
    };

    Some(PriceUpdate {
        token_mint: event.asset.clone(),
        price: price.price,
        timestamp: event.timestamp_ms / 1000,
        source: event.source.clone(),
        depth_score: Some(price.depth_score),
        bid_ask_ratio: Some(price.bid_ask_ratio),
        slippage_1sol_bps: Some(price.slippage_1sol_bps),
    })
}

// ── OFISummary ─────────────────────────────────────────────────────

pub fn ofi_summary_to_proto(ofi: &OFISummary) -> MarketEvent {
    MarketEvent {
        source: "pricing-service".to_string(),
        asset: ofi.token_mint.clone(),
        timestamp_ms: ofi.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Ofi(ProtoOfiSummary {
            buy_volume: 0.0,  // Not in OFISummary domain type
            sell_volume: 0.0, // Not in OFISummary domain type
            net_flow: ofi.ofi_1m,
            imbalance_ratio: ofi.normalized_ofi,
            window_secs: 60,
            trade_count: 0, // Not in OFISummary domain type
            ofi_1m: ofi.ofi_1m,
            ofi_5m: ofi.ofi_5m,
            ofi_15m: ofi.ofi_15m,
            normalized_ofi: ofi.normalized_ofi,
            ofi_trend: format!("{:?}", ofi.ofi_trend),
            pressure: format!("{:?}", ofi.pressure),
        })),
    }
}

pub fn proto_to_ofi_summary(event: &MarketEvent) -> Option<OFISummary> {
    let ofi = match event.payload.as_ref()? {
        market_event::Payload::Ofi(o) => o,
        _ => return None,
    };

    let ofi_trend = match ofi.ofi_trend.as_str() {
        "Accelerating" => OFITrend::Accelerating,
        "Decelerating" => OFITrend::Decelerating,
        _ => OFITrend::Steady,
    };

    let pressure = match ofi.pressure.as_str() {
        "StrongBuy" => OrderPressure::StrongBuy,
        "MildBuy" => OrderPressure::MildBuy,
        "MildSell" => OrderPressure::MildSell,
        "StrongSell" => OrderPressure::StrongSell,
        _ => OrderPressure::Neutral,
    };

    Some(OFISummary {
        token_mint: event.asset.clone(),
        timestamp: event.timestamp_ms / 1000,
        ofi_1m: ofi.ofi_1m,
        ofi_5m: ofi.ofi_5m,
        ofi_15m: ofi.ofi_15m,
        normalized_ofi: ofi.normalized_ofi,
        ofi_trend,
        pressure,
    })
}

// ── ClusterSignal ──────────────────────────────────────────────────

pub fn cluster_signal_to_proto(cluster: &ClusterSignal) -> MarketEvent {
    let action_str = match cluster.action {
        SwapAction::Buy => "coordinated_buy",
        SwapAction::Sell => "coordinated_sell",
    };

    MarketEvent {
        source: "wallet-monitor".to_string(),
        asset: cluster.token_mint.clone(),
        timestamp_ms: cluster.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Cluster(ProtoClusterSignal {
            cluster_id: cluster.cluster_id.clone(),
            wallets: Vec::new(), // Domain type only carries count, not individual addresses
            action: action_str.to_string(),
            total_volume: cluster.total_volume_sol,
            confidence: cluster.coordination_score,
            participating_wallets: cluster.participating_wallets as u32,
        })),
    }
}

pub fn proto_to_cluster_signal(event: &MarketEvent) -> Option<ClusterSignal> {
    let cluster = match event.payload.as_ref()? {
        market_event::Payload::Cluster(c) => c,
        _ => return None,
    };

    let action = if cluster.action.contains("sell") {
        SwapAction::Sell
    } else {
        SwapAction::Buy
    };

    Some(ClusterSignal {
        cluster_id: cluster.cluster_id.clone(),
        action,
        token_mint: event.asset.clone(),
        total_volume_sol: cluster.total_volume,
        participating_wallets: cluster.participating_wallets as usize,
        coordination_score: cluster.confidence,
        timestamp: event.timestamp_ms / 1000,
    })
}

// ── PoolState ──────────────────────────────────────────────────────

pub fn pool_state_to_proto(pool: &PoolState) -> MarketEvent {
    MarketEvent {
        source: "pricing-service".to_string(),
        asset: pool.pool_address.clone(),
        timestamp_ms: pool.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Pool(ProtoPoolState {
            pool_address: pool.pool_address.clone(),
            token_a: pool.token_a.clone(),
            token_b: pool.token_b.clone(),
            reserve_a: 0.0,
            reserve_b: 0.0,
            fee_rate: pool.fee_rate,
            tvl: 0.0,
            amm_type: pool.dex.clone(), // Domain type has no AMM field; use dex as proxy
            current_tick: pool.current_tick,
            sqrt_price: pool.sqrt_price,
            dex: pool.dex.clone(),
            tick_data: pool
                .tick_data
                .iter()
                .map(|(tick, liq)| TickLevel {
                    tick: *tick,
                    liquidity: *liq,
                })
                .collect(),
        })),
    }
}

pub fn proto_to_pool_state(event: &MarketEvent) -> Option<PoolState> {
    let pool = match event.payload.as_ref()? {
        market_event::Payload::Pool(p) => p,
        _ => return None,
    };

    Some(PoolState {
        pool_address: pool.pool_address.clone(),
        dex: pool.dex.clone(),
        token_a: pool.token_a.clone(),
        token_b: pool.token_b.clone(),
        current_tick: pool.current_tick,
        sqrt_price: pool.sqrt_price,
        tick_data: pool.tick_data.iter().map(|t| (t.tick, t.liquidity)).collect(),
        fee_rate: pool.fee_rate,
        timestamp: event.timestamp_ms / 1000,
    })
}

// ── TokenDiscoveryEvent ────────────────────────────────────────────

pub fn token_discovery_to_proto(discovery: &TokenDiscoveryEvent) -> MarketEvent {
    let source_str = match discovery.source {
        DiscoverySource::SmartMoneySwap => "smart_money_swap",
        DiscoverySource::MultiWalletCluster => "multi_wallet_cluster",
        DiscoverySource::ArbitrageScanner => "arbitrage_scanner",
        DiscoverySource::ManualApi => "manual_api",
    };

    MarketEvent {
        source: "wallet-monitor".to_string(),
        asset: discovery.token_mint.clone(),
        timestamp_ms: discovery.timestamp * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Discovery(ProtoTokenDiscoveryEvent {
            token_mint: discovery.token_mint.clone(),
            symbol: discovery.symbol.clone().unwrap_or_default(),
            source: source_str.to_string(),
            discovered_by_wallet: discovery.discovered_by_wallet.clone().unwrap_or_default(),
            liquidity_usd: discovery.liquidity_usd.unwrap_or(0.0),
            timestamp: discovery.timestamp,
        })),
    }
}

pub fn proto_to_token_discovery(event: &MarketEvent) -> Option<TokenDiscoveryEvent> {
    let disc = match event.payload.as_ref()? {
        market_event::Payload::Discovery(d) => d,
        _ => return None,
    };

    let source = match disc.source.as_str() {
        "smart_money_swap" => DiscoverySource::SmartMoneySwap,
        "multi_wallet_cluster" => DiscoverySource::MultiWalletCluster,
        "arbitrage_scanner" => DiscoverySource::ArbitrageScanner,
        "manual_api" => DiscoverySource::ManualApi,
        _ => DiscoverySource::SmartMoneySwap,
    };

    Some(TokenDiscoveryEvent {
        token_mint: disc.token_mint.clone(),
        symbol: if disc.symbol.is_empty() {
            None
        } else {
            Some(disc.symbol.clone())
        },
        source,
        discovered_by_wallet: if disc.discovered_by_wallet.is_empty() {
            None
        } else {
            Some(disc.discovered_by_wallet.clone())
        },
        liquidity_usd: Some(disc.liquidity_usd),
        timestamp: disc.timestamp,
    })
}

// ── PredictionMarket (Polymarket) ──────────────────────────────────

#[cfg(feature = "polymarket")]
pub fn prediction_market_to_proto(
    market: &polymarket_core::types::PredictionMarket,
) -> MarketEvent {
    MarketEvent {
        source: "polymarket".to_string(),
        asset: market.id.clone(),
        // NOTE: uses current time as envelope timestamp; observation time not available in PredictionMarket type
        timestamp_ms: chrono::Utc::now().timestamp_millis(),
        asset_class: "prediction_market".to_string(),
        payload: Some(market_event::Payload::Prediction(PredictionMarketUpdate {
            market_id: market.id.clone(),
            question: market.question.clone(),
            yes_price: market.outcome_prices.first().copied().unwrap_or(0.0),
            no_price: market.outcome_prices.get(1).copied().unwrap_or(0.0),
            volume_24h: market.volume_24h,
            liquidity: market.liquidity,
            end_date_ms: market.end_date.timestamp_millis(),
            condition_id: market.condition_id.clone(),
            outcomes: market.outcomes.clone(),
            outcome_prices: market.outcome_prices.clone(),
            closed: market.closed,
        })),
    }
}

#[cfg(feature = "polymarket")]
pub fn proto_to_prediction_market(
    event: &MarketEvent,
) -> Option<polymarket_core::types::PredictionMarket> {
    let pred = match event.payload.as_ref()? {
        market_event::Payload::Prediction(p) => p,
        _ => return None,
    };

    Some(polymarket_core::types::PredictionMarket {
        id: pred.market_id.clone(),
        condition_id: pred.condition_id.clone(),
        question: pred.question.clone(),
        outcomes: pred.outcomes.clone(),
        outcome_prices: pred.outcome_prices.clone(),
        liquidity: pred.liquidity,
        volume_24h: pred.volume_24h,
        end_date: chrono::DateTime::from_timestamp_millis(pred.end_date_ms)
            .unwrap_or_default(),
        closed: pred.closed,
    })
}

// ── EquityBar (AlpacaBar) ──────────────────────────────────────────

pub fn alpaca_bar_to_proto(bar: &AlpacaBar) -> MarketEvent {
    MarketEvent {
        source: "alpaca".to_string(),
        asset: bar.symbol.clone(),
        timestamp_ms: chrono::DateTime::parse_from_rfc3339(&bar.timestamp)
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0),
        asset_class: "equity".to_string(),
        payload: Some(market_event::Payload::EquityBar(ProtoEquityBar {
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume as f64,
            interval_secs: 60, // AlpacaBar has no interval field; assumes 1m bars
            vwap: bar.vwap,
        })),
    }
}

pub fn proto_to_alpaca_bar(event: &MarketEvent) -> Option<AlpacaBar> {
    let bar = match event.payload.as_ref()? {
        market_event::Payload::EquityBar(b) => b,
        _ => return None,
    };

    let timestamp = chrono::DateTime::from_timestamp_millis(event.timestamp_ms)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default();

    Some(AlpacaBar {
        symbol: event.asset.clone(),
        open: bar.open,
        high: bar.high,
        low: bar.low,
        close: bar.close,
        volume: bar.volume as u64,
        vwap: bar.vwap,
        timestamp,
    })
}

// ── SentimentScore ─────────────────────────────────────────────────

pub fn sentiment_score_to_proto(score: &SentimentScore) -> MarketEvent {
    let source_str = match score.source {
        SentimentSource::Twitter => "twitter",
        SentimentSource::Discord => "discord",
        SentimentSource::Telegram => "telegram",
        SentimentSource::Aggregated => "aggregated",
    };

    MarketEvent {
        source: source_str.to_string(),
        asset: score.symbol.clone(),
        timestamp_ms: score.timestamp * 1000,
        asset_class: "social".to_string(),
        payload: Some(market_event::Payload::Sentiment(SentimentUpdate {
            positive_ratio: score.positive_ratio,
            negative_ratio: score.negative_ratio,
            neutral_ratio: score.neutral_ratio,
            message_volume: score.message_volume,
            velocity: score.velocity,
            source: source_str.to_string(),
            timestamp: score.timestamp,
        })),
    }
}

pub fn proto_to_sentiment_score(event: &MarketEvent) -> Option<SentimentScore> {
    let sent = match event.payload.as_ref()? {
        market_event::Payload::Sentiment(s) => s,
        _ => return None,
    };

    let source = match sent.source.as_str() {
        "twitter" => SentimentSource::Twitter,
        "discord" => SentimentSource::Discord,
        "telegram" => SentimentSource::Telegram,
        _ => SentimentSource::Aggregated,
    };

    Some(SentimentScore {
        symbol: event.asset.clone(),
        positive_ratio: sent.positive_ratio,
        negative_ratio: sent.negative_ratio,
        neutral_ratio: sent.neutral_ratio,
        message_volume: sent.message_volume,
        velocity: sent.velocity,
        source,
        timestamp: sent.timestamp,
    })
}

// ── ArbOpportunity ─────────────────────────────────────────────────

pub fn opportunity_to_proto(opp: &Opportunity) -> MarketEvent {
    let source_type = match opp.opportunity_type {
        BotType::Signal => "signal",
        BotType::Arbitrage => "arbitrage",
        BotType::Liquidation => "liquidation",
    };

    let action_str = match opp.action {
        SignalAction::Buy => "Buy",
        SignalAction::Sell => "Sell",
        SignalAction::Hold => "Hold",
    };

    MarketEvent {
        source: source_type.to_string(),
        asset: opp.token_mint.clone(),
        timestamp_ms: opp.created_at * 1000,
        asset_class: "crypto_dex".to_string(),
        payload: Some(market_event::Payload::Arb(ArbOpportunity {
            opportunity_id: opp.id.clone(),
            source_type: source_type.to_string(),
            profit_estimate: opp.estimated_profit_sol,
            confidence: opp.confidence,
            token_mint: opp.token_mint.clone(),
            action: action_str.to_string(),
            urgency: opp.urgency,
            created_at: opp.created_at,
            expires_at: opp.expires_at,
        })),
    }
}

pub fn proto_to_opportunity(event: &MarketEvent) -> Option<Opportunity> {
    let arb = match event.payload.as_ref()? {
        market_event::Payload::Arb(a) => a,
        _ => return None,
    };

    let opportunity_type = match arb.source_type.as_str() {
        "signal" => BotType::Signal,
        "arbitrage" => BotType::Arbitrage,
        "liquidation" => BotType::Liquidation,
        _ => BotType::Signal,
    };

    let action = match arb.action.as_str() {
        "Sell" => SignalAction::Sell,
        "Hold" => SignalAction::Hold,
        _ => SignalAction::Buy,
    };

    let source = match arb.source_type.as_str() {
        "arbitrage" => OpportunitySource::Arbitrage {
            buy_dex: String::new(),
            sell_dex: String::new(),
            spread_bps: 0,
            optimal_trade_size_sol: None,
        },
        "liquidation" => OpportunitySource::Liquidation {
            protocol: String::new(),
            position_id: arb.opportunity_id.clone(),
        },
        _ => OpportunitySource::Signal {
            signal_id: arb.opportunity_id.clone(),
        },
    };

    Some(Opportunity {
        id: arb.opportunity_id.clone(),
        opportunity_type,
        token_mint: arb.token_mint.clone(),
        action,
        estimated_profit_sol: arb.profit_estimate,
        estimated_impact_bps: 0,
        confidence: arb.confidence,
        urgency: arb.urgency,
        source,
        created_at: arb.created_at,
        expires_at: arb.expires_at,
        status: OpportunityStatus::Detected,
        assigned_bot_id: None,
        user_id: String::new(), // TODO: add user_id to ArbOpportunity proto schema
    })
}

// ── Generic MarketEvent → serde_json::Value conversion ─────────────
// Used by Lab/Engine consumers during the transition: decode proto → convert to
// serde_json::Value so existing parsers keep working without changes.

pub fn market_event_to_json_value(event: &MarketEvent) -> Option<serde_json::Value> {
    match event.payload.as_ref()? {
        market_event::Payload::Swap(_) => {
            let swap = proto_to_detected_swap(event)?;
            serde_json::to_value(swap).ok()
        }
        market_event::Payload::Price(_) => {
            let price = proto_to_price_update(event)?;
            serde_json::to_value(price).ok()
        }
        market_event::Payload::Ofi(_) => {
            let ofi = proto_to_ofi_summary(event)?;
            serde_json::to_value(ofi).ok()
        }
        market_event::Payload::Cluster(_) => {
            let cluster = proto_to_cluster_signal(event)?;
            serde_json::to_value(cluster).ok()
        }
        market_event::Payload::Pool(_) => {
            let pool = proto_to_pool_state(event)?;
            serde_json::to_value(pool).ok()
        }
        market_event::Payload::Discovery(_) => {
            let disc = proto_to_token_discovery(event)?;
            serde_json::to_value(disc).ok()
        }
        #[cfg(feature = "polymarket")]
        market_event::Payload::Prediction(_) => {
            let pred = proto_to_prediction_market(event)?;
            serde_json::to_value(pred).ok()
        }
        #[cfg(not(feature = "polymarket"))]
        market_event::Payload::Prediction(_) => {
            tracing::warn!("market_event_to_json_value: polymarket feature not enabled, skipping Prediction payload");
            None
        }
        market_event::Payload::EquityBar(_) => {
            let bar = proto_to_alpaca_bar(event)?;
            serde_json::to_value(bar).ok()
        }
        market_event::Payload::Sentiment(_) => {
            let score = proto_to_sentiment_score(event)?;
            serde_json::to_value(score).ok()
        }
        market_event::Payload::Arb(_) => {
            let opp = proto_to_opportunity(event)?;
            serde_json::to_value(opp).ok()
        }
        _ => {
            tracing::warn!("market_event_to_json_value: unhandled proto payload variant");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    #[test]
    fn test_swap_roundtrip() {
        let swap = DetectedSwap {
            signature: "sig123".into(),
            wallet: "wallet1".into(),
            wallet_nickname: Some("Whale".into()),
            timestamp: 1700000000,
            dex: DexType::Jupiter,
            action: SwapAction::Buy,
            token_in: TokenInfo {
                mint: "So11111111111111111111111111111111111111112".into(),
                symbol: Some("SOL".into()),
                decimals: 9,
            },
            token_out: TokenInfo {
                mint: "TestMint".into(),
                symbol: Some("TEST".into()),
                decimals: 6,
            },
            amount_in: 1.0,
            amount_out: 1000.0,
        };

        let event = detected_swap_to_proto(&swap);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_detected_swap(&decoded).unwrap();

        assert_eq!(back.signature, "sig123");
        assert_eq!(back.wallet, "wallet1");
        assert_eq!(back.wallet_nickname, Some("Whale".into()));
        assert_eq!(back.dex, DexType::Jupiter);
        assert_eq!(back.action, SwapAction::Buy);
        assert_eq!(back.token_in.mint, "So11111111111111111111111111111111111111112");
        assert_eq!(back.token_out.mint, "TestMint");
        assert!((back.amount_in - 1.0).abs() < f64::EPSILON);
        assert!((back.amount_out - 1000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_price_update_roundtrip() {
        let price = PriceUpdate {
            token_mint: "TestMint".into(),
            price: 42.5,
            timestamp: 1700000000,
            source: "jupiter".into(),
            depth_score: Some(0.85),
            bid_ask_ratio: Some(1.2),
            slippage_1sol_bps: Some(15),
        };

        let event = price_update_to_proto(&price);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_price_update(&decoded).unwrap();

        assert_eq!(back.token_mint, "TestMint");
        assert!((back.price - 42.5).abs() < f64::EPSILON);
        assert_eq!(back.depth_score, Some(0.85));
        assert_eq!(back.bid_ask_ratio, Some(1.2));
        assert_eq!(back.slippage_1sol_bps, Some(15));
    }

    #[test]
    fn test_ofi_summary_roundtrip() {
        let ofi = OFISummary {
            token_mint: "TestMint".into(),
            timestamp: 1700000000,
            ofi_1m: 100.0,
            ofi_5m: 500.0,
            ofi_15m: 1500.0,
            normalized_ofi: 2.5,
            ofi_trend: OFITrend::Accelerating,
            pressure: OrderPressure::StrongBuy,
        };

        let event = ofi_summary_to_proto(&ofi);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_ofi_summary(&decoded).unwrap();

        assert_eq!(back.token_mint, "TestMint");
        assert!((back.ofi_1m - 100.0).abs() < f64::EPSILON);
        assert_eq!(back.ofi_trend, OFITrend::Accelerating);
        assert_eq!(back.pressure, OrderPressure::StrongBuy);
    }

    #[test]
    fn test_cluster_signal_roundtrip() {
        let cluster = ClusterSignal {
            cluster_id: "c1".into(),
            action: SwapAction::Buy,
            token_mint: "TestMint".into(),
            total_volume_sol: 50.0,
            participating_wallets: 5,
            coordination_score: 0.9,
            timestamp: 1700000000,
        };

        let event = cluster_signal_to_proto(&cluster);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_cluster_signal(&decoded).unwrap();

        assert_eq!(back.cluster_id, "c1");
        assert_eq!(back.action, SwapAction::Buy);
        assert_eq!(back.participating_wallets, 5);
    }

    #[test]
    fn test_pool_state_roundtrip() {
        let pool = PoolState {
            pool_address: "pool1".into(),
            dex: "orca".into(),
            token_a: "SOL".into(),
            token_b: "USDC".into(),
            current_tick: -100,
            sqrt_price: 1.414,
            tick_data: vec![(-100, 500.0), (100, 600.0)],
            fee_rate: 0.003,
            timestamp: 1700000000,
        };

        let event = pool_state_to_proto(&pool);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_pool_state(&decoded).unwrap();

        assert_eq!(back.pool_address, "pool1");
        assert_eq!(back.dex, "orca");
        assert_eq!(back.current_tick, -100);
        assert_eq!(back.tick_data.len(), 2);
    }

    #[test]
    fn test_token_discovery_roundtrip() {
        let disc = TokenDiscoveryEvent {
            token_mint: "NewToken".into(),
            symbol: Some("NEW".into()),
            source: DiscoverySource::SmartMoneySwap,
            discovered_by_wallet: Some("whale1".into()),
            liquidity_usd: Some(50000.0),
            timestamp: 1700000000,
        };

        let event = token_discovery_to_proto(&disc);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_token_discovery(&decoded).unwrap();

        assert_eq!(back.token_mint, "NewToken");
        assert_eq!(back.symbol, Some("NEW".into()));
        assert_eq!(back.source, DiscoverySource::SmartMoneySwap);
    }

    #[test]
    fn test_sentiment_roundtrip() {
        let score = SentimentScore {
            symbol: "SOL".into(),
            positive_ratio: 0.7,
            negative_ratio: 0.2,
            neutral_ratio: 0.1,
            message_volume: 500,
            velocity: 10.0,
            source: SentimentSource::Twitter,
            timestamp: 1700000000,
        };

        let event = sentiment_score_to_proto(&score);
        let bytes = event.encode_to_vec();
        let decoded = MarketEvent::decode(&bytes[..]).unwrap();
        let back = proto_to_sentiment_score(&decoded).unwrap();

        assert_eq!(back.symbol, "SOL");
        assert!((back.positive_ratio - 0.7).abs() < f64::EPSILON);
        assert_eq!(back.source, SentimentSource::Twitter);
    }

    #[test]
    fn test_market_event_to_json_value() {
        let price = PriceUpdate {
            token_mint: "TestMint".into(),
            price: 42.5,
            timestamp: 1700000000,
            source: "jupiter".into(),
            depth_score: None,
            bid_ask_ratio: None,
            slippage_1sol_bps: None,
        };

        let event = price_update_to_proto(&price);
        let value = market_event_to_json_value(&event).unwrap();
        assert_eq!(value["token_mint"], "TestMint");
        assert_eq!(value["price"], 42.5);
    }
}
