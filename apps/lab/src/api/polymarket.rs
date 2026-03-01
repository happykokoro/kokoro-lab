use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Default)]
struct PolymarketMarketResponse {
    id: String,
    question: String,
    outcomes: Vec<String>,
    outcome_prices: Vec<f64>,
    liquidity: f64,
    volume_24h: f64,
}

#[derive(Deserialize)]
pub struct SimulateRequest {
    #[serde(default)]
    market_id: String,
    probability: f64,
    num_paths: Option<usize>,
}

// GET /api/polymarket/markets
pub(crate) async fn get_markets(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let raw_markets: Vec<serde_json::Value> = state
        .blackboard
        .get::<Vec<serde_json::Value>>("polymarket:markets")
        .unwrap_or_default();

    let markets: Vec<PolymarketMarketResponse> = raw_markets
        .iter()
        .filter_map(|m| {
            Some(PolymarketMarketResponse {
                id: m.get("condition_id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                question: m.get("question").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                outcomes: m.get("outcomes")
                    .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
                    .unwrap_or_default(),
                outcome_prices: m.get("outcome_prices")
                    .and_then(|v| serde_json::from_value::<Vec<f64>>(v.clone()).ok())
                    .unwrap_or_default(),
                liquidity: m.get("liquidity").and_then(|v| v.as_f64()).unwrap_or(0.0),
                volume_24h: m.get("volume_24h").and_then(|v| v.as_f64()).unwrap_or(0.0),
            })
        })
        .collect();
    let count = markets.len();
    Json(serde_json::json!({ "markets": markets, "count": count }))
}

// GET /api/polymarket/markets/:id
pub(crate) async fn get_market(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let key = format!("last_event:stream:polymarket:{}", id);
    match state.blackboard.get::<serde_json::Value>(&key) {
        Some(market) => Json(serde_json::json!({ "market": market })),
        None => Json(serde_json::json!({ "error": "Market not found" })),
    }
}

// GET /api/polymarket/arbitrage
pub(crate) async fn get_arbitrage(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let arb_signals: Vec<_> = state
        .signals
        .iter()
        .filter(|e| e.value().factor_name == "polymarket-arb")
        .take(50)
        .map(|e| {
            let s = e.value();
            serde_json::json!({
                "market_id": s.token_mint,
                "direction": format!("{:?}", s.direction),
                "confidence": s.confidence,
                "metadata": s.metadata,
                "timestamp": s.timestamp,
            })
        })
        .collect();
    let count = arb_signals.len();
    Json(serde_json::json!({
        "opportunities": arb_signals,
        "count": count,
    }))
}

// GET /api/polymarket/copula
pub(crate) async fn get_copula(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // Collect copula signals from the factor pipeline
    let copula_pairs: Vec<_> = state
        .signals
        .iter()
        .filter(|e| e.value().factor_name == "polymarket-copula-mispricing")
        .take(100)
        .map(|e| {
            let s = e.value();
            let meta = &s.metadata;
            serde_json::json!({
                "market_a": meta.get("market_a").and_then(serde_json::Value::as_str).unwrap_or(&s.token_mint),
                "market_b": meta.get("market_b").and_then(serde_json::Value::as_str).unwrap_or_default(),
                "correlation": s.confidence,
            })
        })
        .collect();
    Json(serde_json::json!({
        "pairs": copula_pairs,
        "note": "Copula analysis computed on incoming market data"
    }))
}

// GET /api/polymarket/positions
pub(crate) async fn get_positions(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // Filter positions whose contributing_factors include a polymarket factor
    let poly_positions: Vec<_> = state
        .positions
        .iter()
        .filter(|e| {
            e.value()
                .contributing_factors
                .as_ref()
                .map(|fs| fs.iter().any(|f| f.starts_with("polymarket")))
                .unwrap_or(false)
        })
        .map(|e| e.value().clone())
        .collect();
    let count = poly_positions.len();
    Json(serde_json::json!({
        "positions": poly_positions,
        "count": count,
    }))
}

// POST /api/polymarket/simulate — also mounted at /simulation for frontend compat
pub(crate) async fn simulate(
    State(_state): State<Arc<AppState>>,
    Json(req): Json<SimulateRequest>,
) -> impl IntoResponse {
    let num_paths = req.num_paths.unwrap_or(10_000);
    let prob = req.probability.clamp(0.001, 0.999);

    // MC simulation: generate outcome samples
    let mut outcomes: Vec<f64> = Vec::with_capacity(num_paths);
    for i in 0..num_paths {
        let u = ((i as f64 * 0.618033988749895) % 1.0 + 0.5) % 1.0;
        outcomes.push(if u < prob { 1.0 } else { 0.0 });
    }

    let sum: f64 = outcomes.iter().sum();
    let mean = sum / num_paths as f64;
    let sum_sq: f64 = outcomes.iter().map(|x| x * x).sum();
    let variance = sum_sq / num_paths as f64 - mean * mean;
    let std_dev = variance.abs().sqrt();

    // Median
    let mut sorted = outcomes.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted[num_paths / 2];

    // Percentiles
    let percentile_5 = sorted[(num_paths as f64 * 0.05) as usize];
    let percentile_95 = sorted[(num_paths as f64 * 0.95).min((num_paths - 1) as f64) as usize];

    // Histogram (10 buckets from 0.0 to 1.0)
    let mut buckets = vec![0usize; 10];
    for &val in &outcomes {
        let idx = (val * 9.999).floor() as usize;
        buckets[idx.min(9)] += 1;
    }
    let histogram: Vec<serde_json::Value> = buckets
        .iter()
        .enumerate()
        .map(|(i, &count)| {
            let lo = i as f64 * 0.1;
            let hi = lo + 0.1;
            serde_json::json!({
                "bucket": format!("{:.1}-{:.1}", lo, hi),
                "count": count,
            })
        })
        .collect();

    Json(serde_json::json!({
        "mean": mean,
        "median": median,
        "std_dev": std_dev,
        "percentile_5": percentile_5,
        "percentile_95": percentile_95,
        "paths": num_paths,
        "histogram": histogram,
        "market_id": req.market_id,
    }))
}

// GET /api/polymarket/quotes/:id
pub(crate) async fn get_quotes(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let mm_signal = state
        .signals
        .iter()
        .filter(|e| {
            let s = e.value();
            s.factor_name == "polymarket-market-making" && s.token_mint == id
        })
        .last()
        .map(|e| e.value().clone());

    match mm_signal {
        Some(signal) => {
            let meta = &signal.metadata;
            let bids = meta.get("bids").cloned().unwrap_or(serde_json::json!([]));
            let asks = meta.get("asks").cloned().unwrap_or(serde_json::json!([]));
            let spread = meta.get("spread").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let mid_price = meta.get("mid_price").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            Json(serde_json::json!({
                "market_id": id,
                "bids": bids,
                "asks": asks,
                "spread": spread,
                "mid_price": mid_price,
            }))
        }
        None => Json(serde_json::json!({
            "market_id": id,
            "bids": [],
            "asks": [],
            "spread": 0,
            "mid_price": 0,
        })),
    }
}

// POST /api/polymarket/backtest
pub(crate) async fn backtest(
    State(_state): State<Arc<AppState>>,
    Json(params): Json<serde_json::Value>,
) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "status": "not_implemented",
            "note": "Polymarket backtest requires historical market data replay",
            "params": params,
        })),
    )
}
